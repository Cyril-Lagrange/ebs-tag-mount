#!/bin/bash
set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PACKAGE="$SCRIPT_DIR/../ebs-auto-mount-0.1.0.tar.gz"
TEST_DIR="/tmp/ebs-auto-mount-test"

echo "=== EBS Auto-Mount Package Test ==="
echo ""

# Step 1: Extract package
echo "Step 1: Extracting package..."
rm -rf "$TEST_DIR"
mkdir -p "$TEST_DIR"
tar -xzf "$PACKAGE" -C "$TEST_DIR"
echo "✓ Package extracted to $TEST_DIR"
echo ""

# Step 2: Run installation
echo "Step 2: Running installation..."
cd "$TEST_DIR/ebs-auto-mount-0.1.0"
sudo ./install.sh
echo "✓ Installation complete"

# Set log level to debug and re-run the service
echo "  → Setting log level to debug..."
sudo sed -i 's/^EBS_AUTO_MOUNT_LOG_LEVEL=.*/EBS_AUTO_MOUNT_LOG_LEVEL=debug/' /etc/ebs-auto-mount/ebs-auto-mount.conf
echo "  → Restarting service with debug logging..."
sudo systemctl stop ebs-auto-mount.service 2>/dev/null || true
sudo systemctl restart ebs-auto-mount.service
echo "  → Waiting for service to complete..."
sudo systemctl start ebs-auto-mount.service 2>/dev/null || true
sleep 5
echo ""

# Step 3: Check service status
echo "Step 3: Checking service status..."
sudo systemctl status ebs-auto-mount.service --no-pager || true
echo ""

# Step 4: Check if service is active
echo "Step 4: Verifying service is running..."
if sudo systemctl is-active --quiet ebs-auto-mount.service; then
    echo "✓ Service is active"
else
    echo "✗ Service is not active (oneshot service completed)"
fi
echo ""

# Step 5: Check timer status
echo "Step 5: Checking timer status..."
sudo systemctl status ebs-auto-mount.timer --no-pager || true
echo ""

# Step 6: Check logs with full output
echo "Step 6: Checking recent logs (with full output)..."
sudo journalctl -u ebs-auto-mount.service --no-pager -o cat --since "1 minute ago"
echo ""


# Step 7: Check mounted volumes
echo "Step 7: Checking for mounted EBS volumes..."
lsblk
echo ""
df -h | grep -E "(Filesystem|/mnt)" || echo "No volumes mounted under /mnt"
echo ""

 read -p "Press [Enter] key to cleanup..."

# Step 8: Cleanup
echo "Step 8: Cleaning up..."
cd "$SCRIPT_DIR"
sudo "$SCRIPT_DIR/../deployment/uninstall.sh"
rm -rf "$TEST_DIR"
echo "✓ Cleanup complete"
echo ""

echo "=== Test Complete ==="
