# Troubleshooting Guide

This guide covers common issues and their solutions when using the EBS Auto-Mount system.

## Table of Contents

- [Service Issues](#service-issues)
- [Permission Problems](#permission-problems)
- [Volume Discovery Issues](#volume-discovery-issues)
- [Attachment Problems](#attachment-problems)
- [Filesystem Issues](#filesystem-issues)
- [Mount Problems](#mount-problems)
- [Configuration Issues](#configuration-issues)
- [AWS API Issues](#aws-api-issues)
- [Debugging Tips](#debugging-tips)

## Service Issues

### Service Won't Start

**Symptoms:**
- `systemctl start ebs-auto-mount.service` fails
- Service shows "failed" status

**Diagnosis:**
```bash
# Check service status
sudo systemctl status ebs-auto-mount.service

# View detailed logs
sudo journalctl -u ebs-auto-mount --no-pager

# Check if binary exists and is executable
ls -la /usr/local/bin/ebs-auto-mount
```

**Solutions:**
1. **Binary not found:**
   ```bash
   # Reinstall the service
   sudo ./deployment/install.sh
   ```

2. **Permission denied:**
   ```bash
   # Fix binary permissions
   sudo chmod +x /usr/local/bin/ebs-auto-mount
   ```

3. **Configuration file issues:**
   ```bash
   # Check configuration file
   sudo cat /etc/ebs-auto-mount/ebs-auto-mount.conf
   
   # Fix configuration file permissions
   sudo chown root:root /etc/ebs-auto-mount/ebs-auto-mount.conf
   sudo chmod 600 /etc/ebs-auto-mount/ebs-auto-mount.conf
   ```

### Timer Not Running

**Symptoms:**
- Service doesn't run automatically
- Timer shows inactive status

**Diagnosis:**
```bash
# Check timer status
sudo systemctl status ebs-auto-mount.timer

# List all timers
sudo systemctl list-timers ebs-auto-mount*
```

**Solutions:**
```bash
# Enable and start the timer
sudo systemctl enable ebs-auto-mount.timer
sudo systemctl start ebs-auto-mount.timer

# Reload systemd if service files were modified
sudo systemctl daemon-reload
```

## Permission Problems

### AWS Permission Denied

**Symptoms:**
- Error: "UnauthorizedOperation" in logs
- "Access Denied" when describing instances or volumes

**Diagnosis:**
```bash
# Test AWS permissions
aws sts get-caller-identity
aws ec2 describe-instances --max-items 1
aws ec2 describe-volumes --max-items 1
```

**Solutions:**
1. **Apply correct IAM policy:**
   ```bash
   # Create IAM policy from template
   aws iam create-policy \
     --policy-name EBSAutoMountPolicy \
     --policy-document file://deployment/iam-policy.json
   
   # Attach to instance role
   aws iam attach-role-policy \
     --role-name YourInstanceRole \
     --policy-arn arn:aws:iam::ACCOUNT:policy/EBSAutoMountPolicy
   ```

2. **Verify instance has IAM role:**
   ```bash
   # Check instance metadata
   curl http://169.254.169.254/latest/meta-data/iam/security-credentials/
   ```

### Filesystem Permission Denied

**Symptoms:**
- Error: "Permission denied" when creating mount points
- "Operation not permitted" during mount operations

**Diagnosis:**
```bash
# Check if running as root
whoami

# Check mount point permissions
ls -la /path/to/mount/point
```

**Solutions:**
```bash
# Run with sudo
sudo ebs-auto-mount

# Fix mount point permissions
sudo mkdir -p /path/to/mount/point
sudo chown root:root /path/to/mount/point
```

## Volume Discovery Issues

### No Volumes Found

**Symptoms:**
- Log message: "No matching volumes found"
- Volumes exist but aren't being discovered

**Diagnosis:**
```bash
# Check instance tags
aws ec2 describe-instances \
  --instance-ids $(curl -s http://169.254.169.254/latest/meta-data/instance-id) \
  --query 'Reservations[].Instances[].Tags'

# Check volume tags in same AZ
aws ec2 describe-volumes \
  --filters "Name=availability-zone,Values=$(curl -s http://169.254.169.254/latest/meta-data/placement/availability-zone)" \
  --query 'Volumes[].{VolumeId:VolumeId,Tags:Tags,State:State}'
```

**Solutions:**
1. **Missing instance tag:**
   ```bash
   # Add required tag to instance
   aws ec2 create-tags \
     --resources $(curl -s http://169.254.169.254/latest/meta-data/instance-id) \
     --tags Key=EBS-TAG-MOUNT-SERVER,Value=your-server-name
   ```

2. **Missing volume tags:**
   ```bash
   # Add required tags to volume
   aws ec2 create-tags \
     --resources vol-12345678 \
     --tags Key=EBS-TAG-MOUNT-SERVER,Value=your-server-name \
            Key=EBS-TAG-MOUNT-PATH,Value=/data
   ```

3. **Tag value mismatch:**
   - Ensure tag values match exactly (case-sensitive)
   - Check for extra whitespace in tag values

### Wrong Availability Zone

**Symptoms:**
- Volumes exist but in different AZ
- Error: "InvalidVolume.ZoneMismatch"

**Diagnosis:**
```bash
# Check instance AZ
curl -s http://169.254.169.254/latest/meta-data/placement/availability-zone

# Check volume AZ
aws ec2 describe-volumes --volume-ids vol-12345678 --query 'Volumes[].AvailabilityZone'
```

**Solutions:**
- Move volumes to the same AZ as the instance, or
- Launch instance in the same AZ as the volumes

## Attachment Problems

### Volume Already Attached

**Symptoms:**
- Error: "VolumeInUse" when trying to attach
- Volume shows "in-use" state

**Diagnosis:**
```bash
# Check volume attachment status
aws ec2 describe-volumes --volume-ids vol-12345678 \
  --query 'Volumes[].{State:State,Attachments:Attachments}'
```

**Solutions:**
1. **Volume attached to different instance:**
   ```bash
   # Detach from other instance (if safe)
   aws ec2 detach-volume --volume-id vol-12345678
   
   # Wait for detachment to complete
   aws ec2 wait volume-available --volume-ids vol-12345678
   ```

2. **Volume already attached to current instance:**
   - This is normal; the system will skip attachment and proceed to mounting

### Attachment Timeout

**Symptoms:**
- Error: "Attachment timeout exceeded"
- Volume stuck in "attaching" state

**Diagnosis:**
```bash
# Check volume status
aws ec2 describe-volume-status --volume-ids vol-12345678

# Check instance limits
aws ec2 describe-instance-attribute \
  --instance-id $(curl -s http://169.254.169.254/latest/meta-data/instance-id) \
  --attribute blockDeviceMapping
```

**Solutions:**
1. **Increase timeout:**
   ```bash
   # Run with longer timeout
   ebs-auto-mount --attachment-timeout 600
   ```

2. **Check attachment limits:**
   - Verify instance type supports additional volumes
   - Check if maximum number of volumes already attached

## Filesystem Issues

### Formatting Failed

**Symptoms:**
- Error: "Failed to format volume"
- mkfs command returns non-zero exit code

**Diagnosis:**
```bash
# Check if volume has existing filesystem
sudo file -s /dev/xvdf

# Check device permissions
ls -la /dev/xvdf

# Test formatting manually
sudo mkfs.xfs /dev/xvdf -f
```

**Solutions:**
1. **Device not ready:**
   ```bash
   # Wait for device to be available
   sleep 10
   sudo ebs-auto-mount
   ```

2. **Existing filesystem:**
   - The system should skip formatting if filesystem exists
   - Use `--dry-run` to verify behavior

3. **Insufficient space:**
   ```bash
   # Check volume size
   aws ec2 describe-volumes --volume-ids vol-12345678 \
     --query 'Volumes[].Size'
   ```

### Filesystem Detection Failed

**Symptoms:**
- Error: "Failed to detect filesystem"
- System tries to format volume with existing data

**Diagnosis:**
```bash
# Manually check filesystem
sudo blkid /dev/xvdf
sudo file -s /dev/xvdf

# Check device path mapping
lsblk
```

**Solutions:**
```bash
# Verify correct device path
sudo ebs-auto-mount --log-level debug

# Check if device needs time to appear
sleep 5 && sudo blkid /dev/xvdf
```

## Mount Problems

### Mount Point Creation Failed

**Symptoms:**
- Error: "Failed to create mount point"
- Permission denied creating directory

**Diagnosis:**
```bash
# Check parent directory permissions
ls -la $(dirname /path/to/mount/point)

# Check if path already exists
ls -la /path/to/mount/point
```

**Solutions:**
```bash
# Create parent directories
sudo mkdir -p $(dirname /path/to/mount/point)

# Fix permissions
sudo chown root:root $(dirname /path/to/mount/point)
```

### Mount Failed

**Symptoms:**
- Error: "Failed to mount volume"
- mount command returns error

**Diagnosis:**
```bash
# Check if already mounted
mount | grep /path/to/mount/point

# Test mount manually
sudo mount /dev/xvdf /path/to/mount/point

# Check filesystem type
sudo blkid /dev/xvdf
```

**Solutions:**
1. **Already mounted:**
   ```bash
   # Unmount first (if safe)
   sudo umount /path/to/mount/point
   ```

2. **Wrong filesystem type:**
   ```bash
   # Specify correct filesystem type
   ebs-auto-mount --filesystem-type ext4
   ```

3. **Corrupted filesystem:**
   ```bash
   # Check filesystem
   sudo fsck /dev/xvdf
   ```

## Configuration Issues

### Environment Variables Not Working

**Symptoms:**
- Configuration not applied
- Default values used instead of environment variables

**Diagnosis:**
```bash
# Check environment variables
env | grep EBS_AUTO_MOUNT

# Check configuration file
sudo cat /etc/ebs-auto-mount/ebs-auto-mount.conf
```

**Solutions:**
1. **Configuration file not sourced:**
   ```bash
   # Source configuration manually
   source /etc/ebs-auto-mount/ebs-auto-mount.conf
   sudo -E ebs-auto-mount
   ```

2. **Systemd service not using config:**
   ```bash
   # Update service file to source config
   sudo systemctl edit ebs-auto-mount.service
   ```

### Invalid Configuration Values

**Symptoms:**
- Error: "Invalid configuration"
- Service fails to start with config errors

**Diagnosis:**
```bash
# Test configuration
ebs-auto-mount --help

# Validate specific values
ebs-auto-mount --filesystem-type invalid-type
```

**Solutions:**
```bash
# Use valid configuration values
# Filesystem types: xfs, ext4, ext3
# Log levels: error, warn, info, debug, trace
# Boolean values: true, false
```

## AWS API Issues

### Rate Limiting

**Symptoms:**
- Error: "RequestLimitExceeded"
- Intermittent API failures

**Solutions:**
```bash
# Add delays between operations
# The system includes built-in retry logic

# Reduce frequency of timer execution
sudo systemctl edit ebs-auto-mount.timer
```

### Region Issues

**Symptoms:**
- Error: "InvalidRegion"
- Resources not found in expected region

**Diagnosis:**
```bash
# Check current region
aws configure get region
curl -s http://169.254.169.254/latest/meta-data/placement/region
```

**Solutions:**
```bash
# Set correct region
export AWS_REGION=us-west-2
ebs-auto-mount
```

## Debugging Tips

### Enable Debug Logging

```bash
# Run with debug logging
sudo ebs-auto-mount --log-level debug

# Or set in configuration
echo "EBS_AUTO_MOUNT_LOG_LEVEL=debug" | sudo tee -a /etc/ebs-auto-mount/ebs-auto-mount.conf
```

### Use Dry Run Mode

```bash
# Test without making changes
sudo ebs-auto-mount --dry-run --log-level debug
```

### Check System Resources

```bash
# Check disk space
df -h

# Check memory usage
free -h

# Check system logs
sudo journalctl --since "1 hour ago" | grep -i error
```

### Verify AWS Connectivity

```bash
# Test AWS API connectivity
aws ec2 describe-regions

# Test instance metadata service
curl -s http://169.254.169.254/latest/meta-data/
```

### Manual Testing Steps

```bash
# 1. Test instance metadata
curl -s http://169.254.169.254/latest/meta-data/instance-id

# 2. Test AWS permissions
aws ec2 describe-instances --max-items 1

# 3. Test volume discovery
aws ec2 describe-volumes --filters "Name=tag:EBS-TAG-MOUNT-SERVER,Values=your-server-name"

# 4. Test device detection
lsblk

# 5. Test filesystem detection
sudo blkid

# 6. Test mount points
mount | grep /your/mount/path
```

## Getting Help

If you continue to experience issues:

1. **Collect Information:**
   ```bash
   # System information
   uname -a
   cat /etc/os-release
   
   # Service logs
   sudo journalctl -u ebs-auto-mount --no-pager > ebs-auto-mount.log
   
   # Configuration
   sudo cat /etc/ebs-auto-mount/ebs-auto-mount.conf
   
   # AWS information
   aws sts get-caller-identity
   curl -s http://169.254.169.254/latest/meta-data/instance-id
   ```

2. **Run Debug Mode:**
   ```bash
   sudo ebs-auto-mount --dry-run --log-level trace > debug.log 2>&1
   ```

3. **Check GitHub Issues:** Search for similar problems in the project's GitHub issues

4. **Create Issue:** If no solution is found, create a new issue with:
   - System information
   - Complete error logs
   - Configuration files (remove sensitive data)
   - Steps to reproduce the problem