# EC2 Instance Setup Guide

This guide walks through setting up an EC2 instance to use the EBS Auto-Mount system.

## Prerequisites

- AWS CLI configured with appropriate permissions
- Basic understanding of EC2, EBS, and IAM concepts

## Step 1: Create IAM Role and Policy

### Create the IAM Policy

```bash
# Create the policy from the template
aws iam create-policy \
  --policy-name EBSAutoMountPolicy \
  --policy-document file://deployment/iam-policy.json \
  --description "Policy for EBS Auto-Mount system"

# Note the policy ARN from the output
```

### Create IAM Role

```bash
# Create trust policy for EC2
cat > trust-policy.json << 'EOF'
{
  "Version": "2012-10-17",
  "Statement": [
    {
      "Effect": "Allow",
      "Principal": {
        "Service": "ec2.amazonaws.com"
      },
      "Action": "sts:AssumeRole"
    }
  ]
}
EOF

# Create the IAM role
aws iam create-role \
  --role-name EBSAutoMountRole \
  --assume-role-policy-document file://trust-policy.json \
  --description "Role for EBS Auto-Mount system"

# Attach the policy to the role
aws iam attach-role-policy \
  --role-name EBSAutoMountRole \
  --policy-arn arn:aws:iam::YOUR_ACCOUNT_ID:policy/EBSAutoMountPolicy

# Create instance profile
aws iam create-instance-profile \
  --instance-profile-name EBSAutoMountProfile

# Add role to instance profile
aws iam add-role-to-instance-profile \
  --instance-profile-name EBSAutoMountProfile \
  --role-name EBSAutoMountRole
```

## Step 2: Launch EC2 Instance

### Using AWS CLI

```bash
# Launch instance with the IAM role
aws ec2 run-instances \
  --image-id ami-0abcdef1234567890 \
  --count 1 \
  --instance-type t3.medium \
  --key-name your-key-pair \
  --security-group-ids sg-12345678 \
  --subnet-id subnet-12345678 \
  --iam-instance-profile Name=EBSAutoMountProfile \
  --tag-specifications 'ResourceType=instance,Tags=[{Key=Name,Value=EBS-Auto-Mount-Test},{Key=EBS-TAG-MOUNT-SERVER,Value=web-server-01}]' \
  --user-data file://user-data.sh
```

### User Data Script

Create `user-data.sh` for automatic setup:

```bash
#!/bin/bash
yum update -y

# Install required packages
yum install -y git curl wget

# Install Rust (if building from source)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source ~/.cargo/env

# Install AWS CLI v2 (if not already installed)
curl "https://awscli.amazonaws.com/awscli-exe-linux-x86_64.zip" -o "awscliv2.zip"
unzip awscliv2.zip
sudo ./aws/install

# Clone and build EBS Auto-Mount (optional - can also use pre-built binary)
# git clone https://github.com/your-org/ebs-auto-mount.git
# cd ebs-auto-mount
# cargo build --release
# sudo ./deployment/install.sh
```

### Using AWS Console

1. **Launch Instance:**
   - Choose appropriate AMI (Amazon Linux 2, Ubuntu, etc.)
   - Select instance type (t3.medium or larger recommended)
   - Configure instance details:
     - IAM role: `EBSAutoMountRole`
     - User data: Use script above (optional)

2. **Add Tags:**
   - `Name`: `EBS-Auto-Mount-Test`
   - `EBS-TAG-MOUNT-SERVER`: `web-server-01`

3. **Configure Security Group:**
   - Allow SSH access (port 22) from your IP
   - No additional ports needed for EBS Auto-Mount

## Step 3: Create and Configure EBS Volumes

### Create EBS Volumes

```bash
# Get instance availability zone
INSTANCE_ID=$(aws ec2 describe-instances \
  --filters "Name=tag:Name,Values=EBS-Auto-Mount-Test" \
  --query 'Reservations[].Instances[].InstanceId' \
  --output text)

AZ=$(aws ec2 describe-instances \
  --instance-ids $INSTANCE_ID \
  --query 'Reservations[].Instances[].Placement.AvailabilityZone' \
  --output text)

# Create volumes in the same AZ
aws ec2 create-volume \
  --size 10 \
  --volume-type gp3 \
  --availability-zone $AZ \
  --tag-specifications 'ResourceType=volume,Tags=[{Key=Name,Value=Data-Volume},{Key=EBS-TAG-MOUNT-SERVER,Value=web-server-01},{Key=EBS-TAG-MOUNT-PATH,Value=/data}]'

aws ec2 create-volume \
  --size 20 \
  --volume-type gp3 \
  --availability-zone $AZ \
  --tag-specifications 'ResourceType=volume,Tags=[{Key=Name,Value=Backup-Volume},{Key=EBS-TAG-MOUNT-SERVER,Value=web-server-01},{Key=EBS-TAG-MOUNT-PATH,Value=/backup}]'
```

### Tag Existing Volumes

```bash
# Tag existing volumes
aws ec2 create-tags \
  --resources vol-1234567890abcdef0 \
  --tags Key=EBS-TAG-MOUNT-SERVER,Value=web-server-01 \
         Key=EBS-TAG-MOUNT-PATH,Value=/data

aws ec2 create-tags \
  --resources vol-0987654321fedcba0 \
  --tags Key=EBS-TAG-MOUNT-SERVER,Value=web-server-01 \
         Key=EBS-TAG-MOUNT-PATH,Value=/backup
```

## Step 4: Install EBS Auto-Mount

### SSH to Instance

```bash
ssh -i your-key.pem ec2-user@your-instance-ip
```

### Install from Pre-built Binary

```bash
# Download pre-built binary (if available)
wget https://github.com/your-org/ebs-auto-mount/releases/latest/download/ebs-auto-mount
chmod +x ebs-auto-mount
sudo mv ebs-auto-mount /usr/local/bin/

# Download deployment files
wget https://github.com/your-org/ebs-auto-mount/archive/main.zip
unzip main.zip
cd ebs-auto-mount-main

# Install service
sudo ./deployment/install.sh /usr/local/bin/ebs-auto-mount
```

### Build from Source

```bash
# Install Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source ~/.cargo/env

# Clone repository
git clone https://github.com/your-org/ebs-auto-mount.git
cd ebs-auto-mount

# Build and install
cargo build --release
sudo ./deployment/install.sh
```

## Step 5: Configure and Test

### Verify Installation

```bash
# Check service status
sudo systemctl status ebs-auto-mount.timer

# View configuration
sudo cat /etc/ebs-auto-mount/ebs-auto-mount.conf

# Test with dry run
sudo ebs-auto-mount --dry-run --log-level debug
```

### Customize Configuration

```bash
# Edit configuration file
sudo nano /etc/ebs-auto-mount/ebs-auto-mount.conf

# Example customizations:
# EBS_AUTO_MOUNT_FILESYSTEM_TYPE=ext4
# EBS_AUTO_MOUNT_LOG_LEVEL=debug
# EBS_AUTO_MOUNT_AUTO_FORMAT=false

# Restart service after changes
sudo systemctl restart ebs-auto-mount.timer
```

### Manual Test Run

```bash
# Run manually to test
sudo ebs-auto-mount --log-level info

# Check mounted volumes
df -h
mount | grep /data
mount | grep /backup
```

## Step 6: Verify Operation

### Check Logs

```bash
# View service logs
sudo journalctl -u ebs-auto-mount -f

# Check for errors
sudo journalctl -u ebs-auto-mount --since "1 hour ago" | grep -i error
```

### Verify Mounts

```bash
# List all mounts
mount | grep -E "(data|backup)"

# Check filesystem types
df -T

# Test write access
sudo touch /data/test-file
sudo touch /backup/test-file
ls -la /data/ /backup/
```

### Monitor Timer

```bash
# Check timer status
sudo systemctl list-timers ebs-auto-mount*

# View timer logs
sudo journalctl -u ebs-auto-mount.timer
```

## Step 7: Production Considerations

### Security Hardening

```bash
# Secure configuration file
sudo chmod 600 /etc/ebs-auto-mount/ebs-auto-mount.conf
sudo chown root:root /etc/ebs-auto-mount/ebs-auto-mount.conf

# Review IAM permissions (principle of least privilege)
aws iam get-role-policy --role-name EBSAutoMountRole --policy-name EBSAutoMountPolicy
```

### Monitoring Setup

```bash
# Set up log rotation
sudo cat > /etc/logrotate.d/ebs-auto-mount << 'EOF'
/var/log/ebs-auto-mount.log {
    daily
    rotate 7
    compress
    delaycompress
    missingok
    notifempty
    create 644 root root
}
EOF

# Configure CloudWatch agent (optional)
# See AWS CloudWatch documentation for setup
```

### Backup Considerations

```bash
# Create snapshots of volumes before first use
aws ec2 create-snapshot \
  --volume-id vol-1234567890abcdef0 \
  --description "Initial snapshot before auto-mount"

# Set up automated snapshots (optional)
# Use AWS Backup or custom scripts
```

## Troubleshooting Common Setup Issues

### IAM Permission Issues

```bash
# Test IAM permissions
aws sts get-caller-identity
aws ec2 describe-instances --max-items 1

# If permissions fail, check:
# 1. Instance has correct IAM role attached
# 2. IAM role has correct policy attached
# 3. Policy has correct permissions
```

### Instance Metadata Issues

```bash
# Test metadata service access
curl -s http://169.254.169.254/latest/meta-data/instance-id
curl -s http://169.254.169.254/latest/meta-data/placement/availability-zone

# If metadata fails:
# 1. Check security groups allow outbound HTTPS
# 2. Verify instance is in VPC with internet access
# 3. Check if metadata service is disabled
```

### Volume Discovery Issues

```bash
# Check instance tags
aws ec2 describe-instances --instance-ids $(curl -s http://169.254.169.254/latest/meta-data/instance-id) \
  --query 'Reservations[].Instances[].Tags'

# Check volume tags
aws ec2 describe-volumes \
  --filters "Name=tag:EBS-TAG-MOUNT-SERVER,Values=web-server-01" \
  --query 'Volumes[].{VolumeId:VolumeId,Tags:Tags,State:State,AvailabilityZone:AvailabilityZone}'

# Verify tags match exactly (case-sensitive)
```

## Advanced Configuration

### Multiple Server Groups

```bash
# Use different server tags for different instance groups
# Web servers:
EBS-TAG-MOUNT-SERVER = "web-cluster-01"

# Database servers:
EBS-TAG-MOUNT-SERVER = "db-cluster-01"

# Application servers:
EBS-TAG-MOUNT-SERVER = "app-cluster-01"
```

### Custom Mount Paths

```bash
# Application-specific paths
EBS-TAG-MOUNT-PATH = "/opt/myapp/data"
EBS-TAG-MOUNT-PATH = "/var/lib/postgresql/data"
EBS-TAG-MOUNT-PATH = "/home/user/workspace"

# Ensure paths are absolute and secure
```

### Environment-Specific Configuration

```bash
# Development environment
EBS-TAG-MOUNT-SERVER = "dev-web-01"

# Staging environment  
EBS-TAG-MOUNT-SERVER = "staging-web-01"

# Production environment
EBS-TAG-MOUNT-SERVER = "prod-web-01"
```

This completes the EC2 instance setup for the EBS Auto-Mount system. The instance should now automatically discover, attach, format, and mount EBS volumes based on tag matching.