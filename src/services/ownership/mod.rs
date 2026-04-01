//! Ownership module for EBS mount point ownership management
//!
//! This module provides functionality to parse and apply ownership tags from EBS volumes
//! to mount points. It supports both username:groupname and uid:gid formats.

mod parser;
mod applicator;

pub use parser::{OwnershipParser, OwnershipParseError};
pub use applicator::{OwnershipApplicator, OwnershipApplyError};

use serde::{Deserialize, Serialize};

/// Represents parsed ownership information with uid and gid
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Ownership {
    /// User ID
    pub uid: u32,
    /// Group ID
    pub gid: u32,
    /// Original format of the ownership specification
    pub format: OwnershipFormat,
}

impl Ownership {
    /// Create a new Ownership instance
    pub fn new(uid: u32, gid: u32, format: OwnershipFormat) -> Self {
        Self { uid, gid, format }
    }
}

/// Format of the ownership specification
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum OwnershipFormat {
    /// Username and groupname format (e.g., "www-data:www-data")
    Username { user: String, group: String },
    /// Numeric uid and gid format (e.g., "1000:1000")
    Numeric { uid: u32, gid: u32 },
}
