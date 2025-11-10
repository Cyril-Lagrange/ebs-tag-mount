//! Filesystem detection and formatting service

use crate::errors::FilesystemError;
use std::process::Command;
use std::path::Path;
use tracing::{debug, info, warn};

/// Service for filesystem operations
pub struct FilesystemService;

impl FilesystemService {
    /// Create a new filesystem service
    pub fn new() -> Self {
        Self
    }
    
    /// Check if a device has an existing filesystem
    pub fn has_filesystem(&self, device_path: &str) -> Result<bool, FilesystemError> {
        debug!("Checking for existing filesystem on device: {}", device_path);
        
        // Validate device path exists
        if !Path::new(device_path).exists() {
            return Err(FilesystemError::DeviceNotFound {
                device: device_path.to_string(),
                volume_id: "unknown".to_string(),
            });
        }
        
        // Use blkid to detect filesystem
        let output = Command::new("blkid")
            .arg(device_path)
            .output()
            .map_err(|e| FilesystemError::DetectionFailed {
                device: device_path.to_string(),
                volume_id: "unknown".to_string(),
                reason: format!("Failed to execute blkid: {}", e),
            })?;
        
        // blkid returns exit code 0 if filesystem is found, 2 if no filesystem
        match output.status.code() {
            Some(0) => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                debug!("Filesystem detected on {}: {}", device_path, stdout.trim());
                Ok(true)
            }
            Some(2) => {
                debug!("No filesystem detected on {}", device_path);
                Ok(false)
            }
            Some(code) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                Err(FilesystemError::DetectionFailed {
                    device: device_path.to_string(),
                    volume_id: "unknown".to_string(),
                    reason: format!("blkid failed with exit code {}: {}", code, stderr),
                })
            }
            None => {
                Err(FilesystemError::DetectionFailed {
                    device: device_path.to_string(),
                    volume_id: "unknown".to_string(),
                    reason: "blkid process was terminated by signal".to_string(),
                })
            }
        }
    }
    
    /// Get filesystem type from device
    pub fn get_filesystem_type(&self, device_path: &str) -> Result<Option<String>, FilesystemError> {
        debug!("Getting filesystem type for device: {}", device_path);
        
        let output = Command::new("blkid")
            .arg("-o")
            .arg("value")
            .arg("-s")
            .arg("TYPE")
            .arg(device_path)
            .output()
            .map_err(|e| FilesystemError::DetectionFailed {
                device: device_path.to_string(),
                volume_id: "unknown".to_string(),
                reason: format!("Failed to execute blkid: {}", e),
            })?;
        
        if output.status.success() {
            let fs_type = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if fs_type.is_empty() {
                Ok(None)
            } else {
                debug!("Filesystem type detected: {}", fs_type);
                Ok(Some(fs_type))
            }
        } else {
            Ok(None)
        }
    }
    
    /// Comprehensive safety validation before any filesystem operations
    pub fn validate_filesystem_safety(&self, device_path: &str, volume_id: &str) -> Result<(), FilesystemError> {
        debug!("Performing comprehensive filesystem safety validation for device: {}", device_path);
        
        // Check device exists and is accessible
        self.validate_device_access(device_path, volume_id)?;
        
        // Check for existing filesystem and data
        self.validate_no_existing_data(device_path, volume_id)?;
        
        // Check device is not in use
        self.validate_device_not_in_use(device_path)?;
        
        // Check formatting permissions
        self.validate_formatting_permissions(device_path)?;
        
        debug!("Filesystem safety validation passed for device: {}", device_path);
        Ok(())
    }
    
    /// Validate device access and properties
    fn validate_device_access(&self, device_path: &str, volume_id: &str) -> Result<(), FilesystemError> {
        let path = Path::new(device_path);
        
        // Check device exists
        if !path.exists() {
            return Err(FilesystemError::DeviceNotFound {
                device: device_path.to_string(),
                volume_id: volume_id.to_string(),
            });
        }
        
        // Check it's a block device
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileTypeExt;
            let metadata = std::fs::metadata(device_path)
                .map_err(|e| FilesystemError::InvalidDevicePath {
                    device: device_path.to_string(),
                    volume_id: volume_id.to_string(),
                    reason: format!("Cannot read device metadata: {}", e),
                })?;
            
            if !metadata.file_type().is_block_device() {
                return Err(FilesystemError::InvalidDevicePath {
                    device: device_path.to_string(),
                    volume_id: volume_id.to_string(),
                    reason: "Path is not a block device".to_string(),
                });
            }
        }
        
        // Check device is readable
        match std::fs::File::open(device_path) {
            Ok(_) => debug!("Device {} is accessible", device_path),
            Err(e) => {
                return Err(FilesystemError::PermissionDenied {
                    device: device_path.to_string(),
                    details: format!("Cannot read device: {}", e),
                });
            }
        }
        
        Ok(())
    }
    
    /// Validate no existing filesystem or data that could be destroyed
    fn validate_no_existing_data(&self, device_path: &str, volume_id: &str) -> Result<(), FilesystemError> {
        // Check for existing filesystem
        match self.has_filesystem(device_path) {
            Ok(true) => {
                let fs_type = self.get_filesystem_type(device_path)
                    .unwrap_or_else(|_| Some("unknown".to_string()))
                    .unwrap_or_else(|| "unknown".to_string());
                
                return Err(FilesystemError::FilesystemExists {
                    device: device_path.to_string(),
                    volume_id: volume_id.to_string(),
                    fs_type,
                });
            }
            Ok(false) => {
                debug!("No existing filesystem detected on {}", device_path);
            }
            Err(e) => {
                // If we can't detect filesystem reliably, be conservative
                warn!("Could not reliably detect filesystem on {}: {}. Being conservative and refusing to format.", device_path, e);
                return Err(FilesystemError::DetectionFailed {
                    device: device_path.to_string(),
                    volume_id: volume_id.to_string(),
                    reason: format!("Filesystem detection failed, refusing to format for safety: {}", e),
                });
            }
        }
        
        // Additional check: look for partition table or other data signatures
        if let Err(e) = self.check_for_data_signatures(device_path) {
            return Err(FilesystemError::FilesystemExists {
                device: device_path.to_string(),
                volume_id: volume_id.to_string(),
                fs_type: format!("potential data detected: {}", e),
            });
        }
        
        Ok(())
    }
    
    /// Check for data signatures that might indicate existing data
    fn check_for_data_signatures(&self, device_path: &str) -> Result<(), String> {
        // Use file command to check for known signatures
        let output = std::process::Command::new("file")
            .arg("-s")  // Special files (like block devices)
            .arg(device_path)
            .output()
            .map_err(|e| format!("Failed to run file command: {}", e))?;
        
        if output.status.success() {
            let file_output = String::from_utf8_lossy(&output.stdout).to_lowercase();
            
            // Check for various data signatures
            let data_indicators = [
                "filesystem", "partition", "boot sector", "mbr", "gpt",
                "ext2", "ext3", "ext4", "xfs", "ntfs", "fat", "swap",
                "luks", "encrypted", "lvm", "raid"
            ];
            
            for indicator in &data_indicators {
                if file_output.contains(indicator) && !file_output.contains("data") {
                    return Err(format!("Detected {}", indicator));
                }
            }
        }
        
        Ok(())
    }
    
    /// Validate device is not currently in use
    fn validate_device_not_in_use(&self, device_path: &str) -> Result<(), FilesystemError> {
        if self.is_device_busy(device_path)? {
            return Err(FilesystemError::DeviceBusy {
                device: device_path.to_string(),
            });
        }
        Ok(())
    }
    
    /// Validate permissions for formatting operations
    fn validate_formatting_permissions(&self, device_path: &str) -> Result<(), FilesystemError> {
        // Check if we can write to the device
        match std::fs::OpenOptions::new()
            .write(true)
            .open(device_path) {
            Ok(_) => debug!("Write permission confirmed for device: {}", device_path),
            Err(e) => {
                return Err(FilesystemError::PermissionDenied {
                    device: device_path.to_string(),
                    details: format!("Cannot write to device: {}", e),
                });
            }
        }
        
        // Check if formatting tools are available
        self.validate_xfs_tools()?;
        
        Ok(())
    }
    
    /// Format a device with XFS filesystem
    pub fn format_xfs(&self, device_path: &str, volume_id: &str) -> Result<(), FilesystemError> {
        info!("Formatting device {} (volume {}) with XFS filesystem", device_path, volume_id);
        
        // Comprehensive safety validation
        self.validate_filesystem_safety(device_path, volume_id)?;
        
        // Check if mkfs.xfs is available
        let mkfs_check = Command::new("which")
            .arg("mkfs.xfs")
            .output()
            .map_err(|e| FilesystemError::ToolsNotAvailable(
                format!("Failed to check for mkfs.xfs: {}", e)
            ))?;
        
        if !mkfs_check.status.success() {
            return Err(FilesystemError::ToolsNotAvailable(
                "mkfs.xfs command not found - please install xfsprogs package".to_string()
            ));
        }
        
        // Check if device is busy
        if self.is_device_busy(device_path)? {
            return Err(FilesystemError::DeviceBusy {
                device: device_path.to_string(),
            });
        }
        
        debug!("Running mkfs.xfs on device {}", device_path);
        
        // Format the device with XFS
        // -f flag forces formatting even if device appears to have content
        // -q flag for quiet operation
        let output = Command::new("mkfs.xfs")
            .arg("-f")  // Force formatting
            .arg("-q")  // Quiet mode
            .arg(device_path)
            .output()
            .map_err(|e| FilesystemError::FormatFailed {
                device: device_path.to_string(),
                volume_id: volume_id.to_string(),
                reason: format!("Failed to execute mkfs.xfs: {}", e),
            })?;
        
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            
            // Check for specific error conditions
            if stderr.contains("Permission denied") || stderr.contains("Operation not permitted") {
                return Err(FilesystemError::PermissionDenied {
                    device: device_path.to_string(),
                    details: stderr.to_string(),
                });
            }
            
            if stderr.contains("Device or resource busy") {
                return Err(FilesystemError::DeviceBusy {
                    device: device_path.to_string(),
                });
            }
            
            return Err(FilesystemError::FormatFailed {
                device: device_path.to_string(),
                volume_id: volume_id.to_string(),
                reason: format!("mkfs.xfs failed: stdout: {}, stderr: {}", stdout, stderr),
            });
        }
        
        // Verify the formatting was successful
        std::thread::sleep(std::time::Duration::from_secs(1)); // Brief pause for filesystem to settle
        
        if !self.has_filesystem(device_path)? {
            return Err(FilesystemError::FormatFailed {
                device: device_path.to_string(),
                volume_id: volume_id.to_string(),
                reason: "Formatting appeared successful but no filesystem detected afterward".to_string(),
            });
        }
        
        // Verify it's actually XFS
        if let Ok(Some(fs_type)) = self.get_filesystem_type(device_path) {
            if fs_type != "xfs" {
                warn!("Expected XFS filesystem but found {} on device {}", fs_type, device_path);
            }
        }
        
        info!("Successfully formatted device {} (volume {}) with XFS", device_path, volume_id);
        Ok(())
    }
    
    /// Check if a device is currently busy (mounted or in use)
    fn is_device_busy(&self, device_path: &str) -> Result<bool, FilesystemError> {
        debug!("Checking if device {} is busy", device_path);
        
        // Check if device is mounted by reading /proc/mounts
        let mounts = std::fs::read_to_string("/proc/mounts")
            .map_err(|e| FilesystemError::DetectionFailed {
                device: device_path.to_string(),
                volume_id: "unknown".to_string(),
                reason: format!("Failed to read /proc/mounts: {}", e),
            })?;
        
        for line in mounts.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 && parts[0] == device_path {
                debug!("Device {} is currently mounted at {}", device_path, parts[1]);
                return Ok(true);
            }
        }
        
        // Additional check using lsof if available
        if let Ok(output) = Command::new("lsof").arg(device_path).output() {
            if output.status.success() && !output.stdout.is_empty() {
                debug!("Device {} is in use according to lsof", device_path);
                return Ok(true);
            }
        }
        
        Ok(false)
    }
    
    /// Validate XFS formatting tools are available
    pub fn validate_xfs_tools(&self) -> Result<(), FilesystemError> {
        let tools = ["mkfs.xfs", "xfs_info", "blkid"];
        
        for tool in &tools {
            let output = Command::new("which")
                .arg(tool)
                .output()
                .map_err(|e| FilesystemError::ToolsNotAvailable(
                    format!("Failed to check for {}: {}", tool, e)
                ))?;
            
            if !output.status.success() {
                return Err(FilesystemError::ToolsNotAvailable(
                    format!("{} command not found - please install xfsprogs package", tool)
                ));
            }
        }
        
        info!("All required XFS tools are available");
        Ok(())
    }
    
    /// Get device path from volume ID
    pub fn get_device_path(&self, volume_id: &str) -> Result<String, FilesystemError> {
        debug!("Resolving device path for volume: {}", volume_id);
        
        // Validate volume ID format (AWS volume IDs start with "vol-")
        if !volume_id.starts_with("vol-") {
            return Err(FilesystemError::InvalidDevicePath {
                device: volume_id.to_string(),
                volume_id: volume_id.to_string(),
                reason: "Invalid volume ID format - must start with 'vol-'".to_string(),
            });
        }
        
        // Method 1: Check for Nitro instance NVMe symlinks (most reliable for modern instances)
        // On Nitro instances, EBS volumes appear as /dev/disk/by-id/nvme-Amazon_Elastic_Block_Store_{volume_id_without_dashes}
        let volume_id_no_dashes = volume_id.replace("-", "");
        let nvme_symlink = format!("/dev/disk/by-id/nvme-Amazon_Elastic_Block_Store_{}", volume_id_no_dashes);
        
        if Path::new(&nvme_symlink).exists() {
            // Resolve the symlink to get the actual device path
            match std::fs::read_link(&nvme_symlink) {
                Ok(target) => {
                    // The symlink target is relative, so we need to resolve it properly
                    let device_path = if target.is_absolute() {
                        target.to_string_lossy().to_string()
                    } else {
                        // Resolve relative path from /dev/disk/by-id/
                        let base_path = Path::new("/dev/disk/by-id");
                        match base_path.join(&target).canonicalize() {
                            Ok(canonical_path) => canonical_path.to_string_lossy().to_string(),
                            Err(_) => {
                                // If canonicalization fails, construct the path manually
                                format!("/dev/{}", target.file_name().unwrap_or_default().to_string_lossy())
                            }
                        }
                    };
                    
                    debug!("Found Nitro NVMe device path {} for volume {} via symlink {}", 
                           device_path, volume_id, nvme_symlink);
                    return Ok(device_path);
                }
                Err(e) => {
                    debug!("Failed to resolve NVMe symlink {}: {}", nvme_symlink, e);
                }
            }
        }
        
        // Method 2: Check /sys/block for device mapping (works for both Xen and Nitro)
        // This method reads the serial number from sysfs to match the volume ID
        if let Ok(entries) = std::fs::read_dir("/sys/block") {
            for entry in entries.flatten() {
                if let Some(device_name) = entry.file_name().to_str() {
                    // Skip loop devices, ram devices, etc.
                    if device_name.starts_with("loop") || device_name.starts_with("ram") || 
                       device_name.starts_with("dm-") {
                        continue;
                    }
                    
                    let serial_path = format!("/sys/block/{}/serial", device_name);
                    if let Ok(serial) = std::fs::read_to_string(&serial_path) {
                        let serial = serial.trim();
                        // AWS EBS volumes have serials that contain the volume ID (without "vol-" prefix)
                        if serial.contains(&volume_id[4..]) {
                            let device_path = format!("/dev/{}", device_name);
                            debug!("Found device path {} for volume {} via sysfs serial", 
                                   device_path, volume_id);
                            return Ok(device_path);
                        }
                    }
                }
            }
        }
        
        // Method 3: Check for traditional Xen device names (fallback for older instances)
        let xen_devices = vec![
            "/dev/xvdf", "/dev/xvdg", "/dev/xvdh", "/dev/xvdi", "/dev/xvdj",
            "/dev/xvdk", "/dev/xvdl", "/dev/xvdm", "/dev/xvdn", "/dev/xvdo",
            "/dev/xvdp", "/dev/xvdq", "/dev/xvdr", "/dev/xvds", "/dev/xvdt",
            "/dev/xvdu", "/dev/xvdv", "/dev/xvdw", "/dev/xvdx", "/dev/xvdy", "/dev/xvdz"
        ];
        
        for device_path in &xen_devices {
            if Path::new(device_path).exists() {
                // Check if it's a block device
                if let Ok(metadata) = std::fs::metadata(device_path) {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::FileTypeExt;
                        if metadata.file_type().is_block_device() {
                            // Try to verify this is the right volume by checking if it's not already in use
                            // This is a weak check, but better than nothing for the fallback
                            debug!("Found potential Xen device path {} for volume {}", device_path, volume_id);
                            return Ok(device_path.to_string());
                        }
                    }
                    
                    #[cfg(not(unix))]
                    {
                        debug!("Found potential device path {} for volume {} (no block device verification on this platform)", 
                               device_path, volume_id);
                        return Ok(device_path.to_string());
                    }
                }
            }
        }
        
        // Method 4: Last resort - check for any NVMe devices that might be the volume
        // This is less reliable but might catch edge cases
        for i in 1..=10 {
            let nvme_device = format!("/dev/nvme{}n1", i);
            if Path::new(&nvme_device).exists() {
                // Check if this NVMe device corresponds to our volume
                let nvme_info_path = format!("/sys/block/nvme{}n1/device/serial", i);
                if let Ok(serial) = std::fs::read_to_string(&nvme_info_path) {
                    let serial = serial.trim();
                    if serial.contains(&volume_id[4..]) {
                        debug!("Found NVMe device path {} for volume {} via device serial", 
                               nvme_device, volume_id);
                        return Ok(nvme_device);
                    }
                }
            }
        }
        
        Err(FilesystemError::DeviceNotFound {
            device: format!("No device found for volume {} (checked NVMe symlinks, sysfs, Xen devices, and NVMe devices)", volume_id),
            volume_id: volume_id.to_string(),
        })
    }
    
    /// Wait for device to become available after attachment
    pub fn wait_for_device(&self, device_path: &str, timeout_secs: u64) -> Result<(), FilesystemError> {
        debug!("Waiting for device {} to become available", device_path);
        
        let start_time = std::time::Instant::now();
        let timeout = std::time::Duration::from_secs(timeout_secs);
        
        while start_time.elapsed() < timeout {
            if Path::new(device_path).exists() {
                // Additional check to ensure device is ready
                std::thread::sleep(std::time::Duration::from_secs(1));
                if Path::new(device_path).exists() {
                    debug!("Device {} is now available", device_path);
                    return Ok(());
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        
        Err(FilesystemError::DeviceNotFound {
            device: device_path.to_string(),
            volume_id: "unknown".to_string(),
        })
    }
}