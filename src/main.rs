use tracing::{info, warn, error, debug};
use tracing_subscriber;

mod models;
mod services;
mod errors;
mod cli;
pub mod version;

use crate::errors::{EbsAutoMountError, AttachmentError};
use crate::models::{Config, ProcessingResult};
use crate::cli::parse_args;
use crate::services::{
    AwsClientManager, MetadataService, DiscoveryService, 
    AttachmentService, FilesystemService, MountService
};
use crate::services::ownership::{OwnershipParser, OwnershipApplicator};

#[tokio::main]
async fn main() -> Result<(), EbsAutoMountError> {
    // Parse CLI arguments
    let cli_args = parse_args();
    
    // Load configuration from environment and CLI
    let mut config = Config::load()?;
    config.override_with_cli(&cli_args);
    
    // Validate configuration
    config.validate()?;
    
    // Initialize logging
    init_logging(&config.log_level);
    
    info!("Starting EBS Auto-Mount system v{}", env!("CARGO_PKG_VERSION"));
    info!("Configuration loaded:");
    info!("  Server tag key: {}", config.server_tag_key);
    info!("  Mount path tag key: {}", config.mount_path_tag_key);
    info!("  Filesystem type: {}", config.filesystem_type);
    info!("  Auto format: {}", config.auto_format);
    info!("  Create mount dirs: {}", config.create_mount_dirs);
    info!("  Max attachment wait time: {}s", config.max_attachment_wait_time.as_secs());
    
    if config.dry_run {
        warn!("Running in DRY-RUN mode - no changes will be made");
    }
    
    // Execute main processing pipeline
    match run_processing_pipeline(&config).await {
        Ok(results) => {
            log_processing_summary(&results);
            
            // Exit with error code if any volumes failed processing
            let failed_count = results.iter().filter(|r| !r.success).count();
            if failed_count > 0 {
                error!("Processing completed with {} failures out of {} volumes", 
                       failed_count, results.len());
                std::process::exit(1);
            } else {
                info!("All volumes processed successfully");
            }
        }
        Err(e) => {
            error!("Critical error during processing: {}", e);
            return Err(e);
        }
    }
    
    info!("EBS Auto-Mount system completed successfully");
    Ok(())
}

/// Main processing pipeline that orchestrates the complete workflow
async fn run_processing_pipeline(config: &Config) -> Result<Vec<ProcessingResult>, EbsAutoMountError> {
    let pipeline_start = std::time::Instant::now();
    info!("Starting EBS volume processing pipeline");
    
    // Step 1: Initialize AWS client manager
    let step_start = std::time::Instant::now();
    info!("Initializing AWS client manager");
    let aws_client = match AwsClientManager::new().await {
        Ok(client) => {
            let duration = step_start.elapsed();
            info!("AWS client initialized successfully in {:.2}s for region: {}", 
                  duration.as_secs_f64(), client.region());
            client
        }
        Err(e) => {
            error!("Failed to initialize AWS client after {:.2}s: {}", 
                   step_start.elapsed().as_secs_f64(), e);
            return Err(e.into());
        }
    };
    
    // Step 2: Validate AWS permissions
    let step_start = std::time::Instant::now();
    info!("Validating AWS permissions");
    if let Err(e) = aws_client.validate_permissions().await {
        error!("AWS permissions validation failed after {:.2}s: {}", 
               step_start.elapsed().as_secs_f64(), e);
        return Err(e.into());
    }
    info!("AWS permissions validated successfully in {:.2}s", step_start.elapsed().as_secs_f64());
    
    // Step 3: Get instance metadata and server tag
    let step_start = std::time::Instant::now();
    info!("Retrieving instance metadata");
    let metadata_service = MetadataService::new(aws_client.clone());
    let instance_metadata = match metadata_service.get_instance_metadata_with_retry().await {
        Ok(metadata) => {
            let duration = step_start.elapsed();
            info!("Instance metadata retrieved in {:.2}s - ID: {}, AZ: {}, Tags: {}", 
                  duration.as_secs_f64(), metadata.instance_id, 
                  metadata.availability_zone, metadata.tags.len());
            metadata
        }
        Err(e) => {
            error!("Failed to retrieve instance metadata after {:.2}s: {}", 
                   step_start.elapsed().as_secs_f64(), e);
            return Err(e.into());
        }
    };
    
    let step_start = std::time::Instant::now();
    let server_tag = match metadata_service.get_server_tag_value_with_config(config).await {
        Ok(tag) => {
            info!("Server tag retrieved in {:.2}s: {}", step_start.elapsed().as_secs_f64(), tag);
            tag
        }
        Err(e) => {
            error!("Failed to retrieve server tag after {:.2}s: {}", 
                   step_start.elapsed().as_secs_f64(), e);
            return Err(e.into());
        }
    };
    
    // Step 4: Discover matching EBS volumes
    let step_start = std::time::Instant::now();
    info!("Discovering matching EBS volumes for server tag: {}", server_tag);
    let discovery_service = DiscoveryService::new(aws_client.clone());
    let volume_candidates = match discovery_service.find_matching_volumes(
        &server_tag, 
        &instance_metadata.availability_zone,
        &instance_metadata.instance_id,
        &config.ownership_tag_key,
    ).await {
        Ok(candidates) => {
            let duration = step_start.elapsed();
            info!("Volume discovery completed in {:.2}s - found {} candidates", 
                  duration.as_secs_f64(), candidates.len());
            
            // Log details of discovered volumes
            for candidate in &candidates {
                info!("Discovered volume: {} -> {} (state: {:?})", 
                      candidate.volume_id, candidate.mount_path, candidate.current_state);
            }
            candidates
        }
        Err(e) => {
            error!("Volume discovery failed after {:.2}s: {}", 
                   step_start.elapsed().as_secs_f64(), e);
            return Err(e.into());
        }
    };
    
    if volume_candidates.is_empty() {
        let total_duration = pipeline_start.elapsed();
        info!("No volumes found for processing - pipeline completed in {:.2}s", 
              total_duration.as_secs_f64());
        return Ok(Vec::new());
    }
    
    // Step 5: Initialize services for volume processing
    let step_start = std::time::Instant::now();
    info!("Initializing volume processing services");
    let attachment_service = AttachmentService::new(aws_client.clone(), config.clone());
    let filesystem_service = FilesystemService::new();
    let mount_service = MountService::new();
    
    // Validate filesystem tools are available
    if config.auto_format {
        info!("Validating XFS formatting tools");
        if let Err(e) = filesystem_service.validate_xfs_tools() {
            error!("XFS tools validation failed: {}", e);
            return Err(e.into());
        }
    }
    
    // Pre-validate mount permissions for all discovered volumes
    info!("Performing safety validation for all mount paths");
    for candidate in &volume_candidates {
        if let Err(e) = mount_service.validate_mount_permissions(&candidate.mount_path) {
            error!("Mount permission validation failed for path '{}': {}", candidate.mount_path, e);
            return Err(e.into());
        }
    }
    
    info!("Services initialized and safety validation completed in {:.2}s", step_start.elapsed().as_secs_f64());
    
    // Step 6: Process each volume sequentially
    let processing_start = std::time::Instant::now();
    info!("Starting sequential volume processing for {} volumes", volume_candidates.len());
    let mut results = Vec::new();
    let mut total_attachment_time = std::time::Duration::ZERO;
    let mut total_formatting_time = std::time::Duration::ZERO;
    let mut total_mounting_time = std::time::Duration::ZERO;
    
    for (index, candidate) in volume_candidates.iter().enumerate() {
        let volume_start = std::time::Instant::now();
        info!("Processing volume {}/{}: {} -> {}", 
              index + 1, volume_candidates.len(), 
              candidate.volume_id, candidate.mount_path);
        
        let result = process_single_volume(
            candidate,
            &instance_metadata.instance_id,
            &attachment_service,
            &filesystem_service,
            &mount_service,
            config,
        ).await;
        
        let volume_duration = volume_start.elapsed();
        
        // Track operation timing
        if result.success {
            for operation in &result.operation_completed {
                match operation.as_str() {
                    op if op.contains("attachment") => total_attachment_time += volume_duration,
                    op if op.contains("formatting") => total_formatting_time += volume_duration,
                    op if op.contains("mounting") => total_mounting_time += volume_duration,
                    _ => {}
                }
            }
        }
        
        // Log detailed result
        if result.success {
            info!("✓ Volume {} processed successfully in {:.2}s (operations: {})", 
                  result.volume_id, volume_duration.as_secs_f64(),
                  result.operation_completed.join(", "));
        } else {
            error!("✗ Volume {} failed after {:.2}s: {}", 
                   result.volume_id, volume_duration.as_secs_f64(),
                   result.error.as_deref().unwrap_or("unknown error"));
        }
        
        results.push(result);
        
        // Log progress after each volume
        let successful = results.iter().filter(|r| r.success).count();
        let failed = results.iter().filter(|r| !r.success).count();
        let progress_pct = (results.len() as f64 / volume_candidates.len() as f64) * 100.0;
        info!("Progress: {:.1}% ({}/{} volumes, {} successful, {} failed)", 
              progress_pct, results.len(), volume_candidates.len(), successful, failed);
    }
    
    let processing_duration = processing_start.elapsed();
    let total_duration = pipeline_start.elapsed();
    
    // Log comprehensive timing statistics
    info!("Volume processing completed in {:.2}s (total pipeline: {:.2}s)", 
          processing_duration.as_secs_f64(), total_duration.as_secs_f64());
    
    if !results.is_empty() {
        let avg_volume_time = processing_duration.as_secs_f64() / results.len() as f64;
        info!("Average time per volume: {:.2}s", avg_volume_time);
        
        if total_attachment_time > std::time::Duration::ZERO {
            info!("Total attachment time: {:.2}s", total_attachment_time.as_secs_f64());
        }
        if total_formatting_time > std::time::Duration::ZERO {
            info!("Total formatting time: {:.2}s", total_formatting_time.as_secs_f64());
        }
        if total_mounting_time > std::time::Duration::ZERO {
            info!("Total mounting time: {:.2}s", total_mounting_time.as_secs_f64());
        }
    }
    
    info!("EBS volume processing pipeline completed successfully");
    Ok(results)
}

/// Process a single EBS volume through the complete pipeline with cleanup on failure
async fn process_single_volume(
    candidate: &crate::models::VolumeCandidate,
    instance_id: &str,
    attachment_service: &AttachmentService,
    filesystem_service: &FilesystemService,
    mount_service: &MountService,
    config: &Config,
) -> ProcessingResult {
    let volume_id = &candidate.volume_id;
    let mount_path = &candidate.mount_path;
    let mut operations_completed = Vec::new();
    let processing_start = std::time::Instant::now();
    let mut attached_in_this_session = false;
    
    info!("Starting processing for volume {} -> {} (initial state: {:?})", 
          volume_id, mount_path, candidate.current_state);
    
    // Convert candidate to EbsVolume for processing
    let mut volume = candidate.clone().to_ebs_volume();
    
    // Step 1: Attach volume if not already attached
    if !volume.is_attached() {
        let attach_start = std::time::Instant::now();
        info!("Attaching volume {} to instance {}", volume_id, instance_id);
        
        if config.dry_run {
            info!("[DRY-RUN] Would attach volume {} to instance {}", volume_id, instance_id);
            operations_completed.push("attachment (dry-run)".to_string());
        } else {
            match attachment_service.attach_volume(volume_id, instance_id).await {
                Ok(device_path) => {
                    let attach_duration = attach_start.elapsed();
                    info!("Volume {} attached successfully at {} in {:.2}s", 
                          volume_id, device_path, attach_duration.as_secs_f64());
                    volume.set_device_path(device_path);
                    operations_completed.push("attachment".to_string());
                    attached_in_this_session = true;
                }
                Err(e) => {
                    let attach_duration = attach_start.elapsed();
                    // Check if the error is because volume is already attached to this instance
                    if matches!(e, AttachmentError::AlreadyAttached { .. }) {
                        info!("Volume {} is already attached to this instance, skipping attachment", volume_id);
                        // Try to determine device path for already attached volume
                        if let Ok(device_path) = filesystem_service.get_device_path(volume_id) {
                            debug!("Resolved device path for already attached volume {}: {}", volume_id, device_path);
                            volume.set_device_path(device_path);
                        }
                    } else {
                        error!("Failed to attach volume {} after {:.2}s: {}", 
                               volume_id, attach_duration.as_secs_f64(), e);
                        return ProcessingResult::failure(
                            volume_id.clone(), 
                            format!("Attachment failed after {:.2}s: {}", attach_duration.as_secs_f64(), e)
                        );
                    }
                }
            }
        }
    } else {
        info!("Volume {} is already attached, skipping attachment", volume_id);
        // Try to determine device path for already attached volume
        if let Ok(device_path) = filesystem_service.get_device_path(volume_id) {
            debug!("Resolved device path for already attached volume {}: {}", volume_id, device_path);
            volume.set_device_path(device_path);
        }
    }
    
    // Step 2: Resolve device path after attachment
    let device_path = if config.dry_run {
        // In dry-run mode, use a placeholder device path since volume isn't actually attached
        let placeholder_path = "/dev/xvdf".to_string();
        debug!("[DRY-RUN] Using placeholder device path for volume {}: {}", volume_id, placeholder_path);
        placeholder_path
    } else {
        // After attachment, resolve the actual device path
        // This is especially important for Nitro instances where device names are not deterministic
        let resolve_start = std::time::Instant::now();
        match filesystem_service.get_device_path(volume_id) {
            Ok(path) => {
                let resolve_duration = resolve_start.elapsed();
                debug!("Resolved device path for volume {} in {:.2}s: {}", 
                       volume_id, resolve_duration.as_secs_f64(), path);
                path
            }
            Err(e) => {
                let resolve_duration = resolve_start.elapsed();
                let error_msg = format!("Device path resolution failed after {:.2}s: {}", resolve_duration.as_secs_f64(), e);
                return cleanup_partial_failure(
                    volume_id, instance_id, attached_in_this_session, attachment_service, &error_msg
                ).await;
            }
        }
    };
    
    // Step 3: Wait for device to be available and check filesystem
    if !config.dry_run {
        let wait_start = std::time::Instant::now();
        debug!("Waiting for device {} to become available", device_path);
        if let Err(e) = filesystem_service.wait_for_device(&device_path, 30) {
            let wait_duration = wait_start.elapsed();
            let error_msg = format!("Device not available after {:.2}s: {}", wait_duration.as_secs_f64(), e);
            return cleanup_partial_failure(
                volume_id, instance_id, attached_in_this_session, attachment_service, &error_msg
            ).await;
        }
        let wait_duration = wait_start.elapsed();
        debug!("Device {} became available in {:.2}s", device_path, wait_duration.as_secs_f64());
    }
    
    // Step 4: Check and format filesystem if needed
    if config.auto_format {
        let fs_start = std::time::Instant::now();
        debug!("Checking filesystem on device {} for volume {}", device_path, volume_id);
        
        if config.dry_run {
            info!("[DRY-RUN] Would check and potentially format filesystem on {}", device_path);
            operations_completed.push("filesystem check (dry-run)".to_string());
        } else {
            match filesystem_service.has_filesystem(&device_path) {
                Ok(has_fs) => {
                    let check_duration = fs_start.elapsed();
                    if !has_fs {
                        info!("No filesystem detected on {} (checked in {:.2}s), formatting with XFS", 
                              device_path, check_duration.as_secs_f64());
                        
                        let format_start = std::time::Instant::now();
                        match filesystem_service.format_xfs(&device_path, volume_id) {
                            Ok(()) => {
                                let format_duration = format_start.elapsed();
                                info!("Successfully formatted {} with XFS in {:.2}s", 
                                      device_path, format_duration.as_secs_f64());
                                operations_completed.push("formatting".to_string());
                            }
                            Err(e) => {
                                let format_duration = format_start.elapsed();
                                let error_msg = format!("Formatting failed after {:.2}s: {}", format_duration.as_secs_f64(), e);
                                return cleanup_partial_failure(
                                    volume_id, instance_id, attached_in_this_session, attachment_service, &error_msg
                                ).await;
                            }
                        }
                    } else {
                        info!("Filesystem already exists on {} (checked in {:.2}s), skipping formatting", 
                              device_path, check_duration.as_secs_f64());
                        
                        // Log filesystem type if available
                        if let Ok(Some(fs_type)) = filesystem_service.get_filesystem_type(&device_path) {
                            info!("Existing filesystem type on {}: {}", device_path, fs_type);
                        }
                        operations_completed.push("filesystem check".to_string());
                    }
                }
                Err(e) => {
                    let check_duration = fs_start.elapsed();
                    let error_msg = format!("Filesystem check failed after {:.2}s: {}", check_duration.as_secs_f64(), e);
                    return cleanup_partial_failure(
                        volume_id, instance_id, attached_in_this_session, attachment_service, &error_msg
                    ).await;
                }
            }
        }
    } else {
        debug!("Auto-formatting disabled, skipping filesystem operations");
    }
    
    // Step 5: Mount the volume
    let mount_start = std::time::Instant::now();
    debug!("Mounting device {} to {}", device_path, mount_path);
    
    if config.dry_run {
        info!("[DRY-RUN] Would mount {} to {}", device_path, mount_path);
        operations_completed.push("mounting (dry-run)".to_string());
    } else {
        // Check if already mounted
        match mount_service.is_already_mounted(mount_path) {
            Ok(is_mounted) => {
                if is_mounted {
                    let mount_duration = mount_start.elapsed();
                    info!("Path {} is already mounted (checked in {:.2}s), skipping mount operation", 
                          mount_path, mount_duration.as_secs_f64());
                    operations_completed.push("mount check".to_string());
                } else {
                    // Create mount point if needed
                    if config.create_mount_dirs {
                        let mkdir_start = std::time::Instant::now();
                        match mount_service.create_mount_point(mount_path) {
                            Ok(()) => {
                                let mkdir_duration = mkdir_start.elapsed();
                                debug!("Mount point {} created or verified in {:.2}s", 
                                       mount_path, mkdir_duration.as_secs_f64());
                            }
                            Err(e) => {
                                let mkdir_duration = mkdir_start.elapsed();
                                let error_msg = format!("Mount point creation failed after {:.2}s: {}", 
                                                       mkdir_duration.as_secs_f64(), e);
                                return cleanup_partial_failure(
                                    volume_id, instance_id, attached_in_this_session, attachment_service, &error_msg
                                ).await;
                            }
                        }
                    }
                    
                    // Perform the mount
                    let actual_mount_start = std::time::Instant::now();
                    match mount_service.mount_volume(&device_path, mount_path) {
                        Ok(()) => {
                            let mount_duration = actual_mount_start.elapsed();
                            let total_mount_duration = mount_start.elapsed();
                            info!("Successfully mounted {} to {} in {:.2}s (total mount process: {:.2}s)", 
                                  device_path, mount_path, mount_duration.as_secs_f64(), 
                                  total_mount_duration.as_secs_f64());
                            operations_completed.push("mounting".to_string());
                        }
                        Err(e) => {
                            let mount_duration = actual_mount_start.elapsed();
                            let error_msg = format!("Mounting failed after {:.2}s: {}", mount_duration.as_secs_f64(), e);
                            return cleanup_partial_failure(
                                volume_id, instance_id, attached_in_this_session, attachment_service, &error_msg
                            ).await;
                        }
                    }
                }
            }
            Err(e) => {
                let mount_duration = mount_start.elapsed();
                let error_msg = format!("Mount check failed after {:.2}s: {}", mount_duration.as_secs_f64(), e);
                return cleanup_partial_failure(
                    volume_id, instance_id, attached_in_this_session, attachment_service, &error_msg
                ).await;
            }
        }
    }
    
    // Step 6: Apply ownership if specified
    if let Some(ref ownership_tag_value) = candidate.ownership_tag {
        info!("Ownership tag detected for volume {}: {}", volume_id, ownership_tag_value);

        match OwnershipParser::parse(ownership_tag_value) {
            Ok(ownership) => {
                info!("Parsed ownership for volume {}: uid={}, gid={}",
                      volume_id, ownership.uid, ownership.gid);

                match OwnershipApplicator::apply(mount_path, &ownership, volume_id, config.dry_run) {
                    Ok(()) => {
                        operations_completed.push("ownership applied".to_string());
                    }
                    Err(e) => {
                        error!("Failed to apply ownership to {} for volume {}: {}",
                               mount_path, volume_id, e);
                        // Note: We don't fail the entire operation, volume remains mounted
                    }
                }
            }
            Err(e) => {
                error!("Failed to parse ownership tag '{}' for volume {}: {}",
                       ownership_tag_value, volume_id, e);
                // Note: We don't fail the entire operation, volume remains mounted
            }
        }
    } else {
        debug!("No ownership tag specified for volume {}, using default ownership", volume_id);
    }

    let total_processing_duration = processing_start.elapsed();
    info!("Successfully completed processing for volume {} -> {} in {:.2}s", 
          volume_id, mount_path, total_processing_duration.as_secs_f64());
    ProcessingResult::success(volume_id.clone(), mount_path.clone(), operations_completed)
}

/// Handle cleanup for partial failures
async fn cleanup_partial_failure(
    volume_id: &str,
    instance_id: &str,
    attached_in_this_session: bool,
    attachment_service: &AttachmentService,
    error_msg: &str,
) -> ProcessingResult {
    error!("Processing failed for volume {}: {}", volume_id, error_msg);
    
    if attached_in_this_session {
        warn!("Attempting cleanup: detaching volume {} that was attached in this session", volume_id);
        
        match attachment_service.detach_volume_for_cleanup(volume_id, instance_id).await {
            Ok(_) => {
                info!("Successfully detached volume {} during cleanup", volume_id);
            }
            Err(cleanup_err) => {
                error!("Failed to detach volume {} during cleanup: {}. Manual intervention may be required.", 
                       volume_id, cleanup_err);
            }
        }
    }
    
    ProcessingResult::failure(volume_id.to_string(), error_msg.to_string())
}

/// Log comprehensive summary of processing results
fn log_processing_summary(results: &[ProcessingResult]) {
    info!("=== EBS Auto-Mount Processing Summary ===");
    
    let total_volumes = results.len();
    let successful_volumes = results.iter().filter(|r| r.success).count();
    let failed_volumes = results.iter().filter(|r| !r.success).count();
    let success_rate = if total_volumes > 0 {
        (successful_volumes as f64 / total_volumes as f64) * 100.0
    } else {
        0.0
    };
    
    info!("Total volumes processed: {}", total_volumes);
    info!("Successful operations: {} ({:.1}%)", successful_volumes, success_rate);
    info!("Failed operations: {} ({:.1}%)", failed_volumes, 100.0 - success_rate);
    
    if successful_volumes > 0 {
        info!("Successfully processed volumes:");
        for result in results.iter().filter(|r| r.success) {
            if let Some(mount_path) = &result.mount_path {
                info!("  ✓ {} -> {} (operations: {})", 
                      result.volume_id, mount_path, 
                      result.operation_completed.join(", "));
            }
        }
    }
    
    if failed_volumes > 0 {
        error!("Failed volume operations:");
        for result in results.iter().filter(|r| !r.success) {
            if let Some(error) = &result.error {
                error!("  ✗ {}: {}", result.volume_id, error);
            }
        }
        
        // Analyze failure patterns
        let mut failure_types = std::collections::HashMap::new();
        for result in results.iter().filter(|r| !r.success) {
            if let Some(error) = &result.error {
                let failure_type = if error.contains("Attachment failed") {
                    "Attachment"
                } else if error.contains("Formatting failed") {
                    "Formatting"
                } else if error.contains("Mounting failed") {
                    "Mounting"
                } else if error.contains("Device not available") {
                    "Device Availability"
                } else if error.contains("Mount check failed") {
                    "Mount Check"
                } else {
                    "Other"
                };
                *failure_types.entry(failure_type).or_insert(0) += 1;
            }
        }
        
        if !failure_types.is_empty() {
            error!("Failure analysis:");
            for (failure_type, count) in failure_types {
                error!("  {}: {} volumes", failure_type, count);
            }
        }
    }
    
    // Log operation statistics
    let mut operation_counts = std::collections::HashMap::new();
    for result in results.iter().filter(|r| r.success) {
        for operation in &result.operation_completed {
            *operation_counts.entry(operation.clone()).or_insert(0) += 1;
        }
    }
    
    if !operation_counts.is_empty() {
        info!("Operation statistics:");
        let mut sorted_ops: Vec<_> = operation_counts.iter().collect();
        sorted_ops.sort_by(|a, b| b.1.cmp(a.1)); // Sort by count descending
        
        for (operation, count) in sorted_ops {
            let percentage = (*count as f64 / successful_volumes as f64) * 100.0;
            info!("  {}: {} volumes ({:.1}%)", operation, count, percentage);
        }
    }
    
    // Log recommendations based on results
    if failed_volumes > 0 {
        warn!("Recommendations:");
        if results.iter().any(|r| r.error.as_ref().map_or(false, |e| e.contains("permissions"))) {
            warn!("  - Check AWS IAM permissions for EC2 and EBS operations");
        }
        if results.iter().any(|r| r.error.as_ref().map_or(false, |e| e.contains("Device not available"))) {
            warn!("  - Verify EBS volumes are in the same availability zone as the instance");
        }
        if results.iter().any(|r| r.error.as_ref().map_or(false, |e| e.contains("Mounting failed"))) {
            warn!("  - Check filesystem compatibility and mount point permissions");
        }
    }
    
    if successful_volumes == total_volumes && total_volumes > 0 {
        info!("🎉 All volumes processed successfully!");
    } else if successful_volumes > 0 {
        info!("✅ Partial success: {}/{} volumes processed successfully", successful_volumes, total_volumes);
    }
    
    info!("========================================");
}

fn init_logging(log_level: &str) {
    let filter = match log_level.to_lowercase().as_str() {
        "error" => "error",
        "warn" => "warn", 
        "info" => "info",
        "debug" => "debug",
        "trace" => "trace",
        _ => {
            eprintln!("Invalid log level '{}', defaulting to 'info'", log_level);
            "info"
        }
    };
    
    // Initialize structured logging with JSON format for production use
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .with_thread_ids(true)
        .with_file(true)
        .with_line_number(true)
        .with_level(true)
        .with_ansi(atty::is(atty::Stream::Stdout)) // Only use colors if outputting to terminal
        .with_timer(tracing_subscriber::fmt::time::ChronoUtc::rfc_3339());
    
    // Use JSON format if LOG_FORMAT=json environment variable is set
    if std::env::var("LOG_FORMAT").unwrap_or_default().to_lowercase() == "json" {
        subscriber.json().init();
    } else {
        subscriber.init();
    }
    
    info!("Logging initialized with level: {}", log_level);
}