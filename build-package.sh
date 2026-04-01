#!/bin/bash
set -euo pipefail

# EBS Auto-Mount Build and Package Script
# This script builds the Rust executable and packages it with all necessary files for installation

# Configuration
PACKAGE_NAME="ebs-auto-mount"
VERSION=$(grep '^version = ' Cargo.toml | sed 's/version = "\(.*\)"/\1/')
BUILD_DIR="build"
PACKAGE_DIR="$BUILD_DIR/$PACKAGE_NAME-$VERSION"
ARCHIVE_NAME="$PACKAGE_NAME-$VERSION.tar.gz"

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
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

log_step() {
    echo -e "${BLUE}[STEP]${NC} $1"
}

check_dependencies() {
    log_step "Checking dependencies"
    
    # Check if cargo is installed
    if ! command -v cargo &> /dev/null; then
        log_error "Cargo is not installed. Please install Rust and Cargo."
        exit 1
    fi
    
    # Check if tar is installed
    if ! command -v tar &> /dev/null; then
        log_error "tar is not installed. Please install tar."
        exit 1
    fi
    
    log_info "All dependencies are available"
}

clean_build_dir() {
    log_step "Cleaning build directory"
    
    if [[ -d "$BUILD_DIR" ]]; then
        rm -rf "$BUILD_DIR"
        log_info "Removed existing build directory"
    fi
    
    mkdir -p "$PACKAGE_DIR"
    log_info "Created package directory: $PACKAGE_DIR"
}

build_executable() {
    log_step "Building Rust executable"
    
    log_info "Running cargo build --release..."
    if cargo build --release; then
        log_info "Build completed successfully"
    else
        log_error "Build failed"
        exit 1
    fi
    
    # Verify the binary exists
    if [[ ! -f "target/release/$PACKAGE_NAME" ]]; then
        log_error "Binary not found at target/release/$PACKAGE_NAME"
        exit 1
    fi
    
    # Create target/release subdirectory in package
    mkdir -p "$PACKAGE_DIR/target/release"
    
    # Copy binary to package directory under target/release
    cp "target/release/$PACKAGE_NAME" "$PACKAGE_DIR/target/release/"
    chmod +x "$PACKAGE_DIR/target/release/$PACKAGE_NAME"
    log_info "Copied executable to package directory (target/release/)"
}

copy_installation_scripts() {
    log_step "Copying installation scripts"
    
    # Copy install and uninstall scripts
    cp deployment/install.sh "$PACKAGE_DIR/"
    cp deployment/uninstall.sh "$PACKAGE_DIR/"
    chmod +x "$PACKAGE_DIR/install.sh"
    chmod +x "$PACKAGE_DIR/uninstall.sh"
    
    log_info "Copied installation scripts"
}

copy_configuration_files() {
    log_step "Copying configuration files"
    
    # Create deployment subdirectory in package
    mkdir -p "$PACKAGE_DIR/deployment"
    
    # Copy all deployment files
    cp deployment/ebs-auto-mount.conf "$PACKAGE_DIR/deployment/"
    cp deployment/ebs-auto-mount.service "$PACKAGE_DIR/deployment/"
    cp deployment/ebs-auto-mount.timer "$PACKAGE_DIR/deployment/"
    cp deployment/ebs-auto-mount-wrapper.sh "$PACKAGE_DIR/deployment/"
    cp deployment/iam-policy.json "$PACKAGE_DIR/deployment/"
    
    log_info "Copied configuration files"
}

copy_documentation() {
    log_step "Copying documentation"
    
    # Copy main README and LICENSE
    cp README.md "$PACKAGE_DIR/"
    cp LICENSE "$PACKAGE_DIR/"
    
    # Copy deployment documentation
    cp deployment/EC2_SETUP.md "$PACKAGE_DIR/deployment/"
    cp deployment/ENVIRONMENT_VARIABLES.md "$PACKAGE_DIR/deployment/"
    cp deployment/TROUBLESHOOTING.md "$PACKAGE_DIR/deployment/"
    
    log_info "Copied documentation files"
}

create_package_readme() {
    log_step "Creating package README"
    
    cat > "$PACKAGE_DIR/INSTALL.md" << EOF
# EBS Auto-Mount Installation Package

This package contains the EBS Auto-Mount service and all necessary files for installation.

## Quick Installation

1. Extract the package:
   \`\`\`bash
   tar -xzf $ARCHIVE_NAME
   cd $PACKAGE_NAME-$VERSION
   \`\`\`

2. Run the installation script as root:
   \`\`\`bash
   sudo ./install.sh
   \`\`\`

## Package Contents

- \`target/release/ebs-auto-mount\` - The main executable
- \`install.sh\` - Installation script (run as root)
- \`uninstall.sh\` - Uninstallation script (run as root)
- \`README.md\` - Complete documentation
- \`deployment/\` - Configuration files and additional documentation
  - \`ebs-auto-mount.conf\` - Configuration template
  - \`ebs-auto-mount.service\` - Systemd service file
  - \`ebs-auto-mount.timer\` - Systemd timer file
  - \`iam-policy.json\` - Required IAM policy
  - \`EC2_SETUP.md\` - EC2 instance setup guide
  - \`ENVIRONMENT_VARIABLES.md\` - Configuration reference
  - \`TROUBLESHOOTING.md\` - Troubleshooting guide

## Manual Installation

If you prefer to install manually:

1. Copy the binary:
   \`\`\`bash
   sudo cp target/release/ebs-auto-mount /usr/local/bin/
   sudo chmod +x /usr/local/bin/ebs-auto-mount
   \`\`\`

2. Create configuration directory:
   \`\`\`bash
   sudo mkdir -p /etc/ebs-auto-mount
   sudo cp deployment/ebs-auto-mount.conf /etc/ebs-auto-mount/
   \`\`\`

3. Install systemd files:
   \`\`\`bash
   sudo cp deployment/ebs-auto-mount.service /etc/systemd/system/
   sudo cp deployment/ebs-auto-mount.timer /etc/systemd/system/
   sudo systemctl daemon-reload
   \`\`\`

4. Enable and start the service:
   \`\`\`bash
   sudo systemctl enable ebs-auto-mount.timer
   sudo systemctl start ebs-auto-mount.timer
   \`\`\`

## Prerequisites

- Linux operating system (Amazon Linux 2, Ubuntu, RHEL, etc.)
- Root access for installation
- EC2 instance with appropriate IAM role (see deployment/iam-policy.json)
- Network access to AWS APIs

## Support

For detailed documentation, see README.md
For troubleshooting, see deployment/TROUBLESHOOTING.md

Version: $VERSION
Built: $(date -u +"%Y-%m-%d %H:%M:%S UTC")
EOF

    log_info "Created package installation guide"
}

create_archive() {
    log_step "Creating tar archive"
    
    cd "$BUILD_DIR"
    
    if tar -czf "$ARCHIVE_NAME" "$PACKAGE_NAME-$VERSION"; then
        log_info "Created archive: $BUILD_DIR/$ARCHIVE_NAME"
    else
        log_error "Failed to create archive"
        exit 1
    fi
    
    cd ..
    
    # Move archive to root directory for easy access
    mv "$BUILD_DIR/$ARCHIVE_NAME" "./"
    log_info "Archive available at: ./$ARCHIVE_NAME"
}

show_package_info() {
    log_step "Package Information"
    
    echo
    echo "Package: $PACKAGE_NAME-$VERSION"
    echo "Archive: $ARCHIVE_NAME"
    echo "Size: $(du -h "$ARCHIVE_NAME" | cut -f1)"
    echo
    echo "Contents:"
    tar -tzf "$ARCHIVE_NAME" | head -20
    if [[ $(tar -tzf "$ARCHIVE_NAME" | wc -l) -gt 20 ]]; then
        echo "... and $(( $(tar -tzf "$ARCHIVE_NAME" | wc -l) - 20 )) more files"
    fi
    echo
    echo "To install:"
    echo "  tar -xzf $ARCHIVE_NAME"
    echo "  cd $PACKAGE_NAME-$VERSION"
    echo "  sudo ./install.sh"
    echo
}

verify_package() {
    log_step "Verifying package contents"
    
    # Check that all required files are in the archive
    local required_files=(
        "target/release/ebs-auto-mount"
        "install.sh"
        "uninstall.sh"
        "README.md"
        "LICENSE"
        "INSTALL.md"
        "deployment/ebs-auto-mount.conf"
        "deployment/ebs-auto-mount.service"
        "deployment/ebs-auto-mount.timer"
        "deployment/iam-policy.json"
    )
    
    local missing_files=()
    local archive_contents=$(tar -tzf "$ARCHIVE_NAME")
    
    for file in "${required_files[@]}"; do
        if ! echo "$archive_contents" | grep -q "$PACKAGE_NAME-$VERSION/$file$"; then
            missing_files+=("$file")
        fi
    done
    
    if [[ ${#missing_files[@]} -eq 0 ]]; then
        log_info "All required files are present in the package"
    else
        log_error "Missing files in package:"
        for file in "${missing_files[@]}"; do
            echo "  - $file"
        done
        exit 1
    fi
}

main() {
    log_info "Starting EBS Auto-Mount build and package process"
    echo "Package: $PACKAGE_NAME-$VERSION"
    echo
    
    check_dependencies
    clean_build_dir
    build_executable
    copy_installation_scripts
    copy_configuration_files
    copy_documentation
    create_package_readme
    create_archive
    verify_package
    show_package_info
    
    log_info "Build and package process completed successfully!"
}

# Show usage if --help is passed
if [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then
    echo "Usage: $0"
    echo
    echo "Build EBS Auto-Mount and create installation package"
    echo
    echo "This script will:"
    echo "  1. Build the Rust executable in release mode"
    echo "  2. Create a package directory with all necessary files"
    echo "  3. Generate a tar.gz archive ready for distribution"
    echo
    echo "Output:"
    echo "  - $PACKAGE_NAME-VERSION.tar.gz (installation package)"
    echo "  - build/ directory (temporary build files)"
    echo
    echo "The generated package includes:"
    echo "  - ebs-auto-mount executable"
    echo "  - install.sh and uninstall.sh scripts"
    echo "  - Configuration files and systemd units"
    echo "  - Complete documentation"
    echo
    exit 0
fi

main "$@"