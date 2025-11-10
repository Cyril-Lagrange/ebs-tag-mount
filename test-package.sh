#!/bin/bash
set -e

PACKAGE="ebs-auto-mount-0.1.0.tar.gz"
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
sudo ./install.sh ./ebs-auto-mount
echo "✓ Installation complete"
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
    echo "✗ Service is not active"
fi
echo ""

# Step 5: Check timer status
echo "Step 5: Checking timer status..."
sudo systemctl status ebs-auto-mount.timer --no-pager || true
echo ""

# Step 6: Check logs with full output
echo "Step 6: Checking recent logs (with full output)..."
sudo journalctl -u ebs-auto-mount.service -n 50 --no-pager -o cat
echo ""

# Step 6b: Manually trigger the service to see real-time output
echo "Step 6b: Manually triggering service to see output..."
sudo systemctl start ebs-auto-mount.service
sleep 6
echo "Service output:"
sudo journalctl -u ebs-auto-mount.service -n 30 --no-pager --since "30 seconds ago"
echo ""

# Step 7: Check mounted volumes
echo "Step 7: Checking for mounted EBS volumes..."
lsblk
echo ""
df -h | grep -E "(Filesystem|/mnt)" || echo "No volumes mounted under /mnt"
echo ""

# Step 8: Cleanup
echo "Step 8: Cleaning up..."
cd -
sudo ./deployment/uninstall.sh
rm -rf "$TEST_DIR"
echo "✓ Cleanup complete"
echo ""

echo "=== Test Complete ==="
