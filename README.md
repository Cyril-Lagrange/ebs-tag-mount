# EBS Auto-Mount

Automatically discover, attach, format, and mount EBS volumes to EC2 instances based on tag matching.

## Overview

This Rust application automatically manages EBS volumes by:
1. Discovering EBS volumes that match the instance's server tag
2. Attaching unattached volumes to the current EC2 instance
3. Formatting volumes with XFS filesystem if needed
4. Mounting volumes to paths specified in their tags

The system is designed to run safely in production environments with comprehensive error handling, logging, and validation to prevent data loss or system instability.

## Features

- **Tag-based Discovery**: Automatically finds EBS volumes using configurable tag matching
- **Safe Operations**: Never formats volumes with existing filesystems
- **Flexible Configuration**: Supports multiple filesystem types (XFS, ext4, ext3)
- **Comprehensive Logging**: Detailed logging for troubleshooting and monitoring
- **Dry Run Mode**: Test operations without making changes
- **Systemd Integration**: Run as a system service with timer-based execution
- **Error Recovery**: Graceful handling of AWS API errors and system failures

## Why

Traditional approaches to mounting EBS volumes on EC2 instances require passing volume IDs to startup scripts or user data. This creates a disconnect: the volume is defined in one place (your IaC), but the mounting logic lives somewhere else entirely (a shell script, user data, or a configuration management tool). Keeping both in sync is error-prone, especially when scaling across environments.

EBS Auto-Mount takes a different approach. By using tags to match volumes to instances, you can define the mount point right where you define the volume in your Infrastructure as Code. No volume IDs to pass around, no glue scripts to maintain.

### Terraform example

With EBS Auto-Mount, your Terraform code becomes the single source of truth for both the volume and where it gets mounted:

```hcl
resource "aws_ebs_volume" "data" {
  availability_zone = "us-east-1a"
  size              = 100
  type              = "gp3"

  tags = {
    Name                = "web-server-01-data"
    EBS-TAG-MOUNT-SERVER = "web-server-01"
    EBS-TAG-MOUNT-PATH   = "/data"
  }
}

resource "aws_ebs_volume" "logs" {
  availability_zone = "us-east-1a"
  size              = 50
  type              = "gp3"

  tags = {
    Name                = "web-server-01-logs"
    EBS-TAG-MOUNT-SERVER = "web-server-01"
    EBS-TAG-MOUNT-PATH   = "/var/log/app"
  }
}

resource "aws_instance" "web" {
  ami               = "ami-0abcdef1234567890"
  instance_type     = "t3.medium"
  availability_zone = "us-east-1a"

  tags = {
    Name                = "web-server-01"
    EBS-TAG-MOUNT-SERVER = "web-server-01"
  }

  user_data = <<-EOF
    #!/bin/bash
    # EBS Auto-Mount handles the rest — no volume IDs needed
    ebs-auto-mount
  EOF
}
```

Compare this to the traditional approach, where you'd need to hard-code or pass volume IDs through variables, wire them into `aws_volume_attachment` resources, and still write a script to format and mount them at the right path. With EBS Auto-Mount, adding a new volume is just another `aws_ebs_volume` resource with the right tags — the instance picks it up automatically.

This pattern works equally well with CloudFormation, Pulumi, or any IaC tool that can set EC2 and EBS tags.

## Quick Start

### 1. Installation

```bash
# Download the latest release
curl -LO https://github.com/your-org/ebs-auto-mount/releases/latest/download/ebs-auto-mount-latest.tar.gz

# Extract and install
tar -xzf ebs-auto-mount-latest.tar.gz
cd ebs-auto-mount-*
sudo ./install.sh
```

### 2. Configure Tags

**On your EC2 instance:**
```
EBS-TAG-MOUNT-SERVER = "web-server-01"
```

**On your EBS volumes:**
```
EBS-TAG-MOUNT-SERVER = "web-server-01"
EBS-TAG-MOUNT-PATH = "/data"
```

### 3. Verify Installation

```bash
# Check service status
sudo systemctl status ebs-auto-mount.timer

# View logs
sudo journalctl -u ebs-auto-mount -f

# Run manually for testing
sudo ebs-auto-mount --dry-run
```

## Prerequisites

- **Operating System**: Linux (tested on Amazon Linux 2, Ubuntu, RHEL)
- **Permissions**: Root access for mounting operations
- **AWS**: EC2 instance with appropriate IAM role
- **Network**: Access to AWS APIs and EC2 instance metadata service
## Required AWS Permissions

The EC2 instance must have an IAM role with the following permissions. Use the provided IAM policy template:

```bash
# Apply the IAM policy template
aws iam create-policy --policy-name EBSAutoMountPolicy --policy-document file://deployment/iam-policy.json
```

**Required Permissions:**
- `ec2:DescribeInstances` - Get instance metadata and tags
- `ec2:DescribeVolumes` - Discover available EBS volumes
- `ec2:DescribeVolumeStatus` - Monitor attachment progress
- `ec2:AttachVolume` - Attach volumes to instances

## Installation Methods

### Method 1: Download from GitHub (Recommended)

Download the pre-built package from the [GitHub Releases](https://github.com/your-org/ebs-auto-mount/releases) page:

```bash
# Download a specific version
VERSION="1.0.0"
curl -LO "https://github.com/your-org/ebs-auto-mount/releases/download/v${VERSION}/ebs-auto-mount-${VERSION}.tar.gz"

# Or download the latest release
curl -LO https://github.com/your-org/ebs-auto-mount/releases/latest/download/ebs-auto-mount-latest.tar.gz

# Extract the package
tar -xzf ebs-auto-mount-*.tar.gz
cd ebs-auto-mount-*

# Run the installer (requires root on an EC2 instance)
sudo ./install.sh
```

### Method 2: Manual Installation from Package

If you prefer to install the components yourself after downloading and extracting the package:

```bash
# Copy binary to system location
sudo cp target/release/ebs-auto-mount /usr/local/bin/
sudo chmod +x /usr/local/bin/ebs-auto-mount

# Create configuration directory
sudo mkdir -p /etc/ebs-auto-mount

# Copy configuration files
sudo cp deployment/ebs-auto-mount.conf /etc/ebs-auto-mount/
sudo cp deployment/ebs-auto-mount.service /etc/systemd/system/
sudo cp deployment/ebs-auto-mount.timer /etc/systemd/system/

# Enable and start the service
sudo systemctl daemon-reload
sudo systemctl enable ebs-auto-mount.timer
sudo systemctl start ebs-auto-mount.timer
```

## Configuration

### Environment Variables

The application can be configured using environment variables. See [deployment/ENVIRONMENT_VARIABLES.md](deployment/ENVIRONMENT_VARIABLES.md) for complete documentation.

**Key Configuration Options:**
```bash
# Tag configuration
EBS_AUTO_MOUNT_SERVER_TAG_KEY=EBS-TAG-MOUNT-SERVER
EBS_AUTO_MOUNT_PATH_TAG_KEY=EBS-TAG-MOUNT-PATH

# Filesystem settings
EBS_AUTO_MOUNT_FILESYSTEM_TYPE=xfs
EBS_AUTO_MOUNT_AUTO_FORMAT=true

# Operational settings
EBS_AUTO_MOUNT_LOG_LEVEL=info
EBS_AUTO_MOUNT_DRY_RUN=false
```

### Command Line Options

```bash
# Show all available options
ebs-auto-mount --help

# Common usage patterns
sudo ebs-auto-mount --dry-run                    # Test without changes
sudo ebs-auto-mount --log-level debug           # Verbose logging
sudo ebs-auto-mount --filesystem-type ext4      # Use ext4 instead of XFS
sudo ebs-auto-mount --no-auto-format            # Don't format volumes
```

## Tag Configuration

### Instance Tags (Required)

Your EC2 instance must have the server tag that identifies which volumes belong to it:

```
Key: EBS-TAG-MOUNT-SERVER
Value: web-server-01
```

### Volume Tags (Required)

Each EBS volume must have matching tags:

```
Key: EBS-TAG-MOUNT-SERVER
Value: web-server-01

Key: EBS-TAG-MOUNT-PATH  
Value: /data
```

### Tag Matching Rules

- Tag matching is case-sensitive
- Whitespace is trimmed from tag values
- Volumes without required tags are skipped
- Volumes already attached to other instances are ignored

## Usage Examples

### Basic Usage

```bash
# Run once with default settings
sudo ebs-auto-mount

# Test what would happen without making changes
sudo ebs-auto-mount --dry-run

# Run with verbose logging
sudo ebs-auto-mount --log-level debug
```

### Custom Configuration

```bash
# Use custom tag keys
sudo ebs-auto-mount \
  --server-tag-key "MyServerTag" \
  --mount-path-tag-key "MyMountPath"

# Use ext4 filesystem instead of XFS
sudo ebs-auto-mount --filesystem-type ext4

# Don't automatically format volumes
sudo ebs-auto-mount --no-auto-format
```

### Service Management

```bash
# Check service status
sudo systemctl status ebs-auto-mount.timer

# View recent logs
sudo journalctl -u ebs-auto-mount --since "1 hour ago"

# Run service manually
sudo systemctl start ebs-auto-mount.service

# Stop automatic execution
sudo systemctl stop ebs-auto-mount.timer
```

## Troubleshooting

See [deployment/TROUBLESHOOTING.md](deployment/TROUBLESHOOTING.md) for detailed troubleshooting information.

### Common Issues

**Service not starting:**
```bash
# Check service status
sudo systemctl status ebs-auto-mount.service

# Check logs for errors
sudo journalctl -u ebs-auto-mount --no-pager
```

**Volumes not being discovered:**
```bash
# Verify instance tags
aws ec2 describe-instances --instance-ids $(curl -s http://169.254.169.254/latest/meta-data/instance-id)

# Check volume tags
aws ec2 describe-volumes --filters "Name=availability-zone,Values=$(curl -s http://169.254.169.254/latest/meta-data/placement/availability-zone)"
```

**Permission errors:**
```bash
# Verify IAM permissions
aws sts get-caller-identity
aws ec2 describe-instances --max-items 1
```

## Security Considerations

- **Root Privileges**: Required for filesystem operations and mounting
- **IAM Permissions**: Use least-privilege principle with provided IAM policy
- **Mount Path Validation**: Prevents directory traversal attacks
- **Safe Formatting**: Never formats volumes with existing filesystems
- **Configuration Security**: Secure configuration files with proper permissions

## Monitoring and Logging

### Log Locations

- **Systemd Journal**: `journalctl -u ebs-auto-mount`
- **Syslog**: `/var/log/syslog` (tagged as `ebs-auto-mount`)

### Log Levels

- `error`: Critical failures that prevent operation
- `warn`: Non-critical issues that may need attention
- `info`: Normal operational messages (default)
- `debug`: Detailed debugging information
- `trace`: Very verbose debugging (includes AWS API calls)

### Monitoring Integration

The service logs structured information suitable for monitoring systems:

```bash
# Example log entries
INFO ebs-auto-mount: Starting EBS volume discovery
INFO ebs-auto-mount: Found 2 matching volumes
INFO ebs-auto-mount: Successfully mounted volume vol-12345 to /data
ERROR ebs-auto-mount: Failed to attach volume vol-67890: AttachmentLimitExceeded
```

## Development

### Building from Source

```bash
# Clone the repository
git clone https://github.com/your-org/ebs-auto-mount.git
cd ebs-auto-mount

# Build in development mode
cargo build

# Build optimized release
cargo build --release

# Run in development mode
cargo run -- --dry-run --log-level debug
```

### Testing

```bash
# Run unit tests
cargo test

# Run tests with output
cargo test -- --nocapture

# Run specific test
cargo test test_tag_matching

# Check code formatting
cargo fmt --check

# Run clippy for linting
cargo clippy -- -D warnings

# Run integration tests (requires AWS credentials)
./build-package.sh
cd tests
./validate_prerequisites.sh  # Optional: check prerequisites
./integration_test.sh         # Run full AWS integration test
```

### Project Structure

```
├── src/
│   ├── main.rs              # CLI entry point and main orchestration
│   ├── cli.rs               # Command-line argument parsing
│   ├── models/              # Data structures and types
│   │   └── mod.rs           # Volume, instance, and configuration models
│   ├── services/            # Business logic services
│   │   ├── aws_client.rs    # AWS SDK client management
│   │   ├── metadata.rs      # EC2 instance metadata service
│   │   ├── discovery.rs     # EBS volume discovery and tag matching
│   │   ├── attachment.rs    # Volume attachment operations
│   │   ├── filesystem.rs    # Filesystem detection and formatting
│   │   ├── mount.rs         # Volume mounting operations
│   │   └── mod.rs           # Service module exports
│   └── errors/              # Error types and handling
│       └── mod.rs           # Comprehensive error definitions
├── deployment/              # Deployment and configuration files
│   ├── ebs-auto-mount.service    # Systemd service file
│   ├── ebs-auto-mount.timer      # Systemd timer file
│   ├── ebs-auto-mount.conf       # Configuration template
│   ├── iam-policy.json           # IAM policy template
│   ├── install.sh                # Installation script
│   ├── uninstall.sh              # Uninstallation script
│   ├── ENVIRONMENT_VARIABLES.md  # Configuration documentation
│   └── TROUBLESHOOTING.md        # Troubleshooting guide
├── Cargo.toml               # Rust project configuration
└── README.md               # This file
```

## Contributing

1. Fork the repository
2. Create a feature branch (`git checkout -b feature/amazing-feature`)
3. Make your changes
4. Add tests for new functionality
5. Ensure all tests pass (`cargo test`)
6. Format code (`cargo fmt`)
7. Run clippy (`cargo clippy`)
8. Commit your changes (`git commit -m 'Add amazing feature'`)
9. Push to the branch (`git push origin feature/amazing-feature`)
10. Open a Pull Request

## License

This project is licensed under the MIT License - see the [LICENSE](LICENSE) file for details.

## Support

- **Issues**: Report bugs and request features via GitHub Issues
- **Documentation**: See the `deployment/` directory for detailed configuration guides
- **AWS Documentation**: [Amazon EBS User Guide](https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/AmazonEBS.html)