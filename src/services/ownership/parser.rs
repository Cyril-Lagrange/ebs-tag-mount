//! Ownership tag parser
//!
//! Parses and validates ownership tag values from EBS volumes.
//! Supports both username:groupname and uid:gid formats.

use super::{Ownership, OwnershipFormat};
use thiserror::Error;

/// Errors that can occur during ownership tag parsing
#[derive(Debug, Error, PartialEq, Eq)]
pub enum OwnershipParseError {
    #[error("Invalid ownership format '{value}': {reason}. Expected 'user:group' or 'uid:gid'")]
    InvalidFormat { value: String, reason: String },
    
    #[error("Ownership tag '{value}' must contain exactly one colon separator")]
    MissingColon { value: String },
    
    #[error("Ownership tag '{value}' has empty {component} component")]
    EmptyComponent { value: String, component: String },
    
    #[error("Ownership tag '{value}' has mixed format in {component} component (cannot mix letters and numbers)")]
    MixedFormat { value: String, component: String },
    
    #[error("User '{username}' not found in system database")]
    UserNotFound { username: String },
    
    #[error("Group '{groupname}' not found in system database")]
    GroupNotFound { groupname: String },
    
    #[error("Invalid uid '{value}': must be 0-2147483647")]
    InvalidUid { value: String },
    
    #[error("Invalid gid '{value}': must be 0-2147483647")]
    InvalidGid { value: String },
}

/// Parser for ownership tags
pub struct OwnershipParser;

impl OwnershipParser {
    /// Parse ownership tag value into uid and gid
    ///
    /// # Arguments
    /// * `tag_value` - The ownership tag value (e.g., "www-data:www-data" or "1000:1000")
    ///
    /// # Returns
    /// * `Ok(Ownership)` - Successfully parsed ownership with uid and gid
    /// * `Err(OwnershipParseError)` - Parsing or validation error
    ///
    /// # Examples
    /// ```
    /// use ebs_auto_mount::services::ownership::OwnershipParser;
    ///
    /// // Parse username format
    /// let ownership = OwnershipParser::parse("root:root").unwrap();
    /// assert_eq!(ownership.uid, 0);
    /// assert_eq!(ownership.gid, 0);
    ///
    /// // Parse numeric format
    /// let ownership = OwnershipParser::parse("1000:1000").unwrap();
    /// assert_eq!(ownership.uid, 1000);
    /// assert_eq!(ownership.gid, 1000);
    /// ```
    pub fn parse(tag_value: &str) -> Result<Ownership, OwnershipParseError> {
        // Validate format first
        Self::validate_format(tag_value)?;
        
        // Split on colon
        let parts: Vec<&str> = tag_value.split(':').collect();
        let user_part = parts[0];
        let group_part = parts[1];
        
        // Detect format and parse accordingly
        let is_user_numeric = user_part.chars().all(|c| c.is_ascii_digit());
        let is_group_numeric = group_part.chars().all(|c| c.is_ascii_digit());
        
        match (is_user_numeric, is_group_numeric) {
            (true, true) => Self::parse_numeric(tag_value, user_part, group_part),
            (false, false) => Self::parse_username(tag_value, user_part, group_part),
            (true, false) => Err(OwnershipParseError::MixedFormat {
                value: tag_value.to_string(),
                component: "group".to_string(),
            }),
            (false, true) => Err(OwnershipParseError::MixedFormat {
                value: tag_value.to_string(),
                component: "user".to_string(),
            }),
        }
    }
    
    /// Validate tag format without resolving usernames
    ///
    /// # Arguments
    /// * `tag_value` - The ownership tag value to validate
    ///
    /// # Returns
    /// * `Ok(())` - Format is valid
    /// * `Err(OwnershipParseError)` - Format validation error
    pub fn validate_format(tag_value: &str) -> Result<(), OwnershipParseError> {
        // Check for exactly one colon
        let colon_count = tag_value.matches(':').count();
        if colon_count != 1 {
            return Err(OwnershipParseError::MissingColon {
                value: tag_value.to_string(),
            });
        }
        
        // Split and check for empty components
        let parts: Vec<&str> = tag_value.split(':').collect();
        if parts[0].is_empty() {
            return Err(OwnershipParseError::EmptyComponent {
                value: tag_value.to_string(),
                component: "user".to_string(),
            });
        }
        if parts[1].is_empty() {
            return Err(OwnershipParseError::EmptyComponent {
                value: tag_value.to_string(),
                component: "group".to_string(),
            });
        }
        
        Ok(())
    }
    
    /// Parse numeric format (uid:gid)
    fn parse_numeric(
        tag_value: &str,
        uid_str: &str,
        gid_str: &str,
    ) -> Result<Ownership, OwnershipParseError> {
        // Parse uid
        let uid: u32 = uid_str.parse().map_err(|_| OwnershipParseError::InvalidUid {
            value: uid_str.to_string(),
        })?;
        
        // Parse gid
        let gid: u32 = gid_str.parse().map_err(|_| OwnershipParseError::InvalidGid {
            value: gid_str.to_string(),
        })?;
        
        // Validate range (u32 max is 4294967295, but we limit to i32 max for compatibility)
        if uid > 2147483647 {
            return Err(OwnershipParseError::InvalidUid {
                value: uid_str.to_string(),
            });
        }
        if gid > 2147483647 {
            return Err(OwnershipParseError::InvalidGid {
                value: gid_str.to_string(),
            });
        }
        
        Ok(Ownership::new(
            uid,
            gid,
            OwnershipFormat::Numeric { uid, gid },
        ))
    }
    
    /// Parse username format (username:groupname)
    fn parse_username(
        tag_value: &str,
        username: &str,
        groupname: &str,
    ) -> Result<Ownership, OwnershipParseError> {
        // Validate username format (alphabetic, hyphens, underscores)
        if !Self::is_valid_name(username) {
            return Err(OwnershipParseError::InvalidFormat {
                value: tag_value.to_string(),
                reason: format!("user component '{}' contains invalid characters", username),
            });
        }
        
        // Validate groupname format
        if !Self::is_valid_name(groupname) {
            return Err(OwnershipParseError::InvalidFormat {
                value: tag_value.to_string(),
                reason: format!("group component '{}' contains invalid characters", groupname),
            });
        }
        
        // Resolve username to uid using nix crate
        use nix::unistd::User;
        let user = User::from_name(username)
            .map_err(|e| OwnershipParseError::InvalidFormat {
                value: tag_value.to_string(),
                reason: format!("failed to query user database: {}", e),
            })?
            .ok_or_else(|| OwnershipParseError::UserNotFound {
                username: username.to_string(),
            })?;
        let uid = user.uid.as_raw();
        
        // Resolve groupname to gid using nix crate
        use nix::unistd::Group;
        let group = Group::from_name(groupname)
            .map_err(|e| OwnershipParseError::InvalidFormat {
                value: tag_value.to_string(),
                reason: format!("failed to query group database: {}", e),
            })?
            .ok_or_else(|| OwnershipParseError::GroupNotFound {
                groupname: groupname.to_string(),
            })?;
        let gid = group.gid.as_raw();
        
        Ok(Ownership::new(
            uid,
            gid,
            OwnershipFormat::Username {
                user: username.to_string(),
                group: groupname.to_string(),
            },
        ))
    }
    
    /// Check if a name is valid (alphabetic, hyphens, underscores)
    fn is_valid_name(name: &str) -> bool {
        name.chars().all(|c| c.is_ascii_alphabetic() || c == '-' || c == '_')
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_validate_format_valid() {
        assert!(OwnershipParser::validate_format("user:group").is_ok());
        assert!(OwnershipParser::validate_format("1000:1000").is_ok());
    }
    
    #[test]
    fn test_validate_format_missing_colon() {
        let result = OwnershipParser::validate_format("usergroup");
        assert!(matches!(result, Err(OwnershipParseError::MissingColon { .. })));
    }
    
    #[test]
    fn test_validate_format_empty_user() {
        let result = OwnershipParser::validate_format(":group");
        assert!(matches!(result, Err(OwnershipParseError::EmptyComponent { .. })));
    }
    
    #[test]
    fn test_validate_format_empty_group() {
        let result = OwnershipParser::validate_format("user:");
        assert!(matches!(result, Err(OwnershipParseError::EmptyComponent { .. })));
    }
    
    #[test]
    fn test_parse_numeric_valid() {
        let ownership = OwnershipParser::parse("1000:1000").unwrap();
        assert_eq!(ownership.uid, 1000);
        assert_eq!(ownership.gid, 1000);
        assert!(matches!(ownership.format, OwnershipFormat::Numeric { .. }));
    }
    
    #[test]
    fn test_parse_numeric_zero() {
        let ownership = OwnershipParser::parse("0:0").unwrap();
        assert_eq!(ownership.uid, 0);
        assert_eq!(ownership.gid, 0);
    }
    
    #[test]
    fn test_parse_numeric_max_valid() {
        let ownership = OwnershipParser::parse("2147483647:2147483647").unwrap();
        assert_eq!(ownership.uid, 2147483647);
        assert_eq!(ownership.gid, 2147483647);
    }
    
    #[test]
    fn test_parse_numeric_out_of_range() {
        let result = OwnershipParser::parse("2147483648:1000");
        assert!(matches!(result, Err(OwnershipParseError::InvalidUid { .. })));
        
        let result = OwnershipParser::parse("1000:2147483648");
        assert!(matches!(result, Err(OwnershipParseError::InvalidGid { .. })));
    }
    
    #[test]
    fn test_parse_username_root() {
        // This test requires root user to exist on the system
        let result = OwnershipParser::parse("root:root");
        assert!(result.is_ok());
        if let Ok(ownership) = result {
            assert_eq!(ownership.uid, 0);
            assert_eq!(ownership.gid, 0);
            assert!(matches!(ownership.format, OwnershipFormat::Username { .. }));
        }
    }
    
    #[test]
    fn test_parse_mixed_format() {
        let result = OwnershipParser::parse("1000:group");
        assert!(matches!(result, Err(OwnershipParseError::MixedFormat { .. })));
        
        let result = OwnershipParser::parse("user:1000");
        assert!(matches!(result, Err(OwnershipParseError::MixedFormat { .. })));
    }
}
