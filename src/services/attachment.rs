//! EBS volume attachment service

use crate::errors::AttachmentError;
use crate::services::AwsClientManager;
use crate::models::Config;
use aws_sdk_ec2::types::{VolumeAttachmentState, InstanceStateName};
use std::time::{Duration, Instant};
use tracing::{info, debug, warn, error};
use tokio::time::sleep;

/// Service for attaching EBS volumes to EC2 instances
pub struct AttachmentService {
    client: AwsClientManager,
    config: Config,
}

impl AttachmentService {
    /// Create a new attachment service
    pub fn new(client: AwsClientManager, config: Config) -> Self {
        Self { client, config }
    }
    
    /// Attach a volume to the specified instance
    pub async fn attach_volume(
        &self,
        volume_id: &str,
        instance_id: &str,
    ) -> Result<String, AttachmentError> {
        info!("Attempting to attach volume {} to instance {}", volume_id, instance_id);
        
        // Perform pre-attachment validation
        self.validate_attachment_preconditions(volume_id, instance_id).await?;
        
        // Generate next available device name
        let device_name = self.get_next_device_name(instance_id).await?;
        debug!("Using device name: {} for volume {}", device_name, volume_id);
        
        // Perform the attachment
        match self.client.ec2_client()
            .attach_volume()
            .volume_id(volume_id)
            .instance_id(instance_id)
            .device(&device_name)
            .send()
            .await
        {
            Ok(response) => {
                info!("Volume {} attachment initiated successfully", volume_id);
                debug!("Attachment response: {:?}", response);
                
                // Wait for attachment to complete
                self.wait_for_attachment(volume_id).await?;
                
                info!("Volume {} successfully attached to instance {} at {}", 
                      volume_id, instance_id, device_name);
                Ok(device_name)
            }
            Err(err) => {
                error!("Failed to attach volume {} to instance {}: {:?}", 
                       volume_id, instance_id, err);
                
                // Convert AWS SDK error to our error type
                let error_msg = err.to_string();
                if error_msg.contains("VolumeInUse") {
                    Err(AttachmentError::AlreadyAttached {
                        volume_id: volume_id.to_string(),
                        instance_id: instance_id.to_string(),
                    })
                } else if error_msg.contains("AttachmentLimitExceeded") {
                    // Extract attachment count information if available
                    Err(AttachmentError::AttachmentLimitExceeded {
                        instance_id: instance_id.to_string(),
                        current_count: 0, // Will be updated in validation
                        max_count: 28,    // Standard limit for most instance types
                    })
                } else if error_msg.contains("InvalidDevice") {
                    Err(AttachmentError::InvalidDeviceName {
                        device_name,
                        volume_id: volume_id.to_string(),
                    })
                } else {
                    Err(AttachmentError::AttachmentFailed {
                        volume_id: volume_id.to_string(),
                        instance_id: instance_id.to_string(),
                        reason: error_msg,
                    })
                }
            }
        }
    }
    
    /// Wait for attachment to complete with timeout
    pub async fn wait_for_attachment(&self, volume_id: &str) -> Result<(), AttachmentError> {
        debug!("Waiting for volume {} attachment to complete", volume_id);
        
        let start_time = Instant::now();
        let timeout = self.config.max_attachment_wait_time;
        let poll_interval = Duration::from_secs(5);
        
        loop {
            // Check if timeout exceeded
            if start_time.elapsed() > timeout {
                error!("Attachment timeout for volume {} after {}s", 
                       volume_id, timeout.as_secs());
                return Err(AttachmentError::AttachmentTimeout {
                    volume_id: volume_id.to_string(),
                    timeout_seconds: timeout.as_secs(),
                });
            }
            
            // Query volume attachment state
            match self.get_volume_attachment_state(volume_id).await {
                Ok(state) => {
                    debug!("Volume {} attachment state: {:?}", volume_id, state);
                    
                    match state {
                        VolumeAttachmentState::Attached => {
                            info!("Volume {} attachment completed successfully", volume_id);
                            return Ok(());
                        }
                        VolumeAttachmentState::Attaching => {
                            debug!("Volume {} still attaching, waiting...", volume_id);
                        }
                        VolumeAttachmentState::Detached | VolumeAttachmentState::Detaching => {
                            error!("Volume {} attachment failed - unexpected state: {:?}", 
                                   volume_id, state);
                            return Err(AttachmentError::AttachmentFailed {
                                volume_id: volume_id.to_string(),
                                instance_id: "unknown".to_string(),
                                reason: format!("Volume entered unexpected state: {:?}", state),
                            });
                        }
                        _ => {
                            warn!("Volume {} in unknown attachment state: {:?}", volume_id, state);
                        }
                    }
                }
                Err(err) => {
                    error!("Failed to query volume {} attachment state: {:?}", volume_id, err);
                    return Err(err);
                }
            }
            
            // Wait before next poll
            sleep(poll_interval).await;
        }
    }
    
    /// Generate the next available device name for Linux instances
    async fn get_next_device_name(&self, instance_id: &str) -> Result<String, AttachmentError> {
        debug!("Finding next available device name for instance {}", instance_id);
        
        // Get currently attached volumes to determine used device names
        let attached_devices = self.get_attached_device_names(instance_id).await?;
        debug!("Currently attached devices: {:?}", attached_devices);
        
        // Generate device names in sequence: /dev/xvdf, /dev/xvdg, etc.
        // Skip /dev/xvda through /dev/xvde as they are typically reserved for root and system volumes
        let device_letters = "fghijklmnopqrstuvwxyz";
        
        for letter in device_letters.chars() {
            let device_name = format!("{}{}", self.config.device_prefix, letter);
            
            if !attached_devices.contains(&device_name) {
                debug!("Selected available device name: {}", device_name);
                return Ok(device_name);
            }
        }
        
        // If we've exhausted single letters, try double letters (xvdaa, xvdab, etc.)
        for first_letter in "fghijklmnopqrstuvwxyz".chars() {
            for second_letter in "abcdefghijklmnopqrstuvwxyz".chars() {
                let device_name = format!("{}{}{}", self.config.device_prefix, first_letter, second_letter);
                
                if !attached_devices.contains(&device_name) {
                    debug!("Selected available device name: {}", device_name);
                    return Ok(device_name);
                }
            }
        }
        
        error!("No available device names for instance {}", instance_id);
        Err(AttachmentError::AttachmentLimitExceeded {
            instance_id: instance_id.to_string(),
            current_count: attached_devices.len() as u32,
            max_count: 28, // Typical limit for most instance types
        })
    }
    
    /// Get list of currently attached device names for an instance
    async fn get_attached_device_names(&self, instance_id: &str) -> Result<Vec<String>, AttachmentError> {
        match self.client.ec2_client()
            .describe_volumes()
            .filters(
                aws_sdk_ec2::types::Filter::builder()
                    .name("attachment.instance-id")
                    .values(instance_id)
                    .build()
            )
            .send()
            .await
        {
            Ok(response) => {
                let mut device_names = Vec::new();
                
                if let Some(volumes) = response.volumes {
                    for volume in volumes {
                        if let Some(attachments) = volume.attachments {
                            for attachment in attachments {
                                if let Some(device) = attachment.device {
                                    device_names.push(device);
                                }
                            }
                        }
                    }
                }
                
                Ok(device_names)
            }
            Err(err) => {
                error!("Failed to query attached volumes for instance {}: {:?}", instance_id, err);
                Err(AttachmentError::AttachmentFailed {
                    volume_id: "unknown".to_string(),
                    instance_id: instance_id.to_string(),
                    reason: format!("Failed to query attached volumes: {}", err),
                })
            }
        }
    }
    
    /// Get the current attachment state of a volume
    async fn get_volume_attachment_state(&self, volume_id: &str) -> Result<VolumeAttachmentState, AttachmentError> {
        match self.client.ec2_client()
            .describe_volumes()
            .volume_ids(volume_id)
            .send()
            .await
        {
            Ok(response) => {
                if let Some(volumes) = response.volumes {
                    if let Some(volume) = volumes.first() {
                        if let Some(attachments) = &volume.attachments {
                            if let Some(attachment) = attachments.first() {
                                if let Some(state) = &attachment.state {
                                    return Ok(state.clone());
                                }
                            }
                        }
                        // If no attachments, volume is detached
                        return Ok(VolumeAttachmentState::Detached);
                    }
                }
                
                Err(AttachmentError::AttachmentFailed {
                    volume_id: volume_id.to_string(),
                    instance_id: "unknown".to_string(),
                    reason: "Volume not found in describe_volumes response".to_string(),
                })
            }
            Err(err) => {
                error!("Failed to describe volume {}: {:?}", volume_id, err);
                Err(AttachmentError::AttachmentFailed {
                    volume_id: volume_id.to_string(),
                    instance_id: "unknown".to_string(),
                    reason: format!("Failed to describe volume: {}", err),
                })
            }
        }
    }
    
    /// Validate preconditions before attempting attachment
    async fn validate_attachment_preconditions(
        &self,
        volume_id: &str,
        instance_id: &str,
    ) -> Result<(), AttachmentError> {
        debug!("Validating attachment preconditions for volume {} and instance {}", 
               volume_id, instance_id);
        
        // Check if volume is already attached to this instance
        if self.is_volume_attached_to_instance(volume_id, instance_id).await? {
            return Err(AttachmentError::AlreadyAttached {
                volume_id: volume_id.to_string(),
                instance_id: instance_id.to_string(),
            });
        }
        
        // Check if volume is in correct state for attachment
        self.validate_volume_state(volume_id).await?;
        
        // Check if instance is in running state
        self.validate_instance_state(instance_id).await?;
        
        // Check attachment limits
        self.validate_attachment_limits(instance_id).await?;
        
        debug!("Attachment preconditions validated successfully");
        Ok(())
    }
    
    /// Check if volume is already attached to the specified instance
    async fn is_volume_attached_to_instance(
        &self,
        volume_id: &str,
        instance_id: &str,
    ) -> Result<bool, AttachmentError> {
        match self.client.ec2_client()
            .describe_volumes()
            .volume_ids(volume_id)
            .send()
            .await
        {
            Ok(response) => {
                if let Some(volumes) = response.volumes {
                    if let Some(volume) = volumes.first() {
                        if let Some(attachments) = &volume.attachments {
                            for attachment in attachments {
                                if let Some(attached_instance_id) = &attachment.instance_id {
                                    if attached_instance_id == instance_id {
                                        return Ok(true);
                                    }
                                }
                            }
                        }
                    }
                }
                Ok(false)
            }
            Err(err) => {
                error!("Failed to check volume attachment status: {:?}", err);
                Err(AttachmentError::AttachmentFailed {
                    volume_id: volume_id.to_string(),
                    instance_id: instance_id.to_string(),
                    reason: format!("Failed to check attachment status: {}", err),
                })
            }
        }
    }
    
    /// Validate that volume is in correct state for attachment
    async fn validate_volume_state(&self, volume_id: &str) -> Result<(), AttachmentError> {
        match self.client.ec2_client()
            .describe_volumes()
            .volume_ids(volume_id)
            .send()
            .await
        {
            Ok(response) => {
                if let Some(volumes) = response.volumes {
                    if let Some(volume) = volumes.first() {
                        if let Some(state) = &volume.state {
                            match state.as_str() {
                                "available" => Ok(()),
                                current_state => Err(AttachmentError::InvalidVolumeState {
                                    volume_id: volume_id.to_string(),
                                    current_state: current_state.to_string(),
                                }),
                            }
                        } else {
                            Err(AttachmentError::InvalidVolumeState {
                                volume_id: volume_id.to_string(),
                                current_state: "unknown".to_string(),
                            })
                        }
                    } else {
                        Err(AttachmentError::AttachmentFailed {
                            volume_id: volume_id.to_string(),
                            instance_id: "unknown".to_string(),
                            reason: "Volume not found".to_string(),
                        })
                    }
                } else {
                    Err(AttachmentError::AttachmentFailed {
                        volume_id: volume_id.to_string(),
                        instance_id: "unknown".to_string(),
                        reason: "No volumes returned from describe_volumes".to_string(),
                    })
                }
            }
            Err(err) => {
                error!("Failed to validate volume state: {:?}", err);
                Err(AttachmentError::AttachmentFailed {
                    volume_id: volume_id.to_string(),
                    instance_id: "unknown".to_string(),
                    reason: format!("Failed to describe volume: {}", err),
                })
            }
        }
    }
    
    /// Validate that instance is in running state
    async fn validate_instance_state(&self, instance_id: &str) -> Result<(), AttachmentError> {
        match self.client.ec2_client()
            .describe_instances()
            .instance_ids(instance_id)
            .send()
            .await
        {
            Ok(response) => {
                if let Some(reservations) = response.reservations {
                    for reservation in reservations {
                        if let Some(instances) = reservation.instances {
                            for instance in instances {
                                if let Some(state) = &instance.state {
                                    if let Some(name) = &state.name {
                                        match name {
                                            InstanceStateName::Running => return Ok(()),
                                            _ => return Err(AttachmentError::InstanceNotRunning {
                                                instance_id: instance_id.to_string(),
                                            }),
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                
                Err(AttachmentError::InstanceNotRunning {
                    instance_id: instance_id.to_string(),
                })
            }
            Err(err) => {
                error!("Failed to validate instance state: {:?}", err);
                Err(AttachmentError::AttachmentFailed {
                    volume_id: "unknown".to_string(),
                    instance_id: instance_id.to_string(),
                    reason: format!("Failed to describe instance: {}", err),
                })
            }
        }
    }
    
    /// Validate attachment limits for the instance
    async fn validate_attachment_limits(&self, instance_id: &str) -> Result<(), AttachmentError> {
        let attached_devices = self.get_attached_device_names(instance_id).await?;
        let current_count = attached_devices.len() as u32;
        
        // Get instance type to determine accurate attachment limits
        let max_count = self.get_instance_attachment_limit(instance_id).await.unwrap_or(28);
        
        if current_count >= max_count {
            error!("Attachment limit exceeded for instance {}: {}/{} volumes", 
                   instance_id, current_count, max_count);
            Err(AttachmentError::AttachmentLimitExceeded {
                instance_id: instance_id.to_string(),
                current_count,
                max_count,
            })
        } else {
            debug!("Attachment limit check passed: {}/{} volumes attached", 
                   current_count, max_count);
            Ok(())
        }
    }
    
    /// Get the attachment limit for a specific instance type
    async fn get_instance_attachment_limit(&self, instance_id: &str) -> Result<u32, AttachmentError> {
        match self.client.ec2_client()
            .describe_instances()
            .instance_ids(instance_id)
            .send()
            .await
        {
            Ok(response) => {
                if let Some(reservations) = response.reservations {
                    for reservation in reservations {
                        if let Some(instances) = reservation.instances {
                            for instance in instances {
                                if let Some(instance_type) = &instance.instance_type {
                                    return Ok(self.get_attachment_limit_for_type(instance_type.as_str()));
                                }
                            }
                        }
                    }
                }
                
                warn!("Could not determine instance type for {}, using default limit", instance_id);
                Ok(28) // Default limit
            }
            Err(err) => {
                warn!("Failed to get instance type for {}: {:?}, using default limit", instance_id, err);
                Ok(28) // Default limit
            }
        }
    }
    
    /// Get attachment limit based on instance type
    fn get_attachment_limit_for_type(&self, instance_type: &str) -> u32 {
        match instance_type {
            // Nitro-based instances have higher limits
            t if t.starts_with("m5") || t.starts_with("m5a") || t.starts_with("m5ad") || 
                 t.starts_with("m5d") || t.starts_with("m5dn") || t.starts_with("m5n") ||
                 t.starts_with("m5zn") || t.starts_with("m6") || t.starts_with("m6a") ||
                 t.starts_with("m6i") || t.starts_with("m6id") || t.starts_with("m6idn") ||
                 t.starts_with("m6in") => 28,
            
            // C5 and newer compute optimized
            t if t.starts_with("c5") || t.starts_with("c5a") || t.starts_with("c5ad") ||
                 t.starts_with("c5d") || t.starts_with("c5n") || t.starts_with("c6") ||
                 t.starts_with("c6a") || t.starts_with("c6i") || t.starts_with("c6id") ||
                 t.starts_with("c6in") => 28,
            
            // R5 and newer memory optimized
            t if t.starts_with("r5") || t.starts_with("r5a") || t.starts_with("r5ad") ||
                 t.starts_with("r5b") || t.starts_with("r5d") || t.starts_with("r5dn") ||
                 t.starts_with("r5n") || t.starts_with("r6") || t.starts_with("r6a") ||
                 t.starts_with("r6i") || t.starts_with("r6id") || t.starts_with("r6idn") ||
                 t.starts_with("r6in") => 28,
            
            // Older generation instances have lower limits
            t if t.starts_with("t2") || t.starts_with("t3") => 12,
            t if t.starts_with("m4") || t.starts_with("c4") || t.starts_with("r4") => 28,
            t if t.starts_with("m3") || t.starts_with("c3") || t.starts_with("r3") => 40,
            
            // High I/O instances
            t if t.starts_with("i3") || t.starts_with("i3en") || t.starts_with("i4i") => 28,
            
            // Storage optimized
            t if t.starts_with("d2") || t.starts_with("d3") || t.starts_with("d3en") => 28,
            
            // GPU instances
            t if t.starts_with("p2") || t.starts_with("p3") || t.starts_with("p4") ||
                 t.starts_with("g3") || t.starts_with("g4") || t.starts_with("g5") => 28,
            
            // Default for unknown types
            _ => {
                debug!("Unknown instance type: {}, using default limit", instance_type);
                28
            }
        }
    }
    
    /// Enhanced validation with additional safety checks
    pub async fn validate_attachment_safety(
        &self,
        volume_id: &str,
        instance_id: &str,
    ) -> Result<(), AttachmentError> {
        info!("Performing comprehensive attachment safety validation for volume {} and instance {}", 
              volume_id, instance_id);
        
        // Basic precondition checks
        self.validate_attachment_preconditions(volume_id, instance_id).await?;
        
        // Additional safety checks
        self.validate_volume_not_in_use_elsewhere(volume_id).await?;
        self.validate_instance_capacity(instance_id).await?;
        
        info!("All attachment safety validations passed");
        Ok(())
    }
    
    /// Validate that volume is not in use by any other instance
    async fn validate_volume_not_in_use_elsewhere(&self, volume_id: &str) -> Result<(), AttachmentError> {
        match self.client.ec2_client()
            .describe_volumes()
            .volume_ids(volume_id)
            .send()
            .await
        {
            Ok(response) => {
                if let Some(volumes) = response.volumes {
                    if let Some(volume) = volumes.first() {
                        if let Some(attachments) = &volume.attachments {
                            if !attachments.is_empty() {
                                // Volume has attachments, check if any are active
                                for attachment in attachments {
                                    if let Some(state) = &attachment.state {
                                        match state {
                                            VolumeAttachmentState::Attached | 
                                            VolumeAttachmentState::Attaching => {
                                                if let Some(attached_instance) = &attachment.instance_id {
                                                    error!("Volume {} is already attached to instance {}", 
                                                           volume_id, attached_instance);
                                                    return Err(AttachmentError::AlreadyAttached {
                                                        volume_id: volume_id.to_string(),
                                                        instance_id: attached_instance.clone(),
                                                    });
                                                }
                                            }
                                            _ => {} // Detached or detaching states are OK
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                Ok(())
            }
            Err(err) => {
                error!("Failed to validate volume usage: {:?}", err);
                Err(AttachmentError::AttachmentFailed {
                    volume_id: volume_id.to_string(),
                    instance_id: "unknown".to_string(),
                    reason: format!("Failed to validate volume usage: {}", err),
                })
            }
        }
    }
    
    /// Validate instance has capacity for additional attachments
    async fn validate_instance_capacity(&self, instance_id: &str) -> Result<(), AttachmentError> {
        // Check current attachment count against limits
        let attached_devices = self.get_attached_device_names(instance_id).await?;
        let current_count = attached_devices.len() as u32;
        let max_count = self.get_instance_attachment_limit(instance_id).await?;
        
        // Leave some buffer for system operations
        let safe_limit = if max_count > 5 { max_count - 1 } else { max_count };
        
        if current_count >= safe_limit {
            warn!("Instance {} is at or near attachment capacity: {}/{}", 
                  instance_id, current_count, max_count);
            Err(AttachmentError::AttachmentLimitExceeded {
                instance_id: instance_id.to_string(),
                current_count,
                max_count,
            })
        } else {
            debug!("Instance {} has sufficient attachment capacity: {}/{}", 
                   instance_id, current_count, max_count);
            Ok(())
        }
    }
    
    /// Enhanced attachment with retry logic for transient failures
    pub async fn attach_volume_with_retry(
        &self,
        volume_id: &str,
        instance_id: &str,
        max_retries: u32,
    ) -> Result<String, AttachmentError> {
        let mut last_error = None;
        
        for attempt in 1..=max_retries {
            info!("Attachment attempt {}/{} for volume {} to instance {}", 
                  attempt, max_retries, volume_id, instance_id);
            
            match self.attach_volume(volume_id, instance_id).await {
                Ok(device_name) => {
                    info!("Volume {} successfully attached on attempt {}", volume_id, attempt);
                    return Ok(device_name);
                }
                Err(err) => {
                    last_error = Some(err.clone());
                    
                    // Check if error is recoverable
                    if !err.is_recoverable() {
                        error!("Non-recoverable error during attachment: {:?}", err);
                        return Err(err);
                    }
                    
                    if attempt < max_retries {
                        let delay = Duration::from_secs(2_u64.pow(attempt - 1)); // Exponential backoff
                        warn!("Attachment attempt {} failed, retrying in {}s: {:?}", 
                              attempt, delay.as_secs(), err);
                        sleep(delay).await;
                    }
                }
            }
        }
        
        error!("All {} attachment attempts failed for volume {}", max_retries, volume_id);
        Err(last_error.unwrap_or_else(|| AttachmentError::AttachmentFailed {
            volume_id: volume_id.to_string(),
            instance_id: instance_id.to_string(),
            reason: "Maximum retry attempts exceeded".to_string(),
        }))
    }
    
    /// Detach volume for cleanup purposes (best effort, doesn't fail on errors)
    pub async fn detach_volume_for_cleanup(
        &self,
        volume_id: &str,
        instance_id: &str,
    ) -> Result<(), AttachmentError> {
        info!("Detaching volume {} from instance {} for cleanup", volume_id, instance_id);
        
        // Check if volume is actually attached to this instance
        match self.is_volume_attached_to_instance(volume_id, instance_id).await {
            Ok(false) => {
                debug!("Volume {} is not attached to instance {}, no cleanup needed", volume_id, instance_id);
                return Ok(());
            }
            Ok(true) => {
                debug!("Volume {} is attached to instance {}, proceeding with detachment", volume_id, instance_id);
            }
            Err(e) => {
                warn!("Could not verify attachment state for volume {} during cleanup: {}", volume_id, e);
                // Continue with detachment attempt anyway
            }
        }
        
        // Attempt detachment
        match self.client.ec2_client()
            .detach_volume()
            .volume_id(volume_id)
            .instance_id(instance_id)
            .send()
            .await
        {
            Ok(_) => {
                info!("Volume {} detachment initiated successfully", volume_id);
                
                // Wait for detachment to complete (with shorter timeout for cleanup)
                match self.wait_for_detachment(volume_id, Duration::from_secs(60)).await {
                    Ok(_) => {
                        info!("Volume {} detached successfully during cleanup", volume_id);
                        Ok(())
                    }
                    Err(e) => {
                        warn!("Detachment wait failed for volume {} during cleanup: {}", volume_id, e);
                        // Don't fail cleanup for timeout - detachment may still be in progress
                        Ok(())
                    }
                }
            }
            Err(err) => {
                let error_msg = err.to_string();
                
                // Don't fail cleanup for certain expected errors
                if error_msg.contains("InvalidVolume.NotFound") || 
                   error_msg.contains("InvalidAttachment.NotFound") {
                    debug!("Volume {} was already detached or not found during cleanup", volume_id);
                    return Ok(());
                }
                
                warn!("Failed to detach volume {} during cleanup: {}", volume_id, error_msg);
                Err(AttachmentError::AttachmentFailed {
                    volume_id: volume_id.to_string(),
                    instance_id: instance_id.to_string(),
                    reason: format!("Cleanup detachment failed: {}", error_msg),
                })
            }
        }
    }
    
    /// Wait for volume detachment to complete
    async fn wait_for_detachment(
        &self,
        volume_id: &str,
        timeout: Duration,
    ) -> Result<(), AttachmentError> {
        let start_time = Instant::now();
        let poll_interval = Duration::from_secs(2);
        
        debug!("Waiting for volume {} detachment to complete (timeout: {:?})", volume_id, timeout);
        
        while start_time.elapsed() < timeout {
            match self.get_volume_attachment_state(volume_id).await {
                Ok(state) => {
                    match state {
                        VolumeAttachmentState::Detached => {
                            info!("Volume {} detachment completed successfully", volume_id);
                            return Ok(());
                        }
                        VolumeAttachmentState::Detaching => {
                            debug!("Volume {} still detaching, waiting...", volume_id);
                        }
                        _ => {
                            debug!("Volume {} in state {:?} during detachment wait", volume_id, state);
                        }
                    }
                }
                Err(err) => {
                    warn!("Failed to query volume {} detachment state: {}", volume_id, err);
                    // Continue waiting - this might be a transient error
                }
            }
            
            sleep(poll_interval).await;
        }
        
        warn!("Detachment wait timeout for volume {} after {:?}", volume_id, timeout);
        Err(AttachmentError::AttachmentTimeout {
            volume_id: volume_id.to_string(),
            timeout_seconds: timeout.as_secs(),
        })
    }
}