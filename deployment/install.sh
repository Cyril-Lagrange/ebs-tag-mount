#!/bin/bash
set -euo pipefail

# EBS Auto-Mount Installation Script
# This script installs the EBS Auto-Mount service on an EC2 instance

INSTALL_DIR="/usr/local/bin"
CONFIG_DIR="/etc/ebs-auto-mount"
SYSTEMD_DIR="/etc/systemd/system"
SERVICE_NAME="ebs-auto-mount"

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

log_info() {
    echo -e "${GREEN}[INFO]${NC} $1"
}

log_warn() {
    echo -e "${YELLOW}[WARN]${NC} $1"
}

log_error() {
    echo -e "${RED}[ERROR]${NC} $1"
}

check_root() {
    if [[ $EUID -ne 0 ]]; then
        log_error "This script must be run as root"
        exit 1
    fi
}

check_ec2_instance() {
    if ! curl -s --max-time 5 http://169.254.169.254/latest/meta-data/instance-id > /dev/null 2>&1; then
        log_error "This script must be run on an EC2 instance"
        exit 1
    fi
    log_info "Confirmed running on EC2 instance"
}

install_binary() {
    local binary_path="$1"
    
    if [[ ! -f "$binary_path" ]]; then
        log_error "Binary not found at $binary_path"
        log_error "If running from extracted package, ensure target/release/ebs-auto-mount exists"
        log_error "If building from source, run: cargo build --release"
        exit 1
    fi
    
    log_info "Installing binary to $INSTALL_DIR/$SERVICE_NAME"
    cp "$binary_path" "$INSTALL_DIR/$SERVICE_NAME"
    chmod +x "$INSTALL_DIR/$SERVICE_NAME"
    
    # Install wrapper script
    local wrapper_script="deployment/ebs-auto-mount-wrapper.sh"
    if [[ -f "$wrapper_script" ]]; then
        log_info "Installing wrapper script"
        cp "$wrapper_script" "$INSTALL_DIR/$SERVICE_NAME-wrapper"
        chmod +x "$INSTALL_DIR/$SERVICE_NAME-wrapper"
    else
        log_warn "Wrapper script not found, service may not persist mounts correctly"
    fi
}

create_config_dir() {
    log_info "Creating configuration directory at $CONFIG_DIR"
    mkdir -p "$CONFIG_DIR"
}

install_config() {
    local config_file="deployment/ebs-auto-mount.conf"
    
    if [[ -f "$config_file" ]]; then
        log_info "Installing configuration file"
        cp "$config_file" "$CONFIG_DIR/"
    else
        log_warn "Configuration file not found, creating default"
        cat > "$CONFIG_DIR/ebs-auto-mount.conf" << 'EOF'
EBS_AUTO_MOUNT_SERVER_TAG_KEY=EBS-TAG-MOUNT-SERVER
EBS_AUTO_MOUNT_PATH_TAG_KEY=EBS-TAG-MOUNT-PATH
EBS_AUTO_MOUNT_FILESYSTEM_TYPE=xfs
EBS_AUTO_MOUNT_AUTO_FORMAT=true
EBS_AUTO_MOUNT_CREATE_DIRS=true
EBS_AUTO_MOUNT_ATTACHMENT_TIMEOUT=300
EBS_AUTO_MOUNT_LOG_LEVEL=info
EBS_AUTO_MOUNT_DRY_RUN=false
EOF
    fi
}

install_systemd_service() {
    local service_file="deployment/ebs-auto-mount.service"
    local timer_file="deployment/ebs-auto-mount.timer"
    
    if [[ -f "$service_file" ]]; then
        log_info "Installing systemd service file"
        cp "$service_file" "$SYSTEMD_DIR/"
    else
        log_error "Service file not found at $service_file"
        exit 1
    fi
    
    if [[ -f "$timer_file" ]]; then
        log_info "Installing systemd timer file"
        cp "$timer_file" "$SYSTEMD_DIR/"
    else
        log_error "Timer file not found at $timer_file"
        exit 1
    fi
    
    # Update service file to use config file as EnvironmentFile
    sed -i "/^\[Service\]/a EnvironmentFile=$CONFIG_DIR/ebs-auto-mount.conf" \
        "$SYSTEMD_DIR/ebs-auto-mount.service"
}

enable_service() {
    log_info "Reloading systemd daemon"
    systemctl daemon-reload
    
    log_info "Enabling $SERVICE_NAME timer"
    systemctl enable "$SERVICE_NAME.timer"
    
    log_info "Starting $SERVICE_NAME timer"
    systemctl start "$SERVICE_NAME.timer"
}

check_iam_permissions() {
    log_info "Checking IAM permissions..."
    
    # Test basic EC2 describe permissions
    if ! aws ec2 describe-instances --max-items 1 > /dev/null 2>&1; then
        log_warn "Unable to verify IAM permissions. Please ensure the instance has the required permissions."
        log_warn "See deployment/iam-policy.json for the required IAM policy."
    else
        log_info "Basic IAM permissions verified"
    fi
}

show_status() {
    log_info "Installation complete!"
    echo
    echo "Service status:"
    systemctl status "$SERVICE_NAME.timer" --no-pager || true
    echo
    echo "To check logs:"
    echo "  journalctl -u $SERVICE_NAME -f"
    echo
    echo "To run manually:"
    echo "  $INSTALL_DIR/$SERVICE_NAME --help"
    echo
    echo "Configuration file:"
    echo "  $CONFIG_DIR/ebs-auto-mount.conf"
}

main() {
    # Default to target/release/ebs-auto-mount in the current directory
    local binary_path="${1:-./target/release/ebs-auto-mount}"
    
    log_info "Starting EBS Auto-Mount installation"
    
    check_root
    check_ec2_instance
    install_binary "$binary_path"
    create_config_dir
    install_config
    install_systemd_service
    enable_service
    check_iam_permissions
    show_status
}

# Show usage if --help is passed
if [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then
    echo "Usage: $0 [binary_path]"
    echo
    echo "Install EBS Auto-Mount service on EC2 instance"
    echo
    echo "Arguments:"
    echo "  binary_path    Path to ebs-auto-mount binary (default: ./target/release/ebs-auto-mount)"
    echo
    echo "Example:"
    echo "  $0"
    echo "  $0 /path/to/ebs-auto-mount"
    exit 0
fi

main "$@"