# Integration Test Changes

## Summary

The integration test script has been updated to be fully automated and require minimal pre-configuration.

## Key Changes

### 0. Package Location
- **Script location**: `tests/integration_test.sh`
- **Package location**: `../ebs-auto-mount-0.1.0.tar.gz` (parent directory)
- **Reason**: Script is run from the `tests/` directory, package is built in project root

### 1. Rocky Linux 8 AMI (Default)
- **Changed from**: Amazon Linux 2023
- **Changed to**: Rocky Linux 8
- **Owner ID**: 792107900819
- **Pattern**: `Rocky-8-EC2-Base-*.x86_64`
- **Reason**: Better compatibility with the target deployment environment

### 2. Automatic S3 Bucket Creation
- **Before**: Required `S3_BUCKET` environment variable
- **After**: Creates temporary bucket if not provided
- **Bucket naming**: `ebs-auto-mount-test-<timestamp>`
- **Cleanup**: Automatically deleted after test completion

### 3. Automatic IAM Role Creation
- **Before**: Required pre-existing `ebs-auto-mount-role`
- **After**: Creates temporary IAM role and instance profile
- **Permissions included**:
  - EC2 operations (DescribeVolumes, AttachVolume, etc.)
  - S3 read access to test bucket
  - SSM permissions for remote command execution
- **Cleanup**: Automatically deleted after test completion

### 4. Enhanced Resource Tracking
New resources tracked for cleanup:
- `CREATED_S3_BUCKET` - Temporary S3 bucket
- `CREATED_IAM_ROLE` - Temporary IAM role
- `CREATED_IAM_INSTANCE_PROFILE` - Temporary instance profile

### 5. Improved Cleanup Process
The cleanup function now handles:
- IAM role policy deletion
- Instance profile removal
- Role deletion
- S3 bucket deletion (with force flag)
- All existing cleanup (instances, volumes, security groups)

### 6. Smart VPC Detection
- **Before**: Required default VPC to exist
- **After**: Falls back to current instance's VPC or any available VPC
- **Detection order**:
  1. Default VPC (if exists)
  2. Current instance's VPC (if running on EC2)
  3. Any available VPC in the region
- **Subnet detection**: Automatically finds subnet in the selected VPC
- **Reason**: Works in environments without default VPC (common in production AWS accounts)

## Usage Changes

### Before
```bash
# Required setup
export S3_BUCKET="my-bucket"  # REQUIRED
# IAM role must exist: ebs-auto-mount-role

./tests/integration_test.sh
```

### After
```bash
# No setup required - fully automated!
./tests/integration_test.sh

# Optional configuration
export S3_BUCKET="my-bucket"  # Optional
export AWS_REGION="us-east-1"  # Optional
export AMI_ID="ami-xxxxx"      # Optional
```

## Benefits

1. **Zero Pre-Configuration**: No need to create S3 buckets or IAM roles beforehand
2. **Isolated Testing**: Each test run creates its own resources
3. **Automatic Cleanup**: All resources are cleaned up, even on failure
4. **CI/CD Ready**: Can run in automated pipelines without manual setup
5. **Cost Effective**: Only pays for resources during test execution
6. **Rocky Linux Support**: Tests on the actual target OS
7. **VPC Flexibility**: Works with default VPC, custom VPC, or any available VPC
8. **EC2-Aware**: Automatically uses current instance's VPC when running from EC2

## Required AWS Permissions

The AWS credentials running the test now need additional permissions:

### New Permissions Required
- `iam:CreateRole`
- `iam:DeleteRole`
- `iam:CreateInstanceProfile`
- `iam:DeleteInstanceProfile`
- `iam:AddRoleToInstanceProfile`
- `iam:RemoveRoleFromInstanceProfile`
- `iam:PutRolePolicy`
- `iam:DeleteRolePolicy`
- `iam:ListRolePolicies`
- `s3:CreateBucket`
- `s3:DeleteBucket`

### Existing Permissions (unchanged)
- EC2 operations
- S3 read/write
- SSM operations

## Backward Compatibility

The test remains backward compatible:
- If `S3_BUCKET` is provided, it will be used (not created)
- If `AMI_ID` is provided, it will be used (not auto-detected)
- All existing environment variables still work

## Testing

The script has been validated for:
- ✓ Bash syntax correctness
- ✓ Proper error handling
- ✓ Resource cleanup on success
- ✓ Resource cleanup on failure
- ✓ IAM role propagation delays

## Migration Guide

No migration needed! The test is backward compatible.

### If you have existing setup:
```bash
# Your existing setup still works
export S3_BUCKET="my-existing-bucket"
./tests/integration_test.sh
```

### If you want full automation:
```bash
# Just run it - no setup needed
./tests/integration_test.sh
```

## Troubleshooting

### IAM Permission Errors
If you see IAM-related errors, ensure your AWS credentials have the new IAM permissions listed above.

### Rocky Linux AMI Not Found
```bash
# Specify a custom AMI
export AMI_ID="ami-xxxxx"
./tests/integration_test.sh
```

### Resources Not Cleaned Up
Check the cleanup logs. If resources remain:
```bash
# List test resources
aws ec2 describe-instances --filters "Name=tag:Name,Values=ebs-auto-mount-test-*"
aws iam list-roles | grep ebs-auto-mount-test
aws s3 ls | grep ebs-auto-mount-test
```

## Future Enhancements

Potential improvements:
- [ ] Parallel test execution
- [ ] Multi-region testing
- [ ] Different instance types testing
- [ ] Performance benchmarking
- [ ] Cost reporting
- [ ] Test result artifacts
