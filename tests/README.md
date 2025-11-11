# Integration Tests

This directory contains integration tests for the EBS Auto-Mount system.

## AWS Integration Test

The `integration_test.sh` script performs end-to-end testing by creating real AWS resources.

### Prerequisites

1. AWS CLI installed and configured
2. AWS credentials with appropriate permissions
3. Built package: `ebs-auto-mount-0.1.0.tar.gz`
4. (Optional) An S3 bucket for uploading the package - will be created automatically if not provided
5. SSM agent enabled (included by default in Rocky Linux 8)

### Required IAM Permissions for Test Execution

The AWS credentials used to run the test need:
- **EC2**: CreateSecurityGroup, DeleteSecurityGroup, RunInstances, TerminateInstances, DescribeInstances, CreateVolume, DeleteVolume, DescribeVolumes, RebootInstances, DescribeImages
- **S3**: CreateBucket, DeleteBucket, PutObject, DeleteObject, ListBucket
- **IAM**: CreateRole, DeleteRole, CreateInstanceProfile, DeleteInstanceProfile, AddRoleToInstanceProfile, RemoveRoleFromInstanceProfile, PutRolePolicy, DeleteRolePolicy, ListRolePolicies
- **SSM**: SendCommand, GetCommandInvocation

### Usage

```bash
# Build the package first (from project root)
./build-package.sh

# Optional: Validate prerequisites before running the test
cd tests
./validate_prerequisites.sh

# Set optional environment variables
export AWS_REGION="us-east-1"  # Optional, defaults to us-east-1
export S3_BUCKET="my-bucket"   # Optional, will create temporary bucket if not provided

# Optional environment variables
export INSTANCE_TYPE="t3.micro"  # Default: t3.micro
export KEY_NAME="your-key-pair"  # Optional: for SSH access
export SUBNET_ID="subnet-xxxxx"  # Optional: specific subnet
export SECURITY_GROUP_ID="sg-xxxxx"  # Optional: existing security group
export CLEANUP_ON_FAILURE="true"  # Default: true
export AMI_ID="ami-xxxxx"  # Optional: will auto-detect Rocky Linux 8 if not provided

# Run the integration test (from tests directory)
cd tests
chmod +x integration_test.sh
./integration_test.sh
```

### What the Test Does

1. **Setup Phase**
   - Finds the latest Rocky Linux 8 AMI (or uses provided AMI)
   - Creates a temporary S3 bucket (if not provided)
   - Uploads the ebs-auto-mount package to S3
   - Creates an IAM role with EC2 and SSM permissions
   - Detects VPC (default VPC, current instance's VPC, or any available VPC)
   - Automatically selects subnet in the VPC
   - Creates an EC2 instance with the `EBS-TAG-MOUNT-SERVER` tag
   - Installs the service via user data script
   - Creates two EBS volumes with matching tags

2. **Initial Mount Test**
   - Verifies that both volumes are automatically discovered, attached, formatted, and mounted
   - Checks that mount points exist at `/mnt/test-volume1` and `/mnt/test-volume2`

3. **New Volume Test**
   - Creates a third EBS volume with matching tags
   - Triggers the service manually
   - Verifies the new volume is automatically mounted

4. **Reboot Persistence Test**
   - Reboots the EC2 instance
   - Verifies all volumes are remounted after reboot
   - Confirms the timer service is working correctly

5. **Cleanup Phase**
   - Terminates the EC2 instance
   - Deletes all EBS volumes
   - Removes uploaded S3 objects
   - Deletes temporary S3 bucket (if created)
   - Deletes IAM role and instance profile
   - Deletes created security group (if any)

### Test Output

The test provides colored output:
- 🟢 Green: Informational messages
- 🟡 Yellow: Warnings
- 🔴 Red: Errors

### Troubleshooting

If the test fails:

1. **Check the instance logs**:
   ```bash
   aws ssm send-command \
     --instance-ids <instance-id> \
     --document-name "AWS-RunShellScript" \
     --parameters 'commands=["cat /var/log/ebs-auto-mount-setup.log"]'
   ```

2. **Check the service status**:
   ```bash
   aws ssm send-command \
     --instance-ids <instance-id> \
     --document-name "AWS-RunShellScript" \
     --parameters 'commands=["systemctl status ebs-auto-mount.service", "journalctl -u ebs-auto-mount.service -n 50"]'
   ```

3. **Disable cleanup to inspect resources**:
   ```bash
   export CLEANUP_ON_FAILURE="false"
   ./integration_test.sh
   ```

4. **Common issues**:
   - IAM permissions: Ensure your AWS credentials have all required permissions
   - SSM not working: Wait longer for the instance to initialize (SSM agent takes time to start)
   - Timeout: Increase wait times in the script or check network connectivity
   - Rocky Linux AMI not found: Specify a custom AMI with `export AMI_ID="ami-xxxxx"`
   - No VPC found: The script will try default VPC, current instance's VPC, or any available VPC
   - Subnet issues: Specify a subnet manually with `export SUBNET_ID="subnet-xxxxx"`

## Continuous Integration

For CI/CD pipelines, the test can run fully automated without any pre-existing resources.

Example GitHub Actions workflow:

```yaml
name: Integration Tests

on: [push, pull_request]

jobs:
  aws-integration-test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v2
      - name: Build package
        run: ./build-package.sh
      - name: Configure AWS credentials
        uses: aws-actions/configure-aws-credentials@v1
        with:
          aws-access-key-id: ${{ secrets.AWS_ACCESS_KEY_ID }}
          aws-secret-access-key: ${{ secrets.AWS_SECRET_ACCESS_KEY }}
          aws-region: us-east-1
      - name: Run AWS integration tests
        run: |
          cd tests
          ./integration_test.sh
```

## Cost Considerations

Each test run creates:
- 1 EC2 instance (t3.micro) - ~$0.01/hour
- 3 EBS volumes (1GB gp3 each) - ~$0.0024/hour
- 1 S3 bucket with ~5MB - negligible
- Test duration: ~10-15 minutes

**Estimated cost per test run**: ~$0.10

The test automatically cleans up all resources to minimize costs.
