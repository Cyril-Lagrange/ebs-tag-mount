#!/bin/bash
set -euo pipefail

# EBS Auto-Mount Uninstallation Script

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

stop_and_disable_service() {
    log_info "Stopping and disabling $SERVICE_NAME timer"
    
    if systemctl is-active --quiet "$SERVICE_NAME.timer"; then
        systemctl stop "$SERVICE_NAME.timer"
    fi
    
    if systemctl is-enabled --quiet "$SERVICE_NAME.timer" 2>/dev/null; then
        systemctl disable "$SERVICE_NAME.timer"
    fi
    
    # Also stop the service if it's running
    if systemctl is-active --quiet "$SERVICE_NAME.service"; then
        systemctl stop "$SERVICE_NAME.service"
    fi
}

remove_systemd_files() {
    log_info "Removing systemd service files"
    
    if [[ -f "$SYSTEMD_DIR/$SERVICE_NAME.service" ]]; then
        rm -f "$SYSTEMD_DIR/$SERVICE_NAME.service"
    fi
    
    if [[ -f "$SYSTEMD_DIR/$SERVICE_NAME.timer" ]]; then
        rm -f "$SYSTEMD_DIR/$SERVICE_NAME.timer"
    fi
    
    systemctl daemon-reload
}

remove_binary() {
    log_info "Removing binary"
    
    if [[ -f "$INSTALL_DIR/$SERVICE_NAME" ]]; then
        rm -f "$INSTALL_DIR/$SERVICE_NAME"
    fi
    
    # Remove wrapper script if it exists
    if [[ -f "$INSTALL_DIR/$SERVICE_NAME-wrapper" ]]; then
        rm -f "$INSTALL_DIR/$SERVICE_NAME-wrapper"
    fi
}

remove_config() {
    if [[ -d "$CONFIG_DIR" ]]; then
        log_warn "Configuration directory exists at $CONFIG_DIR"
        read -p "Remove configuration directory? [y/N]: " -n 1 -r
        echo
        if [[ $REPLY =~ ^[Yy]$ ]]; then
            log_info "Removing configuration directory"
            rm -rf "$CONFIG_DIR"
        else
            log_info "Keeping configuration directory"
        fi
    fi
}

main() {
    log_info "Starting EBS Auto-Mount uninstallation"
    
    check_root
    stop_and_disable_service
    remove_systemd_files
    remove_binary
    remove_config
    
    log_info "Uninstallation complete!"
}

# Show usage if --help is passed
if [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then
    echo "Usage: $0"
    echo
    echo "Uninstall EBS Auto-Mount service from EC2 instance"
    echo
    echo "This will:"
    echo "  - Stop and disable the systemd service and timer"
    echo "  - Remove systemd service files"
    echo "  - Remove the binary from $INSTALL_DIR"
    echo "  - Optionally remove configuration from $CONFIG_DIR"
    exit 0
fi

main "$@"