//! EC2 instance metadata service

use crate::errors::MetadataError;
use crate::models::{InstanceMetadata, Config};
use crate::services::AwsClientManager;

use std::collections::HashMap;
use tracing::{info, debug, error, warn};

/// Service for retrieving EC2 instance metadata
pub struct MetadataService {
    client: AwsClientManager,
}

impl MetadataService {
    /// Create a new metadata service
    pub fn new(client: AwsClientManager) -> Self {
        Self { client }
    }
    
    /// Get instance metadata including ID, AZ, and tags
    pub async fn get_instance_metadata(&self) -> Result<InstanceMetadata, MetadataError> {
        info!("Retrieving EC2 instance metadata");
        
        // First, get the current instance ID from EC2 instance metadata service
        let instance_id = self.get_current_instance_id().await?;
        debug!("Current instance ID: {}", instance_id);
        
        // Query EC2 API for instance details
        let describe_result = self.client.ec2_client()
            .describe_instances()
            .instance_ids(&instance_id)
            .send()
            .await
            .map_err(|err| {
                error!("Failed to describe instance {}: {:?}", instance_id, err);
                MetadataError::RetrievalFailed {
                    instance_id: instance_id.clone(),
                    reason: format!("AWS API error: {}", err),
                }
            })?;
        
        // Extract instance information
        let reservations = describe_result.reservations();
        if reservations.is_empty() {
            return Err(MetadataError::InstanceNotFound { instance_id });
        }
        
        let instances = reservations[0].instances();
        let instance = instances.first()
            .ok_or_else(|| MetadataError::InstanceNotFound { 
                instance_id: instance_id.clone() 
            })?;
        
        // Extract availability zone
        let availability_zone = instance.placement()
            .and_then(|p| p.availability_zone())
            .ok_or_else(|| MetadataError::InvalidFormat {
                field: "availability_zone".to_string(),
                details: "Instance placement information not available".to_string(),
            })?
            .to_string();
        
        debug!("Instance availability zone: {}", availability_zone);
        
        // Extract tags
        let mut tags = HashMap::new();
        for tag in instance.tags() {
            if let (Some(key), Some(value)) = (tag.key(), tag.value()) {
                tags.insert(key.to_string(), value.to_string());
            }
        }
        
        debug!("Retrieved {} tags for instance {}", tags.len(), instance_id);
        
        let metadata = InstanceMetadata {
            instance_id,
            availability_zone,
            tags,
        };
        
        info!("Successfully retrieved instance metadata");
        Ok(metadata)
    }
    
    /// Get the server tag value for this instance
    pub async fn get_server_tag_value(&self) -> Result<String, MetadataError> {
        let config = Config::default();
        self.get_server_tag_value_with_config(&config).await
    }
    
    /// Get the server tag value using provided configuration with enhanced error handling
    pub async fn get_server_tag_value_with_config(&self, config: &Config) -> Result<String, MetadataError> {
        info!("Retrieving server tag value for key: {}", config.server_tag_key);
        
        let metadata = self.get_instance_metadata().await?;
        
        match metadata.get_server_tag(&config.server_tag_key) {
            Some(tag_value) => {
                info!("Found server tag value: {}", tag_value);
                Ok(tag_value.clone())
            }
            None => {
                // Provide detailed guidance for missing instance tags
                let available_tags: Vec<String> = metadata.tags.keys().cloned().collect();
                let guidance = self.create_missing_tag_guidance(&config.server_tag_key, &available_tags);
                
                error!("Required server tag '{}' not found on instance {}. {}", 
                      config.server_tag_key, metadata.instance_id, guidance);
                
                Err(MetadataError::TagNotFound {
                    tag_key: config.server_tag_key.clone(),
                    instance_id: metadata.instance_id,
                })
            }
        }
    }
    
    /// Create helpful guidance for missing instance tags
    fn create_missing_tag_guidance(&self, required_tag: &str, available_tags: &[String]) -> String {
        let mut guidance = String::new();
        
        if available_tags.is_empty() {
            guidance.push_str("No tags found on this instance.");
        } else {
            guidance.push_str(&format!("Available tags: {}", available_tags.join(", ")));
        }
        
        guidance.push_str(&format!(
            "\n\nTo fix this issue:\n\
            1. Add the '{}' tag to this EC2 instance\n\
            2. Set the tag value to identify this server (e.g., 'web-server-01')\n\
            3. Ensure EBS volumes have matching '{}' tag values\n\
            4. Re-run the EBS Auto-Mount system",
            required_tag, required_tag
        ));
        
        guidance
    }
    
    /// Handle edge cases in instance metadata retrieval
    pub async fn get_instance_metadata_with_retry(&self) -> Result<InstanceMetadata, MetadataError> {
        let max_retries = 3;
        let mut retry_count = 0;
        let mut delay = std::time::Duration::from_millis(500);
        
        loop {
            match self.get_instance_metadata().await {
                Ok(metadata) => return Ok(metadata),
                Err(err) => {
                    if retry_count >= max_retries {
                        error!("Failed to retrieve instance metadata after {} retries: {}", max_retries, err);
                        return Err(err);
                    }
                    
                    // Only retry for transient errors
                    if self.is_retryable_metadata_error(&err) {
                        retry_count += 1;
                        warn!("Instance metadata retrieval failed (attempt {}/{}), retrying in {:?}: {}", 
                              retry_count, max_retries + 1, delay, err);
                        
                        tokio::time::sleep(delay).await;
                        delay = std::cmp::min(delay * 2, std::time::Duration::from_secs(10));
                    } else {
                        error!("Non-retryable metadata error: {}", err);
                        return Err(err);
                    }
                }
            }
        }
    }
    
    /// Check if a metadata error is retryable
    fn is_retryable_metadata_error(&self, error: &MetadataError) -> bool {
        match error {
            MetadataError::ServiceUnavailable(_) => true,
            MetadataError::RetrievalFailed { reason, .. } => {
                // Retry for network-related issues
                reason.contains("timeout") || 
                reason.contains("connection") || 
                reason.contains("network") ||
                reason.contains("temporary")
            }
            _ => false,
        }
    }
    
    /// Get the current EC2 instance ID from instance metadata service
    async fn get_current_instance_id(&self) -> Result<String, MetadataError> {
        debug!("Retrieving instance ID from EC2 instance metadata service");
        
        // Try to get instance ID from EC2 instance metadata service (IMDS)
        match self.query_imds_token().await {
            Ok(token) => {
                self.query_imds_with_token(&token, "instance-id").await
            }
            Err(_) => {
                // Fallback: try without token (IMDSv1)
                debug!("IMDSv2 failed, trying IMDSv1");
                self.query_imds_v1("instance-id").await
            }
        }
    }
    
    /// Get IMDSv2 token for secure metadata access
    async fn query_imds_token(&self) -> Result<String, MetadataError> {
        use std::time::Duration;
        
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|e| MetadataError::ServiceUnavailable(format!("HTTP client error: {}", e)))?;
        
        let response = client
            .put("http://169.254.169.254/latest/api/token")
            .header("X-aws-ec2-metadata-token-ttl-seconds", "21600")
            .send()
            .await
            .map_err(|e| MetadataError::ServiceUnavailable(format!("IMDS token request failed: {}", e)))?;
        
        if response.status().is_success() {
            let token = response.text().await
                .map_err(|e| MetadataError::ServiceUnavailable(format!("Failed to read token: {}", e)))?;
            Ok(token)
        } else {
            Err(MetadataError::ServiceUnavailable(
                format!("IMDS token request failed with status: {}", response.status())
            ))
        }
    }
    
    /// Query IMDS with token (IMDSv2)
    async fn query_imds_with_token(&self, token: &str, path: &str) -> Result<String, MetadataError> {
        use std::time::Duration;
        
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|e| MetadataError::ServiceUnavailable(format!("HTTP client error: {}", e)))?;
        
        let url = format!("http://169.254.169.254/latest/meta-data/{}", path);
        let response = client
            .get(&url)
            .header("X-aws-ec2-metadata-token", token)
            .send()
            .await
            .map_err(|e| MetadataError::ServiceUnavailable(format!("IMDS request failed: {}", e)))?;
        
        if response.status().is_success() {
            let content = response.text().await
                .map_err(|e| MetadataError::ServiceUnavailable(format!("Failed to read response: {}", e)))?;
            Ok(content.trim().to_string())
        } else {
            Err(MetadataError::ServiceUnavailable(
                format!("IMDS request failed with status: {}", response.status())
            ))
        }
    }
    
    /// Query IMDS without token (IMDSv1 fallback)
    async fn query_imds_v1(&self, path: &str) -> Result<String, MetadataError> {
        use std::time::Duration;
        
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|e| MetadataError::ServiceUnavailable(format!("HTTP client error: {}", e)))?;
        
        let url = format!("http://169.254.169.254/latest/meta-data/{}", path);
        let response = client
            .get(&url)
            .send()
            .await
            .map_err(|e| MetadataError::ServiceUnavailable(format!("IMDS request failed: {}", e)))?;
        
        if response.status().is_success() {
            let content = response.text().await
                .map_err(|e| MetadataError::ServiceUnavailable(format!("Failed to read response: {}", e)))?;
            Ok(content.trim().to_string())
        } else {
            Err(MetadataError::ServiceUnavailable(
                format!("IMDS request failed with status: {}", response.status())
            ))
        }
    }
    
    /// Validate that the instance has all required tags
    pub async fn validate_required_tags(&self, config: &Config) -> Result<(), MetadataError> {
        info!("Validating required instance tags");
        
        let metadata = self.get_instance_metadata().await?;
        
        // Check for server tag
        if !metadata.has_server_tag(&config.server_tag_key) {
            return Err(MetadataError::TagNotFound {
                tag_key: config.server_tag_key.clone(),
                instance_id: metadata.instance_id,
            });
        }
        
        info!("Instance tag validation successful");
        Ok(())
    }
}