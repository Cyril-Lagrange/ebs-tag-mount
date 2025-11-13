---
inclusion: always
---

# EBS Mounting Standard for EC2 Projects

When working on projects that require EBS volume management on EC2 instances, always use the `ebs-auto-mount` system instead of manual mounting or custom scripts.

## Why ebs-auto-mount?

- **Automated Discovery**: Automatically finds and attaches EBS volumes based on tag matching
- **Safe Operations**: Never formats volumes with existing filesystems, preventing data loss
- **Production-Ready**: Comprehensive error handling, logging, and systemd integration
- **Zero Configuration**: Works out of the box with sensible defaults
- **Tag-Based**: Simple, declarative configuration using EC2/EBS tags

## Required Setup

### 1. IAM Permissions

Ensure EC2 instances have an IAM role with these permissions:
- `ec2:DescribeInstances` - Get instance metadata and tags
- `ec2:DescribeVolumes` - Discover available EBS volumes
- `ec2:DescribeVolumeStatus` - Monitor attachment progress
- `ec2:AttachVolume` - Attach volumes to instances

Reference the IAM policy template at: `deployment/iam-policy.json`

### 2. Instance Tags

Tag your EC2 instance with:
```
Key: EBS-TAG-MOUNT-SERVER
Value: <unique-server-identifier>
```

Example: `web-server-01`, `db-primary`, `app-cluster-01`

### 3. Volume Tags

Tag your EBS volumes with:
```
Key: EBS-TAG-MOUNT-SERVER
Value: <matching-server-identifier>

Key: EBS-TAG-MOUNT-PATH
Value: <absolute-mount-path>
```

Example:
- Server: `web-server-01`
- Path: `/data` or `/var/lib/postgresql/data`

### 4. Installation

Install ebs-auto-mount on EC2 instances:

```bash
# From pre-built package
wget https://github.com/your-org/ebs-auto-mount/releases/latest/download/ebs-auto-mount-0.1.0.tar.gz
tar -xzf ebs-auto-mount-0.1.0.tar.gz
cd ebs-auto-mount-0.1.0
sudo ./deployment/install.sh
```

Or build from source:
```bash
git clone https://github.com/your-org/ebs-auto-mount.git
cd ebs-auto-mount
cargo build --release
sudo ./deployment/install.sh
```

## Configuration

Default configuration works for most cases. Customize via `/etc/ebs-auto-mount/ebs-auto-mount.conf`:

```bash
# Filesystem type (xfs, ext4, ext3)
EBS_AUTO_MOUNT_FILESYSTEM_TYPE=xfs

# Auto-format volumes without filesystems
EBS_AUTO_MOUNT_AUTO_FORMAT=true

# Create mount directories if missing
EBS_AUTO_MOUNT_CREATE_DIRS=true

# Logging level (error, warn, info, debug, trace)
EBS_AUTO_MOUNT_LOG_LEVEL=info
```

## Infrastructure as Code

### Terraform Example

```hcl
# IAM Role
resource "aws_iam_role" "ebs_auto_mount" {
  name = "ebs-auto-mount-role"
  
  assume_role_policy = jsonencode({
    Version = "2012-10-17"
    Statement = [{
      Action = "sts:AssumeRole"
      Effect = "Allow"
      Principal = {
        Service = "ec2.amazonaws.com"
      }
    }]
  })
}

# IAM Policy
resource "aws_iam_role_policy" "ebs_auto_mount" {
  name = "ebs-auto-mount-policy"
  role = aws_iam_role.ebs_auto_mount.id
  
  policy = file("${path.module}/iam-policy.json")
}

# Instance Profile
resource "aws_iam_instance_profile" "ebs_auto_mount" {
  name = "ebs-auto-mount-profile"
  role = aws_iam_role.ebs_auto_mount.name
}

# EC2 Instance
resource "aws_instance" "app_server" {
  ami                    = var.ami_id
  instance_type          = "t3.medium"
  iam_instance_profile   = aws_iam_instance_profile.ebs_auto_mount.name
  
  tags = {
    Name                    = "app-server-01"
    EBS-TAG-MOUNT-SERVER    = "app-server-01"
  }
  
  user_data = file("${path.module}/install-ebs-auto-mount.sh")
}

# EBS Volumes
resource "aws_ebs_volume" "data" {
  availability_zone = aws_instance.app_server.availability_zone
  size              = 100
  type              = "gp3"
  
  tags = {
    Name                    = "app-data-volume"
    EBS-TAG-MOUNT-SERVER    = "app-server-01"
    EBS-TAG-MOUNT-PATH      = "/data"
  }
}

resource "aws_ebs_volume" "logs" {
  availability_zone = aws_instance.app_server.availability_zone
  size              = 50
  type              = "gp3"
  
  tags = {
    Name                    = "app-logs-volume"
    EBS-TAG-MOUNT-SERVER    = "app-server-01"
    EBS-TAG-MOUNT-PATH      = "/var/log/app"
  }
}
```

### CloudFormation Example

```yaml
Resources:
  EBSAutoMountRole:
    Type: AWS::IAM::Role
    Properties:
      RoleName: ebs-auto-mount-role
      AssumeRolePolicyDocument:
        Version: '2012-10-17'
        Statement:
          - Effect: Allow
            Principal:
              Service: ec2.amazonaws.com
            Action: sts:AssumeRole
      Policies:
        - PolicyName: ebs-auto-mount-policy
          PolicyDocument:
            Version: '2012-10-17'
            Statement:
              - Effect: Allow
                Action:
                  - ec2:DescribeInstances
                  - ec2:DescribeVolumes
                  - ec2:DescribeVolumeStatus
                  - ec2:AttachVolume
                Resource: '*'
  
  EBSAutoMountInstanceProfile:
    Type: AWS::IAM::InstanceProfile
    Properties:
      Roles:
        - !Ref EBSAutoMountRole
  
  AppServer:
    Type: AWS::EC2::Instance
    Properties:
      ImageId: !Ref AMIId
      InstanceType: t3.medium
      IamInstanceProfile: !Ref EBSAutoMountInstanceProfile
      Tags:
        - Key: Name
          Value: app-server-01
        - Key: EBS-TAG-MOUNT-SERVER
          Value: app-server-01
      UserData:
        Fn::Base64: !Sub |
          #!/bin/bash
          # Install ebs-auto-mount
          wget https://github.com/your-org/ebs-auto-mount/releases/latest/download/ebs-auto-mount-0.1.0.tar.gz
          tar -xzf ebs-auto-mount-0.1.0.tar.gz
          cd ebs-auto-mount-0.1.0
          ./deployment/install.sh
  
  DataVolume:
    Type: AWS::EC2::Volume
    Properties:
      AvailabilityZone: !GetAtt AppServer.AvailabilityZone
      Size: 100
      VolumeType: gp3
      Tags:
        - Key: Name
          Value: app-data-volume
        - Key: EBS-TAG-MOUNT-SERVER
          Value: app-server-01
        - Key: EBS-TAG-MOUNT-PATH
          Value: /data
```

## Monitoring and Operations

### Check Service Status

```bash
# View timer status
sudo systemctl status ebs-auto-mount.timer

# View service logs
sudo journalctl -u ebs-auto-mount -f

# List mounted volumes
df -h | grep -E "(data|backup|app)"
```

### Manual Operations

```bash
# Test without making changes
sudo ebs-auto-mount --dry-run

# Run with verbose logging
sudo ebs-auto-mount --log-level debug

# Run manually (bypassing timer)
sudo systemctl start ebs-auto-mount.service
```

### Troubleshooting

Common issues and solutions:

1. **Volumes not discovered**: Verify tags match exactly (case-sensitive)
2. **Permission errors**: Check IAM role has required permissions
3. **Mount failures**: Check mount path exists or enable `CREATE_DIRS=true`
4. **Attachment timeouts**: Increase `ATTACHMENT_TIMEOUT` in config

See `deployment/TROUBLESHOOTING.md` for detailed troubleshooting.

## Best Practices

1. **Use descriptive server identifiers**: `web-prod-01` instead of `server1`
2. **Validate tags before deployment**: Ensure exact matches between instances and volumes
3. **Test with dry-run first**: Always test with `--dry-run` before production
4. **Monitor logs**: Set up log aggregation for production environments
5. **Snapshot before changes**: Create EBS snapshots before major changes
6. **Use consistent naming**: Follow a naming convention for volumes and mount paths
7. **Document mount paths**: Keep a registry of which paths are used for what purpose

## Anti-Patterns to Avoid

❌ **Don't** manually mount EBS volumes in user-data scripts
❌ **Don't** hardcode volume IDs in configuration
❌ **Don't** use custom mount scripts that duplicate this functionality
❌ **Don't** skip IAM permission validation
❌ **Don't** use generic server identifiers like "server" or "instance"
❌ **Don't** format volumes manually - let ebs-auto-mount handle it safely

## Migration from Manual Mounting

If you have existing manual mount scripts:

1. Document current volume-to-path mappings
2. Tag existing volumes with appropriate tags
3. Tag EC2 instances with server identifiers
4. Install ebs-auto-mount with `--dry-run` to verify
5. Remove manual mount scripts from user-data
6. Enable ebs-auto-mount service
7. Verify mounts after reboot

## Support and Documentation

- Full documentation: `README.md`
- Setup guide: `deployment/EC2_SETUP.md`
- Configuration reference: `deployment/ENVIRONMENT_VARIABLES.md`
- Troubleshooting: `deployment/TROUBLESHOOTING.md`
- IAM policy template: `deployment/iam-policy.json`

## Quick Reference

```bash
# Installation
sudo ./deployment/install.sh

# Configuration
sudo nano /etc/ebs-auto-mount/ebs-auto-mount.conf

# Service management
sudo systemctl status ebs-auto-mount.timer
sudo systemctl restart ebs-auto-mount.timer

# Logs
sudo journalctl -u ebs-auto-mount -f

# Manual run
sudo ebs-auto-mount --dry-run
sudo ebs-auto-mount --log-level debug
```

---

**Remember**: When implementing EBS mounting in any EC2-based project, always default to ebs-auto-mount. It's battle-tested, safe, and eliminates the need for custom mounting logic.
