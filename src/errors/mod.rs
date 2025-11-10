//! Error types for the EBS Auto-Mount system

use thiserror::Error;

/// Main error type for the EBS Auto-Mount system
#[derive(Debug, Error)]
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
    
    #[error("Configuration error: {0}")]
    Config(#[from] ConfigError),
    
    #[error("System error: {0}")]
    System(String),
    
    #[error("Multiple errors occurred during volume processing")]
    Multiple(Vec<EbsAutoMountError>),
}

impl EbsAutoMountError {
    /// Check if error is recoverable (can retry operation)
    pub fn is_recoverable(&self) -> bool {
        match self {
            EbsAutoMountError::Aws(aws_err) => aws_err.is_recoverable(),
            EbsAutoMountError::Attachment(att_err) => att_err.is_recoverable(),
            EbsAutoMountError::System(_) => true,
            _ => false,
        }
    }
    
    /// Get error severity level
    pub fn severity(&self) -> ErrorSeverity {
        match self {
            EbsAutoMountError::Config(_) => ErrorSeverity::Critical,
            EbsAutoMountError::Metadata(MetadataError::TagNotFound { .. }) => ErrorSeverity::Critical,
            EbsAutoMountError::Aws(AwsError::PermissionDenied { .. }) => ErrorSeverity::Critical,
            EbsAutoMountError::Filesystem(FilesystemError::FilesystemExists { .. }) => ErrorSeverity::Warning,
            EbsAutoMountError::Mount(MountError::PathAlreadyMounted { .. }) => ErrorSeverity::Warning,
            _ => ErrorSeverity::Error,
        }
    }
}

/// Error severity levels for logging and handling decisions
#[derive(Debug, Clone, PartialEq)]
pub enum ErrorSeverity {
    Warning,  // Continue processing other volumes
    Error,    // Skip current volume, continue with others
    Critical, // Stop all processing
}

/// Configuration-related errors
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("Missing required configuration: {0}")]
    MissingRequired(String),
    
    #[error("Invalid configuration value for {key}: {value}")]
    InvalidValue { key: String, value: String },
    
    #[error("Configuration file error: {0}")]
    FileError(String),
    
    #[error("Environment variable error: {0}")]
    EnvironmentError(String),
}

/// AWS SDK related errors
#[derive(Debug, Error)]
pub enum AwsError {
    #[error("AWS configuration error: {0}")]
    Config(String),
    
    #[error("AWS API call failed for {operation}: {reason}")]
    ApiCall { operation: String, reason: String },
    
    #[error("AWS authentication failed: {0}")]
    Authentication(String),
    
    #[error("AWS permission denied for {operation}: {details}")]
    PermissionDenied { operation: String, details: String },
    
    #[error("AWS rate limit exceeded for {operation}, retry after {retry_after_seconds}s")]
    RateLimitExceeded { operation: String, retry_after_seconds: u64 },
    
    #[error("AWS service unavailable: {0}")]
    ServiceUnavailable(String),
    
    #[error("Invalid AWS region: {0}")]
    InvalidRegion(String),
}

impl AwsError {
    /// Check if this AWS error is recoverable with retry
    pub fn is_recoverable(&self) -> bool {
        matches!(
            self,
            AwsError::RateLimitExceeded { .. } | 
            AwsError::ServiceUnavailable(_) |
            AwsError::ApiCall { .. }
        )
    }
    
    /// Get suggested retry delay in seconds
    pub fn retry_delay_seconds(&self) -> Option<u64> {
        match self {
            AwsError::RateLimitExceeded { retry_after_seconds, .. } => Some(*retry_after_seconds),
            AwsError::ServiceUnavailable(_) => Some(30),
            AwsError::ApiCall { .. } => Some(5),
            _ => None,
        }
    }
}

/// Instance metadata service errors
#[derive(Debug, Error)]
pub enum MetadataError {
    #[error("Failed to retrieve instance metadata for {instance_id}: {reason}")]
    RetrievalFailed { instance_id: String, reason: String },
    
    #[error("Required tag '{tag_key}' not found on instance {instance_id}")]
    TagNotFound { tag_key: String, instance_id: String },
    
    #[error("Invalid instance metadata format for field '{field}': {details}")]
    InvalidFormat { field: String, details: String },
    
    #[error("Instance metadata service unavailable: {0}")]
    ServiceUnavailable(String),
    
    #[error("Instance {instance_id} not found or access denied")]
    InstanceNotFound { instance_id: String },
}

/// Volume discovery errors
#[derive(Debug, Error)]
pub enum DiscoveryError {
    #[error("Failed to query EBS volumes in {availability_zone}: {reason}")]
    QueryFailed { availability_zone: String, reason: String },
    
    #[error("No matching volumes found for server tag '{server_tag}' in {availability_zone}")]
    NoMatchingVolumes { server_tag: String, availability_zone: String },
    
    #[error("Invalid volume tag format on volume {volume_id}: tag '{tag_key}' has value '{tag_value}'")]
    InvalidTagFormat { volume_id: String, tag_key: String, tag_value: String },
    
    #[error("Volume {volume_id} missing required tag '{tag_key}'")]
    MissingRequiredTag { volume_id: String, tag_key: String },
    
    #[error("Access denied when querying volumes in {availability_zone}")]
    AccessDenied { availability_zone: String },
}

/// Volume attachment errors
#[derive(Debug, Clone, Error)]
pub enum AttachmentError {
    #[error("Failed to attach volume {volume_id} to instance {instance_id}: {reason}")]
    AttachmentFailed { volume_id: String, instance_id: String, reason: String },
    
    #[error("Attachment timeout for volume {volume_id} after {timeout_seconds}s")]
    AttachmentTimeout { volume_id: String, timeout_seconds: u64 },
    
    #[error("Volume {volume_id} is already attached to instance {instance_id}")]
    AlreadyAttached { volume_id: String, instance_id: String },
    
    #[error("Attachment limit exceeded for instance {instance_id} (current: {current_count}, max: {max_count})")]
    AttachmentLimitExceeded { instance_id: String, current_count: u32, max_count: u32 },
    
    #[error("Invalid device name '{device_name}' for volume {volume_id}")]
    InvalidDeviceName { device_name: String, volume_id: String },
    
    #[error("Volume {volume_id} is in invalid state '{current_state}' for attachment")]
    InvalidVolumeState { volume_id: String, current_state: String },
    
    #[error("Instance {instance_id} is not in running state")]
    InstanceNotRunning { instance_id: String },
}

impl AttachmentError {
    /// Check if attachment error is recoverable with retry
    pub fn is_recoverable(&self) -> bool {
        matches!(
            self,
            AttachmentError::AttachmentTimeout { .. } |
            AttachmentError::InvalidVolumeState { .. }
        )
    }
}

/// Filesystem operation errors
#[derive(Debug, Error)]
pub enum FilesystemError {
    #[error("Failed to detect filesystem on device {device} for volume {volume_id}: {reason}")]
    DetectionFailed { device: String, volume_id: String, reason: String },
    
    #[error("Failed to format device {device} (volume {volume_id}) with XFS: {reason}")]
    FormatFailed { device: String, volume_id: String, reason: String },
    
    #[error("Device {device} for volume {volume_id} not found")]
    DeviceNotFound { device: String, volume_id: String },
    
    #[error("Filesystem of type '{fs_type}' already exists on device {device} (volume {volume_id})")]
    FilesystemExists { device: String, volume_id: String, fs_type: String },
    
    #[error("Invalid device path '{device}' for volume {volume_id}: {reason}")]
    InvalidDevicePath { device: String, volume_id: String, reason: String },
    
    #[error("Insufficient permissions to format device {device}: {details}")]
    PermissionDenied { device: String, details: String },
    
    #[error("XFS formatting tools not available: {0}")]
    ToolsNotAvailable(String),
    
    #[error("Device {device} is busy or in use")]
    DeviceBusy { device: String },
}

/// Mount operation errors
#[derive(Debug, Error)]
pub enum MountError {
    #[error("Failed to create mount point {path} for volume {volume_id}: {reason}")]
    MountPointCreationFailed { path: String, volume_id: String, reason: String },
    
    #[error("Failed to mount device {device} (volume {volume_id}) to {path}: {reason}")]
    MountFailed { device: String, volume_id: String, path: String, reason: String },
    
    #[error("Mount path {path} is already in use by {existing_device}")]
    PathAlreadyMounted { path: String, existing_device: String },
    
    #[error("Invalid mount path '{path}' for volume {volume_id}: {reason}")]
    InvalidMountPath { path: String, volume_id: String, reason: String },
    
    #[error("Mount path validation failed for '{path}': {details}")]
    ValidationFailed { path: String, details: String },
    
    #[error("Insufficient permissions to mount at {path}: {details}")]
    PermissionDenied { path: String, details: String },
    
    #[error("Mount point {path} does not exist and cannot be created")]
    MountPointUnavailable { path: String },
    
    #[error("Device {device} is not ready for mounting")]
    DeviceNotReady { device: String },
    
    #[error("Filesystem type mismatch: expected {expected}, found {actual}")]
    FilesystemTypeMismatch { expected: String, actual: String },
}