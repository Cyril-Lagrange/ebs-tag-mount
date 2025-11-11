# Implementation Plan

- [x] 1. Set up project structure and core dependencies
  - Create Rust project with Cargo.toml including AWS SDK, tokio, clap, and logging dependencies
  - Set up project directory structure with modules for services, models, and errors
  - Configure logging framework and basic CLI argument parsing
  - _Requirements: 4.3, 4.4_

- [x] 2. Implement core data models and error types
  - [x] 2.1 Create data models for EBS volumes and instance metadata
    - Define EbsVolume, VolumeState, InstanceMetadata, and ProcessingResult structs
    - Implement serialization/deserialization traits where needed
    - _Requirements: 1.1, 1.2, 3.1_

  - [x] 2.2 Implement comprehensive error handling system
    - Create error enums for each service component (MetadataError, DiscoveryError, etc.)
    - Implement thiserror traits for proper error propagation
    - Add error context and detailed error messages
    - _Requirements: 4.1, 4.2, 4.4_

  - [x] 2.3 Create configuration management
    - Implement Config struct with default values for tag keys and system settings
    - Add environment variable and CLI argument support for configuration
    - _Requirements: 1.3, 3.2_

- [x] 3. Implement AWS client management and authentication
  - [x] 3.1 Create AWS client manager
    - Implement AwsClientManager with EC2 client initialization
    - Handle AWS credential configuration and region detection
    - Add connection validation and error handling
    - _Requirements: 4.2, 5.5_

  - [x] 3.2 Implement instance metadata service
    - Create MetadataService to retrieve EC2 instance ID, AZ, and tags
    - Implement get_server_tag_value method to extract EBS-TAG-MOUNT-SERVER value
    - Add validation for required instance tags
    - _Requirements: 1.1, 4.2_

- [x] 4. Implement EBS volume discovery and tag matching
  - [x] 4.1 Create volume discovery service
    - Implement DiscoveryService to query EBS volumes in the same availability zone
    - Add tag-based filtering to match volumes with instance server tag
    - Extract mount path from EBS-TAG-MOUNT-PATH tag
    - _Requirements: 1.2, 1.3, 3.2_

  - [x] 4.2 Implement tag matching logic
    - Create robust tag comparison that handles case sensitivity and whitespace
    - Add validation for required tags on both instances and volumes
    - Filter out volumes that are already attached to other instances
    - _Requirements: 1.3, 5.2_

- [x] 5. Implement volume attachment functionality
  - [x] 5.1 Create attachment service
    - Implement AttachmentService with volume attachment logic
    - Add device name generation for Linux instances (/dev/xvdf, /dev/xvdg, etc.)
    - Handle attachment state monitoring and waiting
    - _Requirements: 1.4, 1.5_

  - [x] 5.2 Add attachment validation and safety checks
    - Verify volume is not already attached to current instance
    - Check attachment limits and handle AttachmentLimitExceeded errors
    - Implement timeout handling for attachment operations
    - _Requirements: 5.2, 4.1, 1.5_

- [x] 6. Implement filesystem detection and formatting
  - [x] 6.1 Create filesystem service
    - Implement FilesystemService to detect existing filesystems on attached volumes
    - Add device path resolution from volume ID to Linux device path
    - Create filesystem validation using system commands
    - _Requirements: 2.1, 5.1_

  - [x] 6.2 Implement XFS formatting functionality
    - Add XFS formatting using mkfs.xfs system command
    - Implement formatting validation and error handling
    - Add safety checks to prevent formatting volumes with existing data
    - _Requirements: 2.2, 2.3, 5.1_

- [x] 7. Implement volume mounting functionality
  - [x] 7.1 Create mount service
    - Implement MountService with mount point creation and validation
    - Add mount path validation to ensure absolute paths and security
    - Check for existing mounts at target paths
    - _Requirements: 3.1, 3.3, 5.3, 5.4_

  - [x] 7.2 Implement volume mounting operations
    - Add mount command execution with proper mount options for XFS
    - Implement mount verification to ensure successful mounting
    - Handle mount conflicts and provide clear error messages
    - _Requirements: 3.4, 3.5, 4.4_

- [x] 8. Create main application orchestration
  - [x] 8.1 Implement main processing pipeline
    - Create main function that orchestrates the complete workflow
    - Implement sequential processing of discovered volumes
    - Add progress logging and status reporting for each operation
    - _Requirements: 1.1, 1.2, 1.3, 1.4, 1.5_

  - [x] 8.2 Add comprehensive logging and monitoring
    - Implement structured logging for all major operations
    - Add detailed error logging with volume IDs and specific failure reasons
    - Create summary reporting of successful and failed operations
    - _Requirements: 4.1, 4.3, 4.4_

- [x] 9. Add safety validations and edge case handling
  - [x] 9.1 Implement comprehensive safety checks
    - Add validation that prevents operations on volumes with existing filesystems
    - Implement checks for sufficient permissions and graceful permission error handling, including that you have permission to create the mount point and mount the file system, before starting anything
    - Add validation for mount path security (prevent directory traversal)
    - _Requirements: 5.1, 5.3, 5.5_

  - [x] 9.2 Handle edge cases and error scenarios
    - Implement handling for missing tags on volumes or instances
    - Add graceful handling of AWS API rate limits and transient errors
    - Create cleanup procedures for partial failures
    - _Requirements: 4.1, 4.2, 3.2_

- [ ] 10. Create comprehensive test suite
  - [ ] 10.1 Write unit tests for core services
    - Create unit tests for tag matching logic with various scenarios
    - Test error handling paths for each service component
    - Mock AWS SDK clients for isolated testing
    - _Requirements: 1.3, 4.1, 4.2_

  - [x] 10.2 Implement integration tests
    - Create integration tests that will create temporary EC2 instance and EBS volumes with appropriate tags
    - The ebs-auto-mount service should be installed via the user data by copying it to a temporary S3 bucket (user data should also install awscli)
    - The test should validat that after reboot the EBD volumes are remounted correctly and that When new EBS volumes are created with the correct TAGs, they get mounted automatically when the timer triggers
    - _Requirements: 1.1, 2.2, 3.4_

- [x] 11. Create deployment and configuration documentation
  - [x] 11.1 Create deployment scripts and configuration
    - Write systemd service file for running as a system service
    - Create IAM policy template with required permissions
    - Add configuration examples and environment variable documentation
    - _Requirements: 5.5, 4.2_

  - [x] 11.2 Add operational documentation
    - Create README with installation and usage instructions
    - Document required AWS permissions and EC2 instance setup
    - Add troubleshooting guide for common error scenarios
    - _Requirements: 4.4, 5.5_

- [x] 12. Create a script that will build the executable and package it in a tar file ready for installation
    - install and uninstall script should be included in the tar file
    - Documentation should be included in the tar file