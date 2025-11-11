# Integration Tests Quick Start

## Quick Commands

### AWS Tests (Fully Automated)
```bash
# Build the package (from project root)
./build-package.sh

# Optional: Validate prerequisites
cd tests
./validate_prerequisites.sh

# Run AWS integration tests (no pre-setup required!)
./integration_test.sh
```

The test will automatically:
- Find the latest Rocky Linux 8 AMI
- Create a temporary S3 bucket
- Create IAM role with required permissions
- Detect and use appropriate VPC (default, current instance's, or any available)
- Create EC2 instance and EBS volumes
- Test the service
- Clean up all resources

### Optional Configuration
```bash
# Use existing S3 bucket
export S3_BUCKET="my-existing-bucket"

# Use specific region
export AWS_REGION="us-west-2"

# Use specific AMI
export AMI_ID="ami-xxxxx"

# Keep resources on failure for debugging
export CLEANUP_ON_FAILURE="false"

# Run the test
cd tests
./integration_test.sh
```

## Prerequisites

### For AWS Tests
- AWS CLI installed and configured
- AWS credentials with permissions to:
  - Create/terminate EC2 instances
  - Create/delete EBS volumes
  - Create/delete S3 buckets
  - Create/delete IAM roles
  - Use SSM (Systems Manager)

### Minimal IAM Policy for Running Tests

```json
{
  "Version": "2012-10-17",
  "Statement": [
    {
      "Effect": "Allow",
      "Action": [
        "ec2:*",
        "s3:*",
        "iam:CreateRole",
        "iam:DeleteRole",
        "iam:CreateInstanceProfile",
        "iam:DeleteInstanceProfile",
        "iam:AddRoleToInstanceProfile",
        "iam:RemoveRoleFromInstanceProfile",
        "iam:PutRolePolicy",
        "iam:DeleteRolePolicy",
        "iam:ListRolePolicies",
        "ssm:SendCommand",
        "ssm:GetCommandInvocation"
      ],
      "Resource": "*"
    }
  ]
}
```

## Troubleshooting

### Test Fails to Start
```bash
# Check AWS credentials
aws sts get-caller-identity

# Check if package exists (from project root)
ls -lh ebs-auto-mount-0.1.0.tar.gz

# Build package if missing (from project root)
./build-package.sh
```

### Test Times Out
```bash
# Keep resources for inspection
export CLEANUP_ON_FAILURE="false"
./tests/integration_test.sh

# Check instance logs via SSM
aws ssm send-command \
  --instance-ids <instance-id> \
  --document-name "AWS-RunShellScript" \
  --parameters 'commands=["cat /var/log/ebs-auto-mount-setup.log"]'
```

### Permission Errors
```bash
# Verify IAM permissions
aws iam get-user
aws ec2 describe-instances --max-items 1
aws s3 ls
```

### Rocky Linux AMI Not Found
```bash
# List available Rocky Linux AMIs
aws ec2 describe-images \
  --owners 792107900819 \
  --filters "Name=name,Values=Rocky-8-EC2-Base-*" \
  --query 'Images[*].[ImageId,Name,CreationDate]' \
  --output table

# Use specific AMI
export AMI_ID="ami-xxxxx"
./tests/integration_test.sh
```

## CI/CD Integration

### GitHub Actions
```yaml
name: Integration Tests

on: [push, pull_request]

jobs:
  test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v3
      - name: Build package
        run: ./build-package.sh
      - name: Configure AWS credentials
        uses: aws-actions/configure-aws-credentials@v2
        with:
          aws-access-key-id: ${{ secrets.AWS_ACCESS_KEY_ID }}
          aws-secret-access-key: ${{ secrets.AWS_SECRET_ACCESS_KEY }}
          aws-region: us-east-1
      - name: Run integration tests
        run: cd tests && ./integration_test.sh
```

## Test Coverage

### What Gets Tested:
- ✓ End-to-end volume discovery
- ✓ Automatic volume attachment
- ✓ Filesystem formatting (XFS)
- ✓ Volume mounting
- ✓ New volume auto-detection
- ✓ Reboot persistence
- ✓ Timer-based execution
- ✓ Service installation via user data

### Test Duration
- Setup: ~3-5 minutes
- Tests: ~5-7 minutes
- Cleanup: ~2-3 minutes
- **Total: ~10-15 minutes**

### Cost Per Run
- EC2 instance (t3.micro): ~$0.01
- EBS volumes (3x 1GB): ~$0.01
- S3 storage: negligible
- **Total: ~$0.10 per test run**

## Best Practices

1. **Run tests in a dedicated AWS account** - Avoid production accounts
2. **Set up billing alerts** - Monitor test costs
3. **Use CI/CD for regular testing** - Automate on pull requests
4. **Review logs on failure** - Check `/var/log/ebs-auto-mount-setup.log`
5. **Clean up manually if needed** - Use AWS Console to verify cleanup

## Manual Cleanup (if test fails)

```bash
# List test resources
aws ec2 describe-instances --filters "Name=tag:Name,Values=ebs-auto-mount-test-*"
aws ec2 describe-volumes --filters "Name=tag:Name,Values=ebs-auto-mount-test-*"
aws s3 ls | grep ebs-auto-mount-test
aws iam list-roles | grep ebs-auto-mount-test

# Terminate instances
aws ec2 terminate-instances --instance-ids <instance-id>

# Delete volumes (after instance terminates)
aws ec2 delete-volume --volume-id <volume-id>

# Delete S3 bucket
aws s3 rb s3://<bucket-name> --force

# Delete IAM resources
aws iam remove-role-from-instance-profile --instance-profile-name <profile> --role-name <role>
aws iam delete-instance-profile --instance-profile-name <profile>
aws iam delete-role-policy --role-name <role> --policy-name ebs-auto-mount-test-policy
aws iam delete-role --role-name <role>
```

## Support

For issues or questions:
1. Check the main README.md
2. Review tests/README.md for detailed documentation
3. Check deployment/TROUBLESHOOTING.md
4. Open an issue on GitHub
