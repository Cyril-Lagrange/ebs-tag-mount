//! AWS client management and configuration

use aws_config::BehaviorVersion;
use aws_sdk_ec2::Client as Ec2Client;

use crate::errors::AwsError;
use tracing::{info, debug, error, warn};
use std::time::Duration;

/// Manages AWS SDK clients and handles authentication/configuration
#[derive(Debug, Clone)]
pub struct AwsClientManager {
    ec2_client: Ec2Client,
    region: String,
}

impl AwsClientManager {
    /// Create a new AWS client manager with default configuration
    pub async fn new() -> Result<Self, AwsError> {
        info!("Initializing AWS client manager");
        
        // Load AWS configuration with proper error handling
        let config = aws_config::defaults(BehaviorVersion::latest())
            .load()
            .await;
        
        // Get region from config or detect from environment
        let region = Self::detect_region(&config)?;
        debug!("Using AWS region: {}", region);
        
        let ec2_client = Ec2Client::new(&config);
        
        let client_manager = Self {
            ec2_client,
            region,
        };
        
        // Validate connection and credentials
        client_manager.validate_connection().await?;
        
        info!("AWS client manager initialized successfully");
        Ok(client_manager)
    }
    
    /// Create a new AWS client manager with explicit region
    pub async fn new_with_region(region: &str) -> Result<Self, AwsError> {
        info!("Initializing AWS client manager with region: {}", region);
        
        let config = aws_config::defaults(BehaviorVersion::latest())
            .region(aws_config::Region::new(region.to_string()))
            .load()
            .await;
        
        let ec2_client = Ec2Client::new(&config);
        
        let client_manager = Self {
            ec2_client,
            region: region.to_string(),
        };
        
        // Validate connection and credentials
        client_manager.validate_connection().await?;
        
        info!("AWS client manager initialized successfully with region: {}", region);
        Ok(client_manager)
    }
    
    /// Detect AWS region from configuration or environment
    fn detect_region(config: &aws_config::SdkConfig) -> Result<String, AwsError> {
        if let Some(region) = config.region() {
            Ok(region.as_ref().to_string())
        } else {
            // Try to get region from environment variables
            if let Ok(region) = std::env::var("AWS_REGION") {
                Ok(region)
            } else if let Ok(region) = std::env::var("AWS_DEFAULT_REGION") {
                Ok(region)
            } else {
                // Try to detect from EC2 instance metadata
                debug!("No region configured, attempting to detect from instance metadata");
                Err(AwsError::Config(
                    "No AWS region configured. Set AWS_REGION environment variable or configure AWS CLI".to_string()
                ))
            }
        }
    }
    
    /// Validate AWS connection and credentials
    async fn validate_connection(&self) -> Result<(), AwsError> {
        debug!("Validating AWS connection and credentials");
        
        // Test connection by making a simple API call
        // Note: AWS EC2 API requires max_results to be at least 5
        match self.ec2_client.describe_instances()
            .max_results(5)
            .send()
            .await
        {
            Ok(_) => {
                debug!("AWS connection validation successful");
                Ok(())
            }
            Err(err) => {
                error!("AWS connection validation failed: {:?}", err);
                
                // Convert SDK error to our error type
                let error_msg = err.to_string();
                if error_msg.contains("UnauthorizedOperation") || error_msg.contains("AccessDenied") {
                    Err(AwsError::PermissionDenied {
                        operation: "describe_instances".to_string(),
                        details: error_msg,
                    })
                } else {
                    Err(AwsError::Authentication(
                        "Failed to authenticate with AWS. Check your credentials and permissions".to_string()
                    ))
                }
            }
        }
    }
    
    /// Get reference to the EC2 client
    pub fn ec2_client(&self) -> &Ec2Client {
        &self.ec2_client
    }
    
    /// Get the current AWS region
    pub fn region(&self) -> &str {
        &self.region
    }
    
    /// Test if the client has the required permissions for EBS operations
    pub async fn validate_permissions(&self) -> Result<(), AwsError> {
        debug!("Validating required AWS permissions");
        
        // Test describe_instances permission with retry
        if let Err(err) = self.retry_aws_operation(|| async {
            self.ec2_client.describe_instances()
                .max_results(5)
                .send()
                .await
                .map_err(|e| self.convert_sdk_error("describe_instances", e))
        }).await {
            return Err(AwsError::PermissionDenied {
                operation: "describe_instances".to_string(),
                details: format!("Required for instance metadata retrieval: {}", err),
            });
        }
        
        // Test describe_volumes permission with retry
        if let Err(err) = self.retry_aws_operation(|| async {
            self.ec2_client.describe_volumes()
                .max_results(5)
                .send()
                .await
                .map_err(|e| self.convert_sdk_error("describe_volumes", e))
        }).await {
            return Err(AwsError::PermissionDenied {
                operation: "describe_volumes".to_string(),
                details: format!("Required for volume discovery: {}", err),
            });
        }
        
        debug!("AWS permissions validation successful");
        Ok(())
    }
    
    /// Retry AWS operations with exponential backoff for transient errors
    pub async fn retry_aws_operation<F, Fut, T>(&self, operation: F) -> Result<T, AwsError>
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = Result<T, AwsError>>,
    {
        let max_retries = 3;
        let mut retry_count = 0;
        let mut delay = Duration::from_millis(100);
        
        loop {
            match operation().await {
                Ok(result) => return Ok(result),
                Err(err) => {
                    if retry_count >= max_retries {
                        error!("AWS operation failed after {} retries: {}", max_retries, err);
                        return Err(err);
                    }
                    
                    if err.is_recoverable() {
                        retry_count += 1;
                        warn!("AWS operation failed (attempt {}/{}), retrying in {:?}: {}", 
                              retry_count, max_retries + 1, delay, err);
                        
                        tokio::time::sleep(delay).await;
                        
                        // Exponential backoff with jitter
                        delay = std::cmp::min(
                            delay * 2 + Duration::from_millis(fastrand::u64(0..100)),
                            Duration::from_secs(30)
                        );
                    } else {
                        error!("AWS operation failed with non-recoverable error: {}", err);
                        return Err(err);
                    }
                }
            }
        }
    }
    
    /// Convert AWS SDK errors to our error types with proper categorization
    fn convert_sdk_error<E, R>(&self, operation: &str, error: aws_smithy_runtime_api::client::result::SdkError<E, R>) -> AwsError
    where
        E: std::error::Error + Send + Sync + 'static,
        R: std::fmt::Debug + Send + Sync + 'static,
    {
        let error_msg = error.to_string();
        
        // Check for specific error types
        if error_msg.contains("UnauthorizedOperation") || error_msg.contains("AccessDenied") {
            AwsError::PermissionDenied {
                operation: operation.to_string(),
                details: error_msg,
            }
        } else if error_msg.contains("Throttling") || error_msg.contains("RequestLimitExceeded") {
            // Extract retry-after if available, otherwise use default
            let retry_after = self.extract_retry_after(&error_msg).unwrap_or(60);
            AwsError::RateLimitExceeded {
                operation: operation.to_string(),
                retry_after_seconds: retry_after,
            }
        } else if error_msg.contains("ServiceUnavailable") || error_msg.contains("InternalError") {
            AwsError::ServiceUnavailable(format!("{}: {}", operation, error_msg))
        } else if error_msg.contains("InvalidRegion") {
            AwsError::InvalidRegion(error_msg)
        } else {
            AwsError::ApiCall {
                operation: operation.to_string(),
                reason: error_msg,
            }
        }
    }
    
    /// Extract retry-after seconds from error message
    fn extract_retry_after(&self, error_msg: &str) -> Option<u64> {
        // Look for patterns like "retry after 60 seconds"
        if let Some(start) = error_msg.find("retry after") {
            let substr = &error_msg[start + 11..];
            if let Some(end) = substr.find(" seconds") {
                let number_str = substr[..end].trim();
                return number_str.parse().ok();
            }
        }
        None
    }
    
    /// Handle missing tags gracefully with detailed error information
    pub fn handle_missing_tag_error(&self, tag_key: &str, resource_type: &str, resource_id: &str) -> AwsError {
        let details = format!(
            "Required tag '{}' not found on {} '{}'. Please ensure the resource is properly tagged.",
            tag_key, resource_type, resource_id
        );
        
        AwsError::ApiCall {
            operation: "tag_validation".to_string(),
            reason: details,
        }
    }
    
    /// Create cleanup procedures for partial failures
    pub async fn cleanup_partial_failure(&self, volume_id: &str, instance_id: &str) -> Result<(), AwsError> {
        warn!("Initiating cleanup for partial failure - volume: {}, instance: {}", volume_id, instance_id);
        
        // Try to detach volume if it was attached but mounting failed
        match self.retry_aws_operation(|| async {
            self.ec2_client
                .detach_volume()
                .volume_id(volume_id)
                .instance_id(instance_id)
                .send()
                .await
                .map_err(|e| self.convert_sdk_error("detach_volume", e))
        }).await {
            Ok(_) => {
                info!("Successfully detached volume {} during cleanup", volume_id);
            }
            Err(e) => {
                // Don't fail the cleanup if detachment fails - volume might not be attached
                warn!("Could not detach volume {} during cleanup (this may be expected): {}", volume_id, e);
            }
        }
        
        Ok(())
    }
}