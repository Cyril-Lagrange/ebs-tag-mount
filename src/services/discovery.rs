//! EBS volume discovery service

use crate::errors::DiscoveryError;
use crate::models::{VolumeCandidate, VolumeState};
use crate::services::AwsClientManager;
use aws_sdk_ec2::types::{Filter, Volume};
use std::collections::HashMap;
use tracing::{debug, info, warn};

/// Service for discovering EBS volumes that match instance tags
pub struct DiscoveryService {
    client: AwsClientManager,
}

impl DiscoveryService {
    /// Create a new discovery service
    pub fn new(client: AwsClientManager) -> Self {
        Self { client }
    }
    
    /// Find EBS volumes matching the server tag in the same AZ
    pub async fn find_matching_volumes(
        &self,
        server_tag: &str,
        availability_zone: &str,
        instance_id: &str,
        ownership_tag_key: &str,
    ) -> Result<Vec<VolumeCandidate>, DiscoveryError> {
        info!(
            "Discovering EBS volumes for server tag '{}' in AZ '{}'",
            server_tag, availability_zone
        );

        // Validate the server tag value
        self.validate_server_tag_value(server_tag)?;

        // Query EBS volumes in the same availability zone
        let volumes = self.query_volumes_in_az(availability_zone).await?;
        debug!("Found {} total volumes in AZ '{}'", volumes.len(), availability_zone);

        // Filter volumes by server tag and extract mount paths
        let candidates = self.filter_by_server_tag(volumes, server_tag, instance_id, ownership_tag_key)?;
        
        info!(
            "Found {} matching volume candidates for server tag '{}'",
            candidates.len(), server_tag
        );

        Ok(candidates)
    }

    /// Validate server tag value format
    pub fn validate_server_tag_value(&self, server_tag: &str) -> Result<(), DiscoveryError> {
        let normalized_tag = server_tag.trim();

        if normalized_tag.is_empty() {
            return Err(DiscoveryError::InvalidTagFormat {
                volume_id: "instance".to_string(),
                tag_key: "EBS-TAG-MOUNT-SERVER".to_string(),
                tag_value: server_tag.to_string(),
            });
        }

        // Check for invalid characters that might cause issues
        if normalized_tag.contains('\n') || normalized_tag.contains('\r') {
            return Err(DiscoveryError::InvalidTagFormat {
                volume_id: "instance".to_string(),
                tag_key: "EBS-TAG-MOUNT-SERVER".to_string(),
                tag_value: "contains newline characters".to_string(),
            });
        }

        // Check for excessively long tag values (AWS limit is 256 characters)
        if normalized_tag.len() > 256 {
            return Err(DiscoveryError::InvalidTagFormat {
                volume_id: "instance".to_string(),
                tag_key: "EBS-TAG-MOUNT-SERVER".to_string(),
                tag_value: format!("too long ({} characters, max 256)", normalized_tag.len()),
            });
        }

        Ok(())
    }

    /// Query all EBS volumes in the specified availability zone
    async fn query_volumes_in_az(&self, availability_zone: &str) -> Result<Vec<Volume>, DiscoveryError> {
        debug!("Querying EBS volumes in availability zone: {}", availability_zone);

        // Create filter for availability zone
        let az_filter = Filter::builder()
            .name("availability-zone")
            .values(availability_zone)
            .build();

        // Query volumes with pagination support
        let mut all_volumes = Vec::new();
        let mut next_token: Option<String> = None;

        loop {
            let mut request = self.client.ec2_client()
                .describe_volumes()
                .filters(az_filter.clone());

            if let Some(token) = next_token {
                request = request.next_token(token);
            }

            match request.send().await {
                Ok(response) => {
                    if let Some(volumes) = response.volumes {
                        all_volumes.extend(volumes);
                    }

                    // Check if there are more pages
                    next_token = response.next_token;
                    if next_token.is_none() {
                        break;
                    }
                }
                Err(err) => {
                    let error_msg = err.to_string();
                    if error_msg.contains("UnauthorizedOperation") || error_msg.contains("AccessDenied") {
                        return Err(DiscoveryError::AccessDenied {
                            availability_zone: availability_zone.to_string(),
                        });
                    } else {
                        return Err(DiscoveryError::QueryFailed {
                            availability_zone: availability_zone.to_string(),
                            reason: error_msg,
                        });
                    }
                }
            }
        }

        debug!("Successfully queried {} volumes in AZ '{}'", all_volumes.len(), availability_zone);
        Ok(all_volumes)
    }

    /// Filter volumes by server tag and extract mount paths
    fn filter_by_server_tag(
        &self,
        volumes: Vec<Volume>,
        server_tag: &str,
        instance_id: &str,
        ownership_tag_key: &str,
    ) -> Result<Vec<VolumeCandidate>, DiscoveryError> {
        let mut candidates = Vec::new();
        let mut skipped_attached = 0;
        let mut skipped_invalid_tags = 0;
        let mut skipped_invalid_paths = 0;

        for volume in volumes {
            let volume_id = volume.volume_id().unwrap_or("unknown").to_string();
            
            // Skip volumes that are already attached to OTHER instances
            if self.is_volume_attached(&volume) {
                if let Some(attached_instance) = self.get_attached_instance_id(&volume) {
                    if attached_instance != instance_id {
                        debug!(
                            "Skipping volume {} - already attached to different instance {}",
                            volume_id, attached_instance
                        );
                        skipped_attached += 1;
                        continue;
                    } else {
                        debug!(
                            "Volume {} is already attached to this instance {} - will process for mounting",
                            volume_id, instance_id
                        );
                    }
                }
            }

            // Extract tags into a HashMap for easier access
            let tags = self.extract_volume_tags(&volume);

            // Validate that volume has required tags
            if let Err(validation_error) = self.validate_volume_tags(&volume_id, &tags) {
                debug!(
                    "Skipping volume {} - tag validation failed: {}",
                    volume_id, validation_error
                );
                skipped_invalid_tags += 1;
                continue;
            }

            // Check if volume has matching server tag
            if let Some(volume_server_tag) = tags.get("EBS-TAG-MOUNT-SERVER") {
                if self.tags_match(volume_server_tag, server_tag) {
                    // Extract mount path from EBS-TAG-MOUNT-PATH tag
                    if let Some(mount_path) = tags.get("EBS-TAG-MOUNT-PATH") {
                        // Validate mount path format
                        if let Err(validation_error) = self.validate_mount_path(mount_path) {
                            warn!(
                                "Volume {} has invalid mount path '{}': {}",
                                volume_id, mount_path, validation_error
                            );
                            skipped_invalid_paths += 1;
                            continue;
                        }

                        // Convert AWS volume state to our VolumeState enum
                        let current_state = volume.state()
                            .map(|s| VolumeState::from(s.as_str()))
                            .unwrap_or(VolumeState::Available);

                        let mut candidate = VolumeCandidate::new(
                            volume_id.clone(),
                            mount_path.clone(),
                            current_state,
                        );

                        // Read ownership tag if present
                        candidate.ownership_tag = tags.get(ownership_tag_key).cloned();

                        debug!(
                            "Found matching volume: {} -> {} (state: {:?})",
                            volume_id, mount_path, candidate.current_state
                        );

                        candidates.push(candidate);
                    }
                } else {
                    debug!(
                        "Volume {} server tag '{}' does not match instance tag '{}'",
                        volume_id, volume_server_tag, server_tag
                    );
                }
            }
        }

        // Log summary of filtering results
        debug!(
            "Volume filtering summary: {} candidates found, {} already attached, {} invalid tags, {} invalid paths",
            candidates.len(), skipped_attached, skipped_invalid_tags, skipped_invalid_paths
        );

        if candidates.is_empty() {
            return Err(DiscoveryError::NoMatchingVolumes {
                server_tag: server_tag.to_string(),
                availability_zone: "unknown".to_string(), // AZ not available in this context
            });
        }

        Ok(candidates)
    }

    /// Extract volume tags into a HashMap
    fn extract_volume_tags(&self, volume: &Volume) -> HashMap<String, String> {
        let mut tags = HashMap::new();

        for tag in volume.tags() {
            if let (Some(key), Some(value)) = (tag.key(), tag.value()) {
                tags.insert(key.to_string(), value.to_string());
            }
        }

        tags
    }

    /// Check if two tag values match (handles case sensitivity and whitespace)
    fn tags_match(&self, volume_tag: &str, instance_tag: &str) -> bool {
        // Normalize both tags by trimming whitespace and converting to lowercase
        let normalized_volume_tag = self.normalize_tag_value(volume_tag);
        let normalized_instance_tag = self.normalize_tag_value(instance_tag);
        
        normalized_volume_tag == normalized_instance_tag
    }

    /// Normalize tag value for consistent comparison
    fn normalize_tag_value(&self, tag_value: &str) -> String {
        // Trim whitespace, convert to lowercase, and collapse multiple spaces
        tag_value
            .trim()
            .to_lowercase()
            .split_whitespace()
            .collect::<Vec<&str>>()
            .join(" ")
    }

    /// Validate that required tags are present on a volume with detailed error handling
    fn validate_volume_tags(&self, volume_id: &str, tags: &HashMap<String, String>) -> Result<(), DiscoveryError> {
        // Check for required EBS-TAG-MOUNT-SERVER tag
        if !tags.contains_key("EBS-TAG-MOUNT-SERVER") {
            debug!("Volume {} missing EBS-TAG-MOUNT-SERVER tag. Available tags: {:?}", 
                   volume_id, tags.keys().collect::<Vec<_>>());
            return Err(DiscoveryError::MissingRequiredTag {
                volume_id: volume_id.to_string(),
                tag_key: "EBS-TAG-MOUNT-SERVER".to_string(),
            });
        }

        // Check for required EBS-TAG-MOUNT-PATH tag
        if !tags.contains_key("EBS-TAG-MOUNT-PATH") {
            debug!("Volume {} missing EBS-TAG-MOUNT-PATH tag. Available tags: {:?}", 
                   volume_id, tags.keys().collect::<Vec<_>>());
            return Err(DiscoveryError::MissingRequiredTag {
                volume_id: volume_id.to_string(),
                tag_key: "EBS-TAG-MOUNT-PATH".to_string(),
            });
        }

        // Validate tag values are not empty with detailed error messages
        if let Some(server_tag) = tags.get("EBS-TAG-MOUNT-SERVER") {
            if server_tag.trim().is_empty() {
                warn!("Volume {} has empty EBS-TAG-MOUNT-SERVER tag value", volume_id);
                return Err(DiscoveryError::InvalidTagFormat {
                    volume_id: volume_id.to_string(),
                    tag_key: "EBS-TAG-MOUNT-SERVER".to_string(),
                    tag_value: format!("empty value: '{}'", server_tag),
                });
            }
        }

        if let Some(mount_path) = tags.get("EBS-TAG-MOUNT-PATH") {
            if mount_path.trim().is_empty() {
                warn!("Volume {} has empty EBS-TAG-MOUNT-PATH tag value", volume_id);
                return Err(DiscoveryError::InvalidTagFormat {
                    volume_id: volume_id.to_string(),
                    tag_key: "EBS-TAG-MOUNT-PATH".to_string(),
                    tag_value: format!("empty value: '{}'", mount_path),
                });
            }
        }

        Ok(())
    }
    
    /// Handle missing tags gracefully by providing detailed guidance
    pub fn handle_missing_tags_gracefully(&self, volumes_with_missing_tags: &[(String, String)]) -> String {
        if volumes_with_missing_tags.is_empty() {
            return String::new();
        }
        
        let mut guidance = String::from("Volumes with missing required tags found:\n");
        
        for (volume_id, missing_tag) in volumes_with_missing_tags {
            guidance.push_str(&format!("  - Volume {}: missing '{}' tag\n", volume_id, missing_tag));
        }
        
        guidance.push_str("\nTo fix this issue:\n");
        guidance.push_str("1. Add the required tags to your EBS volumes:\n");
        guidance.push_str("   - EBS-TAG-MOUNT-SERVER: should match the instance's server tag\n");
        guidance.push_str("   - EBS-TAG-MOUNT-PATH: absolute path where the volume should be mounted\n");
        guidance.push_str("2. Ensure your instance has the EBS-TAG-MOUNT-SERVER tag\n");
        guidance.push_str("3. Re-run the EBS Auto-Mount system\n");
        
        guidance
    }

    /// Check if volume is already attached to any instance
    fn is_volume_attached(&self, volume: &Volume) -> bool {
        !volume.attachments().is_empty()
    }

    /// Get the instance ID that a volume is attached to (if any)
    fn get_attached_instance_id(&self, volume: &Volume) -> Option<String> {
        volume.attachments()
            .first()
            .and_then(|attachment| attachment.instance_id().map(|id| id.to_string()))
    }

    /// Validate mount path format
    fn validate_mount_path(&self, mount_path: &str) -> Result<(), String> {
        let trimmed_path = mount_path.trim();

        // Check if path is absolute
        if !trimmed_path.starts_with('/') {
            return Err("Mount path must be absolute (start with '/')".to_string());
        }

        // Check for empty path
        if trimmed_path == "/" {
            return Err("Mount path cannot be root directory".to_string());
        }

        // Check for invalid characters or patterns
        if trimmed_path.contains("..") {
            return Err("Mount path cannot contain '..' (directory traversal)".to_string());
        }

        // Check for double slashes
        if trimmed_path.contains("//") {
            return Err("Mount path cannot contain double slashes".to_string());
        }

        // Check for trailing slash (except root)
        if trimmed_path.len() > 1 && trimmed_path.ends_with('/') {
            return Err("Mount path cannot end with '/' (except root)".to_string());
        }

        Ok(())
    }
}