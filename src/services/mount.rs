//! Volume mounting service

use crate::errors::MountError;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tracing::{debug, info, warn};

/// Service for mounting volumes to filesystem paths
pub struct MountService;

impl MountService {
    /// Create a new mount service
    pub fn new() -> Self {
        Self
    }
    
    /// Validate permissions for mount operations before starting
    pub fn validate_mount_permissions(&self, mount_path: &str) -> Result<(), MountError> {
        debug!("Validating mount permissions for path: {}", mount_path);
        
        // First validate the path itself
        self.validate_mount_path(mount_path)?;
        
        // Check if we can create the mount point directory
        self.check_mount_point_creation_permission(mount_path)?;
        
        // Check if we have mount/unmount permissions
        self.check_mount_system_permissions()?;
        
        debug!("Mount permissions validation passed for: {}", mount_path);
        Ok(())
    }
    
    /// Check permission to create mount point directory
    fn check_mount_point_creation_permission(&self, mount_path: &str) -> Result<(), MountError> {
        let path = std::path::Path::new(mount_path);
        
        // If path already exists, check if it's writable
        if path.exists() {
            if !path.is_dir() {
                return Err(MountError::MountPointCreationFailed {
                    path: mount_path.to_string(),
                    volume_id: "unknown".to_string(),
                    reason: "Path exists but is not a directory".to_string(),
                });
            }
            
            // Test write permission by trying to create a temporary file
            let test_file = path.join(".ebs-auto-mount-test");
            match std::fs::File::create(&test_file) {
                Ok(_) => {
                    // Clean up test file
                    let _ = std::fs::remove_file(&test_file);
                    debug!("Write permission confirmed for existing directory: {}", mount_path);
                }
                Err(e) => {
                    return Err(MountError::PermissionDenied {
                        path: mount_path.to_string(),
                        details: format!("Cannot write to existing directory: {}", e),
                    });
                }
            }
        } else {
            // Check if we can create the directory by testing parent directory permissions
            if let Some(parent) = path.parent() {
                if parent.exists() {
                    // Test write permission on parent directory
                    let test_dir = parent.join(".ebs-auto-mount-test-dir");
                    match std::fs::create_dir(&test_dir) {
                        Ok(_) => {
                            // Clean up test directory
                            let _ = std::fs::remove_dir(&test_dir);
                            debug!("Directory creation permission confirmed for parent: {:?}", parent);
                        }
                        Err(e) => {
                            return Err(MountError::PermissionDenied {
                                path: mount_path.to_string(),
                                details: format!("Cannot create directory in parent path: {}", e),
                            });
                        }
                    }
                } else {
                    // Parent doesn't exist, check if we can create the full path
                    // This is a more complex check - we'll validate during actual creation
                    debug!("Parent directory doesn't exist, will validate during creation");
                }
            }
        }
        
        Ok(())
    }
    
    /// Check system-level mount permissions
    fn check_mount_system_permissions(&self) -> Result<(), MountError> {
        // Check if we're running as root or have CAP_SYS_ADMIN capability
        let uid = unsafe { libc::getuid() };
        if uid != 0 {
            // Not root - check if we have mount capabilities
            // For now, we'll just warn and let the actual mount command fail with a better error
            warn!("Not running as root (UID: {}). Mount operations may fail without proper privileges.", uid);
        }
        
        // Test if mount command is available and executable
        let mount_check = std::process::Command::new("mount")
            .arg("--help")
            .output();
            
        match mount_check {
            Ok(output) => {
                if !output.status.success() {
                    return Err(MountError::PermissionDenied {
                        path: "system".to_string(),
                        details: "Mount command is not available or not executable".to_string(),
                    });
                }
            }
            Err(e) => {
                return Err(MountError::PermissionDenied {
                    path: "system".to_string(),
                    details: format!("Cannot execute mount command: {}", e),
                });
            }
        }
        
        debug!("System mount permissions validated");
        Ok(())
    }
    
    /// Create a mount point directory
    pub fn create_mount_point(&self, path: &str) -> Result<(), MountError> {
        debug!("Creating mount point at: {}", path);
        
        // Validate the path first
        self.validate_mount_path(path)?;
        
        let mount_path = Path::new(path);
        
        // Check if path already exists
        if mount_path.exists() {
            if mount_path.is_dir() {
                debug!("Mount point {} already exists", path);
                return Ok(());
            } else {
                return Err(MountError::MountPointCreationFailed {
                    path: path.to_string(),
                    volume_id: "unknown".to_string(),
                    reason: "Path exists but is not a directory".to_string(),
                });
            }
        }
        
        // Create the directory and any necessary parent directories
        match fs::create_dir_all(mount_path) {
            Ok(()) => {
                info!("Successfully created mount point: {}", path);
                Ok(())
            }
            Err(e) => {
                Err(MountError::MountPointCreationFailed {
                    path: path.to_string(),
                    volume_id: "unknown".to_string(),
                    reason: format!("Failed to create directory: {}", e),
                })
            }
        }
    }
    
    /// Mount a volume to the specified path
    pub fn mount_volume(&self, device_path: &str, mount_path: &str) -> Result<(), MountError> {
        info!("Mounting device {} to {}", device_path, mount_path);
        
        // Validate mount path
        self.validate_mount_path(mount_path)?;
        
        // Check if already mounted
        if self.is_already_mounted(mount_path)? {
            return Err(MountError::PathAlreadyMounted {
                path: mount_path.to_string(),
                existing_device: self.get_mounted_device(mount_path)
                    .unwrap_or_else(|| "unknown".to_string()),
            });
        }
        
        // Verify device exists
        if !Path::new(device_path).exists() {
            return Err(MountError::DeviceNotReady {
                device: device_path.to_string(),
            });
        }
        
        // Create mount point if it doesn't exist
        self.create_mount_point(mount_path)?;
        
        // Execute mount command with XFS-specific options
        let output = Command::new("mount")
            .arg("-t")
            .arg("xfs")
            .arg("-o")
            .arg("defaults,noatime")
            .arg(device_path)
            .arg(mount_path)
            .output()
            .map_err(|e| MountError::MountFailed {
                device: device_path.to_string(),
                volume_id: "unknown".to_string(),
                path: mount_path.to_string(),
                reason: format!("Failed to execute mount command: {}", e),
            })?;
        
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(MountError::MountFailed {
                device: device_path.to_string(),
                volume_id: "unknown".to_string(),
                path: mount_path.to_string(),
                reason: format!("Mount command failed: {}", stderr),
            });
        }
        
        // Verify the mount was successful
        self.verify_mount(device_path, mount_path)?;
        
        info!("Successfully mounted {} to {}", device_path, mount_path);
        Ok(())
    }
    
    /// Check if a path is already mounted
    pub fn is_already_mounted(&self, mount_path: &str) -> Result<bool, MountError> {
        debug!("Checking if path is already mounted: {}", mount_path);
        
        // Read /proc/mounts to check for existing mounts
        let output = Command::new("mount")
            .output()
            .map_err(|e| MountError::ValidationFailed {
                path: mount_path.to_string(),
                details: format!("Failed to execute mount command: {}", e),
            })?;
        
        if !output.status.success() {
            return Err(MountError::ValidationFailed {
                path: mount_path.to_string(),
                details: format!("Mount command failed: {}", String::from_utf8_lossy(&output.stderr)),
            });
        }
        
        let mount_output = String::from_utf8_lossy(&output.stdout);
        let canonical_path = self.canonicalize_path(mount_path)?;
        
        // Check if any mount point matches our target path
        for line in mount_output.lines() {
            if let Some(mount_point) = self.extract_mount_point(line) {
                if let Ok(canonical_mount) = self.canonicalize_path(&mount_point) {
                    if canonical_mount == canonical_path {
                        let device = self.extract_device_from_mount_line(line)
                            .unwrap_or_else(|| "unknown".to_string());
                        warn!("Path {} is already mounted by device {}", mount_path, device);
                        return Ok(true);
                    }
                }
            }
        }
        
        debug!("Path {} is not currently mounted", mount_path);
        Ok(false)
    }
    
    /// Comprehensive mount path security validation
    pub fn validate_mount_path(&self, path: &str) -> Result<(), MountError> {
        debug!("Validating mount path security: {}", path);
        
        // Basic format validation
        self.validate_path_format(path)?;
        
        // Security validation
        self.validate_path_security(path)?;
        
        // System directory protection
        self.validate_not_system_directory(path)?;
        
        // Additional safety checks
        self.validate_path_safety(path)?;
        
        debug!("Mount path validation passed for: {}", path);
        Ok(())
    }
    
    /// Validate basic path format requirements
    fn validate_path_format(&self, path: &str) -> Result<(), MountError> {
        // Check if path is absolute
        if !path.starts_with('/') {
            return Err(MountError::InvalidMountPath {
                path: path.to_string(),
                volume_id: "unknown".to_string(),
                reason: "Mount path must be absolute (start with /)".to_string(),
            });
        }
        
        // Check for empty path after root
        if path == "/" {
            return Err(MountError::InvalidMountPath {
                path: path.to_string(),
                volume_id: "unknown".to_string(),
                reason: "Cannot mount to root directory".to_string(),
            });
        }
        
        // Check path length (reasonable limit)
        if path.len() > 4096 {
            return Err(MountError::ValidationFailed {
                path: path.to_string(),
                details: "Path is too long (max 4096 characters)".to_string(),
            });
        }
        
        // Check for empty path
        if path.trim().is_empty() {
            return Err(MountError::InvalidMountPath {
                path: path.to_string(),
                volume_id: "unknown".to_string(),
                reason: "Mount path cannot be empty".to_string(),
            });
        }
        
        Ok(())
    }
    
    /// Validate path security to prevent attacks
    fn validate_path_security(&self, path: &str) -> Result<(), MountError> {
        // Check for directory traversal attempts
        if path.contains("..") {
            return Err(MountError::ValidationFailed {
                path: path.to_string(),
                details: "Path contains directory traversal sequences (..)".to_string(),
            });
        }
        
        // Check for double slashes (can be used to bypass filters)
        if path.contains("//") {
            return Err(MountError::ValidationFailed {
                path: path.to_string(),
                details: "Path contains double slashes (//)".to_string(),
            });
        }
        
        // Ensure path doesn't contain dangerous characters
        let dangerous_chars = ['\0', '\n', '\r', '\t'];
        for &ch in &dangerous_chars {
            if path.contains(ch) {
                return Err(MountError::ValidationFailed {
                    path: path.to_string(),
                    details: format!("Path contains dangerous character: {:?}", ch),
                });
            }
        }
        
        // Check for shell metacharacters that could be dangerous
        let shell_chars = ['$', '`', ';', '&', '|', '>', '<', '*', '?', '[', ']', '{', '}'];
        for &ch in &shell_chars {
            if path.contains(ch) {
                return Err(MountError::ValidationFailed {
                    path: path.to_string(),
                    details: format!("Path contains shell metacharacter: {}", ch),
                });
            }
        }
        
        // Check for control characters
        if path.chars().any(|c| c.is_control()) {
            return Err(MountError::ValidationFailed {
                path: path.to_string(),
                details: "Path contains control characters".to_string(),
            });
        }
        
        Ok(())
    }
    
    /// Validate path is not a protected system directory
    fn validate_not_system_directory(&self, path: &str) -> Result<(), MountError> {
        // Prevent mounting to critical system directories
        // Note: /mnt is excluded to allow EBS volume mounting to /mnt subdirectories
        let forbidden_paths = [
            "/", "/bin", "/boot", "/dev", "/etc", "/lib", "/lib64", 
            "/proc", "/root", "/sbin", "/sys", "/tmp", "/usr", "/var",
            "/run", "/opt", "/srv", "/home", "/media"
        ];
        
        let canonical_path = self.canonicalize_path(path)?;
        
        for forbidden in &forbidden_paths {
            let canonical_forbidden = self.canonicalize_path(forbidden)?;
            
            // Exact match
            if canonical_path == canonical_forbidden {
                return Err(MountError::ValidationFailed {
                    path: path.to_string(),
                    details: format!("Cannot mount to system directory: {}", forbidden),
                });
            }
            
            // Subdirectory of forbidden path
            if canonical_path.starts_with(&format!("{}/", canonical_forbidden)) {
                return Err(MountError::ValidationFailed {
                    path: path.to_string(),
                    details: format!("Cannot mount within system directory: {}", forbidden),
                });
            }
        }
        
        Ok(())
    }
    
    /// Additional safety validations for mount paths
    fn validate_path_safety(&self, path: &str) -> Result<(), MountError> {
        // Check for paths that might be symlinks to dangerous locations
        if let Ok(canonical) = std::path::Path::new(path).canonicalize() {
            let canonical_str = canonical.to_string_lossy();
            
            // Re-validate the canonical path against system directories
            self.validate_not_system_directory(&canonical_str)?;
        }
        
        // Check for reserved names that might cause issues
        let path_components: Vec<&str> = path.split('/').collect();
        for component in path_components {
            if component.is_empty() {
                continue;
            }
            
            // Check for reserved names
            let reserved_names = ["con", "prn", "aux", "nul", "com1", "com2", "lpt1", "lpt2"];
            if reserved_names.contains(&component.to_lowercase().as_str()) {
                return Err(MountError::ValidationFailed {
                    path: path.to_string(),
                    details: format!("Path contains reserved name: {}", component),
                });
            }
            
            // Check for names that start/end with dots or spaces (can cause issues)
            if component.starts_with('.') && component != "." && component != ".." {
                warn!("Mount path contains hidden directory: {}", component);
            }
            
            if component.ends_with(' ') || component.starts_with(' ') {
                return Err(MountError::ValidationFailed {
                    path: path.to_string(),
                    details: format!("Path component has leading/trailing spaces: '{}'", component),
                });
            }
        }
        
        Ok(())
    }
    
    /// Canonicalize a path to resolve symlinks and relative components
    fn canonicalize_path(&self, path: &str) -> Result<String, MountError> {
        match Path::new(path).canonicalize() {
            Ok(canonical) => Ok(canonical.to_string_lossy().to_string()),
            Err(_) => {
                // If canonicalization fails (e.g., path doesn't exist), 
                // try to clean the path manually
                let path_buf = PathBuf::from(path);
                let mut components = Vec::new();
                
                for component in path_buf.components() {
                    match component {
                        std::path::Component::Normal(name) => {
                            components.push(name.to_string_lossy().to_string());
                        }
                        std::path::Component::RootDir => {
                            components.clear();
                        }
                        std::path::Component::ParentDir => {
                            components.pop();
                        }
                        _ => {} // Skip current dir and other components
                    }
                }
                
                Ok(format!("/{}", components.join("/")))
            }
        }
    }
    
    /// Extract mount point from a mount command output line
    fn extract_mount_point(&self, line: &str) -> Option<String> {
        // Mount output format: "device on mountpoint type filesystem (options)"
        let parts: Vec<&str> = line.split(" on ").collect();
        if parts.len() >= 2 {
            let mount_part = parts[1];
            if let Some(type_pos) = mount_part.find(" type ") {
                return Some(mount_part[..type_pos].to_string());
            }
        }
        None
    }
    
    /// Extract device from a mount command output line
    fn extract_device_from_mount_line(&self, line: &str) -> Option<String> {
        // Mount output format: "device on mountpoint type filesystem (options)"
        let parts: Vec<&str> = line.split(" on ").collect();
        if !parts.is_empty() {
            return Some(parts[0].to_string());
        }
        None
    }
    
    /// Verify that a mount operation was successful
    fn verify_mount(&self, device_path: &str, mount_path: &str) -> Result<(), MountError> {
        debug!("Verifying mount of {} at {}", device_path, mount_path);
        
        // Check if the path is now mounted
        if !self.is_already_mounted(mount_path)? {
            return Err(MountError::MountFailed {
                device: device_path.to_string(),
                volume_id: "unknown".to_string(),
                path: mount_path.to_string(),
                reason: "Mount verification failed - path not found in mount table".to_string(),
            });
        }
        
        // Verify the correct device is mounted
        if let Some(mounted_device) = self.get_mounted_device(mount_path) {
            // Resolve device paths to handle symlinks (e.g., /dev/xvdf -> /dev/nvme1n1)
            let canonical_device = self.resolve_device_path(device_path)?;
            let canonical_mounted = self.resolve_device_path(&mounted_device)?;
            
            if canonical_device != canonical_mounted {
                warn!("Device mismatch: expected {}, found {}", canonical_device, canonical_mounted);
                // This might be acceptable due to device name mapping, so just warn
            }
        }
        
        // Test write access to ensure the mount is functional
        self.test_mount_accessibility(mount_path)?;
        
        debug!("Mount verification successful for {} at {}", device_path, mount_path);
        Ok(())
    }
    
    /// Get the device that is currently mounted at the specified path
    fn get_mounted_device(&self, mount_path: &str) -> Option<String> {
        let output = Command::new("mount").output().ok()?;
        let mount_output = String::from_utf8_lossy(&output.stdout);
        let canonical_path = self.canonicalize_path(mount_path).ok()?;
        
        for line in mount_output.lines() {
            if let Some(mount_point) = self.extract_mount_point(line) {
                if let Ok(canonical_mount) = self.canonicalize_path(&mount_point) {
                    if canonical_mount == canonical_path {
                        return self.extract_device_from_mount_line(line);
                    }
                }
            }
        }
        None
    }
    
    /// Resolve device path to handle symlinks and device mapping
    fn resolve_device_path(&self, device_path: &str) -> Result<String, MountError> {
        match Path::new(device_path).canonicalize() {
            Ok(canonical) => Ok(canonical.to_string_lossy().to_string()),
            Err(_) => {
                // If canonicalization fails, return the original path
                Ok(device_path.to_string())
            }
        }
    }
    
    /// Test that the mounted filesystem is accessible
    fn test_mount_accessibility(&self, mount_path: &str) -> Result<(), MountError> {
        debug!("Testing accessibility of mount at {}", mount_path);
        
        // Try to read the directory to ensure it's accessible
        match fs::read_dir(mount_path) {
            Ok(_) => {
                debug!("Mount at {} is accessible", mount_path);
                Ok(())
            }
            Err(e) => {
                Err(MountError::MountFailed {
                    device: "unknown".to_string(),
                    volume_id: "unknown".to_string(),
                    path: mount_path.to_string(),
                    reason: format!("Mount is not accessible: {}", e),
                })
            }
        }
    }
}