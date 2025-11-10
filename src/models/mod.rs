//! Data models for the EBS Auto-Mount system

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;

/// Configuration for the EBS Auto-Mount system
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Tag key used to match EC2 instances with EBS volumes
    pub server_tag_key: String,
    /// Tag key on EBS volumes that specifies the mount path
    pub mount_path_tag_key: String,
    /// Filesystem type to use when formatting volumes
    pub filesystem_type: String,
    /// Device prefix for Linux block devices
    pub device_prefix: String,
    /// Maximum time to wait for volume attachment completion
    #[serde(with = "duration_serde")]
    pub max_attachment_wait_time: Duration,
    /// Whether to format volumes that don't have a filesystem
    pub auto_format: bool,
    /// Whether to create mount directories if they don't exist
    pub create_mount_dirs: bool,
    /// Log level for the application
    pub log_level: String,
    /// Dry run mode - don't make actual changes
    pub dry_run: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server_tag_key: "EBS-TAG-MOUNT-SERVER".to_string(),
            mount_path_tag_key: "EBS-TAG-MOUNT-PATH".to_string(),
            filesystem_type: "xfs".to_string(),
            device_prefix: "/dev/xvd".to_string(),
            max_attachment_wait_time: Duration::from_secs(300),
            auto_format: true,
            create_mount_dirs: true,
            log_level: "info".to_string(),
            dry_run: false,
        }
    }
}

impl Config {
    /// Load configuration from environment variables and CLI arguments
    pub fn load() -> Result<Self, crate::errors::ConfigError> {
        let mut config = Self::default();
        
        // Load from environment variables
        config.load_from_env()?;
        
        Ok(config)
    }
    
    /// Load configuration values from environment variables
    fn load_from_env(&mut self) -> Result<(), crate::errors::ConfigError> {
        use std::env;
        
        if let Ok(value) = env::var("EBS_AUTO_MOUNT_SERVER_TAG_KEY") {
            self.server_tag_key = value;
        }
        
        if let Ok(value) = env::var("EBS_AUTO_MOUNT_PATH_TAG_KEY") {
            self.mount_path_tag_key = value;
        }
        
        if let Ok(value) = env::var("EBS_AUTO_MOUNT_FILESYSTEM_TYPE") {
            self.filesystem_type = value;
        }
        
        if let Ok(value) = env::var("EBS_AUTO_MOUNT_DEVICE_PREFIX") {
            self.device_prefix = value;
        }
        
        if let Ok(value) = env::var("EBS_AUTO_MOUNT_ATTACHMENT_TIMEOUT") {
            let timeout_secs: u64 = value.parse()
                .map_err(|_| crate::errors::ConfigError::InvalidValue {
                    key: "EBS_AUTO_MOUNT_ATTACHMENT_TIMEOUT".to_string(),
                    value: value.clone(),
                })?;
            self.max_attachment_wait_time = Duration::from_secs(timeout_secs);
        }
        
        if let Ok(value) = env::var("EBS_AUTO_MOUNT_AUTO_FORMAT") {
            self.auto_format = value.parse()
                .map_err(|_| crate::errors::ConfigError::InvalidValue {
                    key: "EBS_AUTO_MOUNT_AUTO_FORMAT".to_string(),
                    value: value.clone(),
                })?;
        }
        
        if let Ok(value) = env::var("EBS_AUTO_MOUNT_CREATE_DIRS") {
            self.create_mount_dirs = value.parse()
                .map_err(|_| crate::errors::ConfigError::InvalidValue {
                    key: "EBS_AUTO_MOUNT_CREATE_DIRS".to_string(),
                    value: value.clone(),
                })?;
        }
        
        if let Ok(value) = env::var("EBS_AUTO_MOUNT_LOG_LEVEL") {
            self.log_level = value;
        }
        
        if let Ok(value) = env::var("EBS_AUTO_MOUNT_DRY_RUN") {
            self.dry_run = value.parse()
                .map_err(|_| crate::errors::ConfigError::InvalidValue {
                    key: "EBS_AUTO_MOUNT_DRY_RUN".to_string(),
                    value: value.clone(),
                })?;
        }
        
        Ok(())
    }
    
    /// Validate configuration values
    pub fn validate(&self) -> Result<(), crate::errors::ConfigError> {
        if self.server_tag_key.is_empty() {
            return Err(crate::errors::ConfigError::MissingRequired(
                "server_tag_key cannot be empty".to_string()
            ));
        }
        
        if self.mount_path_tag_key.is_empty() {
            return Err(crate::errors::ConfigError::MissingRequired(
                "mount_path_tag_key cannot be empty".to_string()
            ));
        }
        
        if !matches!(self.filesystem_type.as_str(), "xfs" | "ext4" | "ext3") {
            return Err(crate::errors::ConfigError::InvalidValue {
                key: "filesystem_type".to_string(),
                value: self.filesystem_type.clone(),
            });
        }
        
        if !self.device_prefix.starts_with("/dev/") {
            return Err(crate::errors::ConfigError::InvalidValue {
                key: "device_prefix".to_string(),
                value: self.device_prefix.clone(),
            });
        }
        
        if self.max_attachment_wait_time.as_secs() < 30 {
            return Err(crate::errors::ConfigError::InvalidValue {
                key: "max_attachment_wait_time".to_string(),
                value: format!("{}s (minimum 30s)", self.max_attachment_wait_time.as_secs()),
            });
        }
        
        Ok(())
    }
    
    /// Override configuration with CLI arguments
    pub fn override_with_cli(&mut self, cli_args: &CliArgs) {
        if let Some(ref server_tag) = cli_args.server_tag_key {
            self.server_tag_key = server_tag.clone();
        }
        
        if let Some(ref mount_tag) = cli_args.mount_path_tag_key {
            self.mount_path_tag_key = mount_tag.clone();
        }
        
        if let Some(ref fs_type) = cli_args.filesystem_type {
            self.filesystem_type = fs_type.clone();
        }
        
        if let Some(timeout) = cli_args.attachment_timeout {
            self.max_attachment_wait_time = Duration::from_secs(timeout);
        }
        
        if let Some(auto_format) = cli_args.auto_format {
            self.auto_format = auto_format;
        }
        
        if let Some(create_dirs) = cli_args.create_mount_dirs {
            self.create_mount_dirs = create_dirs;
        }
        
        if let Some(ref log_level) = cli_args.log_level {
            self.log_level = log_level.clone();
        }
        
        if cli_args.dry_run {
            self.dry_run = true;
        }
    }
}

/// CLI arguments structure for clap
#[derive(Debug, Clone)]
pub struct CliArgs {
    /// Override server tag key
    pub server_tag_key: Option<String>,
    /// Override mount path tag key
    pub mount_path_tag_key: Option<String>,
    /// Override filesystem type
    pub filesystem_type: Option<String>,
    /// Override attachment timeout in seconds
    pub attachment_timeout: Option<u64>,
    /// Override auto format setting
    pub auto_format: Option<bool>,
    /// Override create mount directories setting
    pub create_mount_dirs: Option<bool>,
    /// Override log level
    pub log_level: Option<String>,
    /// Enable dry run mode
    pub dry_run: bool,
}

/// EC2 instance metadata retrieved from AWS API
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceMetadata {
    pub instance_id: String,
    pub availability_zone: String,
    pub tags: HashMap<String, String>,
}

impl InstanceMetadata {
    /// Get the server tag value for volume matching
    pub fn get_server_tag(&self, tag_key: &str) -> Option<&String> {
        self.tags.get(tag_key)
    }
    
    /// Check if instance has required server tag
    pub fn has_server_tag(&self, tag_key: &str) -> bool {
        self.tags.contains_key(tag_key)
    }
}

/// EBS volume information with processing state
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EbsVolume {
    pub volume_id: String,
    pub mount_path: String,
    pub state: VolumeState,
    pub device_path: Option<String>,
}

impl EbsVolume {
    /// Create a new EBS volume instance
    pub fn new(volume_id: String, mount_path: String, state: VolumeState) -> Self {
        Self {
            volume_id,
            mount_path,
            state,
            device_path: None,
        }
    }
    
    /// Set the device path after attachment
    pub fn set_device_path(&mut self, device_path: String) {
        self.device_path = Some(device_path);
    }
    
    /// Check if volume is ready for attachment
    pub fn is_attachable(&self) -> bool {
        matches!(self.state, VolumeState::Available)
    }
    
    /// Check if volume is attached
    pub fn is_attached(&self) -> bool {
        matches!(self.state, VolumeState::Attached)
    }
}

/// Volume state enumeration matching AWS EBS states
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VolumeState {
    Available,
    #[serde(rename = "in-use")]
    InUse,
    Attaching,
    Attached,
    Detaching,
}

impl From<&str> for VolumeState {
    fn from(state: &str) -> Self {
        match state {
            "available" => VolumeState::Available,
            "in-use" => VolumeState::InUse,
            "attaching" => VolumeState::Attaching,
            "attached" => VolumeState::Attached,
            "detaching" => VolumeState::Detaching,
            _ => VolumeState::Available, // Default fallback
        }
    }
}

/// Volume candidate for processing discovered during volume discovery
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeCandidate {
    pub volume_id: String,
    pub mount_path: String,
    pub current_state: VolumeState,
}

impl VolumeCandidate {
    /// Create a new volume candidate
    pub fn new(volume_id: String, mount_path: String, current_state: VolumeState) -> Self {
        Self {
            volume_id,
            mount_path,
            current_state,
        }
    }
    
    /// Convert to EbsVolume for processing
    pub fn to_ebs_volume(self) -> EbsVolume {
        EbsVolume::new(self.volume_id, self.mount_path, self.current_state)
    }
}

/// Result of processing a volume through the complete pipeline
#[derive(Debug, Serialize, Deserialize)]
pub struct ProcessingResult {
    pub volume_id: String,
    pub success: bool,
    pub error: Option<String>,
    pub mount_path: Option<String>,
    pub operation_completed: Vec<String>,
}

impl ProcessingResult {
    /// Create a successful processing result
    pub fn success(volume_id: String, mount_path: String, operations: Vec<String>) -> Self {
        Self {
            volume_id,
            success: true,
            error: None,
            mount_path: Some(mount_path),
            operation_completed: operations,
        }
    }
    
    /// Create a failed processing result
    pub fn failure(volume_id: String, error: String) -> Self {
        Self {
            volume_id,
            success: false,
            error: Some(error),
            mount_path: None,
            operation_completed: Vec::new(),
        }
    }
    
    /// Add a completed operation to the result
    pub fn add_operation(&mut self, operation: String) {
        self.operation_completed.push(operation);
    }
}

/// Custom serialization module for Duration
mod duration_serde {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::time::Duration;

    pub fn serialize<S>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        duration.as_secs().serialize(serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Duration, D::Error>
    where
        D: Deserializer<'de>,
    {
        let secs = u64::deserialize(deserializer)?;
        Ok(Duration::from_secs(secs))
    }
}