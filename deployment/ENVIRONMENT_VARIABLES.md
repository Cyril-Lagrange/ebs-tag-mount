# Environment Variables

The EBS Auto-Mount system can be configured using environment variables. These variables can be set in the configuration file (`/etc/ebs-auto-mount/ebs-auto-mount.conf`), in the systemd service file, or exported in the shell environment.

## Core Configuration

### EBS_AUTO_MOUNT_SERVER_TAG_KEY
- **Description**: Tag key used to match EC2 instances with EBS volumes
- **Default**: `EBS-TAG-MOUNT-SERVER`
- **Example**: `EBS_AUTO_MOUNT_SERVER_TAG_KEY=MY-SERVER-TAG`
- **Required**: Yes (must be present on both EC2 instance and EBS volumes)

### EBS_AUTO_MOUNT_PATH_TAG_KEY
- **Description**: Tag key on EBS volumes that specifies the mount path
- **Default**: `EBS-TAG-MOUNT-PATH`
- **Example**: `EBS_AUTO_MOUNT_PATH_TAG_KEY=MOUNT-PATH`
- **Required**: Yes (must be present on EBS volumes)

## Filesystem Configuration

### EBS_AUTO_MOUNT_FILESYSTEM_TYPE
- **Description**: Filesystem type to use when formatting volumes
- **Default**: `xfs`
- **Valid Values**: `xfs`, `ext4`, `ext3`
- **Example**: `EBS_AUTO_MOUNT_FILESYSTEM_TYPE=ext4`

### EBS_AUTO_MOUNT_AUTO_FORMAT
- **Description**: Automatically format volumes that don't have a filesystem
- **Default**: `true`
- **Valid Values**: `true`, `false`
- **Example**: `EBS_AUTO_MOUNT_AUTO_FORMAT=false`
- **Note**: When set to `false`, volumes without filesystems will be skipped

### EBS_AUTO_MOUNT_CREATE_DIRS
- **Description**: Create mount directories if they don't exist
- **Default**: `true`
- **Valid Values**: `true`, `false`
- **Example**: `EBS_AUTO_MOUNT_CREATE_DIRS=false`
- **Note**: When set to `false`, mounting will fail if the directory doesn't exist

## Operational Configuration

### EBS_AUTO_MOUNT_ATTACHMENT_TIMEOUT
- **Description**: Maximum time to wait for volume attachment completion (in seconds)
- **Default**: `300` (5 minutes)
- **Example**: `EBS_AUTO_MOUNT_ATTACHMENT_TIMEOUT=600`
- **Note**: Increase for slower attachment operations

### EBS_AUTO_MOUNT_LOG_LEVEL
- **Description**: Logging level for the application
- **Default**: `info`
- **Valid Values**: `error`, `warn`, `info`, `debug`, `trace`
- **Example**: `EBS_AUTO_MOUNT_LOG_LEVEL=debug`

### EBS_AUTO_MOUNT_DRY_RUN
- **Description**: Show what would be done without making actual changes
- **Default**: `false`
- **Valid Values**: `true`, `false`
- **Example**: `EBS_AUTO_MOUNT_DRY_RUN=true`
- **Note**: Useful for testing and validation

## AWS Configuration

### AWS_REGION
- **Description**: AWS region for API calls
- **Default**: Detected from instance metadata
- **Example**: `AWS_REGION=us-west-2`
- **Note**: Usually not needed on EC2 instances

### AWS_PROFILE
- **Description**: AWS profile to use for credentials
- **Default**: Uses instance IAM role
- **Example**: `AWS_PROFILE=my-profile`
- **Note**: Only needed when not using instance IAM roles

## Command Line Override

All environment variables can be overridden using command-line arguments:

```bash
# Override server tag key
ebs-auto-mount --server-tag-key MY-CUSTOM-TAG

# Override filesystem type
ebs-auto-mount --filesystem-type ext4

# Enable dry run mode
ebs-auto-mount --dry-run

# Set log level
ebs-auto-mount --log-level debug
```

## Configuration Priority

Configuration values are applied in the following order (highest to lowest priority):

1. Command-line arguments
2. Environment variables
3. Configuration file values
4. Default values

## Example Configuration File

```bash
# /etc/ebs-auto-mount/ebs-auto-mount.conf

# Tag configuration
EBS_AUTO_MOUNT_SERVER_TAG_KEY=EBS-TAG-MOUNT-SERVER
EBS_AUTO_MOUNT_PATH_TAG_KEY=EBS-TAG-MOUNT-PATH

# Filesystem settings
EBS_AUTO_MOUNT_FILESYSTEM_TYPE=xfs
EBS_AUTO_MOUNT_AUTO_FORMAT=true
EBS_AUTO_MOUNT_CREATE_DIRS=true

# Operational settings
EBS_AUTO_MOUNT_ATTACHMENT_TIMEOUT=300
EBS_AUTO_MOUNT_LOG_LEVEL=info
EBS_AUTO_MOUNT_DRY_RUN=false
```

## Security Considerations

- **Root Privileges**: The service requires root privileges for mounting operations
- **IAM Permissions**: Ensure proper IAM permissions are attached to the EC2 instance
- **Mount Path Validation**: The system validates mount paths to prevent security issues
- **Configuration File Permissions**: Secure the configuration file with appropriate permissions:
  ```bash
  chmod 600 /etc/ebs-auto-mount/ebs-auto-mount.conf
  chown root:root /etc/ebs-auto-mount/ebs-auto-mount.conf
  ```