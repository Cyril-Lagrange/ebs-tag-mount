//! Service modules for the EBS Auto-Mount system

pub mod aws_client;
pub mod metadata;
pub mod discovery;
pub mod attachment;
pub mod filesystem;
pub mod mount;
pub mod ownership;

// Re-export commonly used services
pub use aws_client::AwsClientManager;
pub use metadata::MetadataService;
pub use discovery::DiscoveryService;
pub use attachment::AttachmentService;
pub use filesystem::FilesystemService;
pub use mount::MountService;