# Design Document

## Overview

The EBS Auto-Mount system is a Rust application that automatically discovers, attaches, formats, and mounts EBS volumes to EC2 instances based on tag matching. The system uses the AWS SDK for Rust to interact with EC2 and EBS APIs, and leverages Linux system calls for filesystem operations.

The application follows a pipeline architecture where each stage (discovery, attachment, formatting, mounting) processes volumes sequentially with proper error handling and logging at each step.

## Architecture

### High-Level Architecture

```mermaid
graph TD
    A[EBS Auto-Mount System] --> B[AWS Client Manager]
    A --> C[Instance Metadata Service]
    A --> D[Volume Discovery Service]
    A --> E[Volume Attachment Service]
    A --> F[Filesystem Service]
    A --> G[Mount Service]
    A --> H[Logging Service]
    
    B --> I[EC2 Client]
    B --> J[EBS Client]
    
    D --> K[Tag Matching Engine]
    F --> L[XFS Formatter]
    G --> M[Mount Manager]
```

### Processing Pipeline

```mermaid
sequenceDiagram
    participant Main as Main Process
    participant Meta as Metadata Service
    participant Disc as Discovery Service
    participant Att as Attachment Service
    participant FS as Filesystem Service
    participant Mount as Mount Service
    
    Main->>Meta: Get instance metadata & tags
    Main->>Disc: Discover matching EBS volumes
    Disc->>Main: Return candidate volumes
    
    loop For each volume
        Main->>Att: Attach volume to instance
        Att->>Main: Attachment complete
        Main->>FS: Check/format filesystem
        FS->>Main: Filesystem ready
        Main->>Mount: Mount to specified path
        Mount->>Main: Mount complete
    end
```

## Components and Interfaces

### 1. AWS Client Manager
**Purpose**: Manages AWS SDK clients and handles authentication/configuration

**Interface**:
```rust
pub struct AwsClientManager {
    ec2_client: aws_sdk_ec2::Client,
    region: String,
}

impl AwsClientManager {
    pub async fn new() -> Result<Self, AwsError>;
    pub fn ec2_client(&self) -> &aws_sdk_ec2::Client;
}
```

### 2. Instance Metadata Service
**Purpose**: Retrieves EC2 instance metadata including instance ID and tags

**Interface**:
```rust
pub struct InstanceMetadata {
    pub instance_id: String,
    pub availability_zone: String,
    pub tags: HashMap<String, String>,
}

pub struct MetadataService {
    client: AwsClientManager,
}

impl MetadataService {
    pub async fn get_instance_metadata(&self) -> Result<InstanceMetadata, MetadataError>;
    pub async fn get_server_tag_value(&self) -> Result<String, MetadataError>;
}
```

### 3. Volume Discovery Service
**Purpose**: Discovers EBS volumes that match the instance's server tag

**Interface**:
```rust
pub struct VolumeCandidate {
    pub volume_id: String,
    pub mount_path: String,
    pub current_state: VolumeState,
}

pub struct DiscoveryService {
    client: AwsClientManager,
}

impl DiscoveryService {
    pub async fn find_matching_volumes(&self, server_tag: &str, az: &str) -> Result<Vec<VolumeCandidate>, DiscoveryError>;
    fn filter_by_server_tag(&self, volumes: Vec<Volume>, server_tag: &str) -> Vec<VolumeCandidate>;
}
```

### 4. Volume Attachment Service
**Purpose**: Handles attaching EBS volumes to the EC2 instance

**Interface**:
```rust
pub struct AttachmentService {
    client: AwsClientManager,
}

impl AttachmentService {
    pub async fn attach_volume(&self, volume_id: &str, instance_id: &str) -> Result<String, AttachmentError>;
    pub async fn wait_for_attachment(&self, volume_id: &str) -> Result<(), AttachmentError>;
    fn get_next_device_name(&self) -> String;
}
```

### 5. Filesystem Service
**Purpose**: Manages filesystem detection and XFS formatting

**Interface**:
```rust
pub struct FilesystemService;

impl FilesystemService {
    pub fn has_filesystem(&self, device_path: &str) -> Result<bool, FilesystemError>;
    pub fn format_xfs(&self, device_path: &str) -> Result<(), FilesystemError>;
    pub fn get_device_path(&self, volume_id: &str) -> Result<String, FilesystemError>;
}
```

### 6. Mount Service
**Purpose**: Handles mounting formatted volumes to specified paths

**Interface**:
```rust
pub struct MountService;

impl MountService {
    pub fn create_mount_point(&self, path: &str) -> Result<(), MountError>;
    pub fn mount_volume(&self, device_path: &str, mount_path: &str) -> Result<(), MountError>;
    pub fn is_already_mounted(&self, mount_path: &str) -> Result<bool, MountError>;
    pub fn validate_mount_path(&self, path: &str) -> Result<(), MountError>;
}
```

## Data Models

### Core Data Structures

```rust
#[derive(Debug, Clone)]
pub struct EbsVolume {
    pub volume_id: String,
    pub mount_path: String,
    pub state: VolumeState,
    pub device_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum VolumeState {
    Available,
    InUse,
    Attaching,
    Attached,
    Detaching,
}

#[derive(Debug)]
pub struct ProcessingResult {
    pub volume_id: String,
    pub success: bool,
    pub error: Option<String>,
    pub mount_path: Option<String>,
}
```

### Configuration

```rust
#[derive(Debug, Clone)]
pub struct Config {
    pub server_tag_key: String,
    pub mount_path_tag_key: String,
    pub filesystem_type: String,
    pub device_prefix: String,
    pub max_attachment_wait_time: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server_tag_key: "EBS-TAG-MOUNT-SERVER".to_string(),
            mount_path_tag_key: "EBS-TAG-MOUNT-PATH".to_string(),
            filesystem_type: "xfs".to_string(),
            device_prefix: "/dev/xvd".to_string(),
            max_attachment_wait_time: Duration::from_secs(300),
        }
    }
}
```

## Error Handling

### Error Types Hierarchy

```rust
#[derive(Debug, thiserror::Error)]
pub enum EbsAutoMountError {
    #[error("AWS API error: {0}")]
    Aws(#[from] AwsError),
    
    #[error("Metadata error: {0}")]
    Metadata(#[from] MetadataError),
    
    #[error("Discovery error: {0}")]
    Discovery(#[from] DiscoveryError),
    
    #[error("Attachment error: {0}")]
    Attachment(#[from] AttachmentError),
    
    #[error("Filesystem error: {0}")]
    Filesystem(#[from] FilesystemError),
    
    #[error("Mount error: {0}")]
    Mount(#[from] MountError),
}
```

### Error Recovery Strategy

1. **AWS API Errors**: Retry with exponential backoff for transient errors
2. **Permission Errors**: Log and terminate with clear error message
3. **Volume-specific Errors**: Skip problematic volume and continue with others
4. **System Errors**: Log detailed error information and continue processing

## Testing Strategy

### Unit Testing
- Mock AWS SDK clients using `aws-smithy-mocks`
- Test each service component in isolation
- Validate error handling paths
- Test tag matching logic with various scenarios

### Integration Testing
- Test against localstack for AWS API interactions
- Use temporary filesystems for mount operations
- Validate end-to-end volume processing pipeline
- Test concurrent volume processing scenarios

### System Testing
- Deploy to test EC2 instance with real EBS volumes
- Validate tag-based discovery and matching
- Test filesystem formatting and mounting operations
- Verify cleanup and error recovery behaviors

### Test Data Management
- Use consistent test tags across test scenarios
- Create reusable test volume configurations
- Implement test cleanup procedures for AWS resources
- Mock system calls for filesystem operations in unit tests

## Security Considerations

### AWS Permissions
The application requires the following IAM permissions:
- `ec2:DescribeInstances` - Get instance metadata and tags
- `ec2:DescribeVolumes` - Discover available EBS volumes
- `ec2:AttachVolume` - Attach volumes to instances
- `ec2:DescribeVolumeStatus` - Monitor attachment progress

### System Permissions
- Root privileges required for filesystem formatting and mounting
- Validation of mount paths to prevent directory traversal
- Proper handling of device file permissions

### Input Validation
- Sanitize tag values to prevent injection attacks
- Validate mount paths are absolute and within allowed directories
- Verify volume IDs match expected AWS format patterns