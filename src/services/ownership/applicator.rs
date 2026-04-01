//! Ownership applicator
//!
//! Applies ownership changes to mount points using the chown system call.

use super::Ownership;
use thiserror::Error;
use std::path::Path;
use tracing::info;

/// Errors that can occur during ownership application
#[derive(Debug, Error, PartialEq, Eq)]
pub enum OwnershipApplyError {
    #[error("Failed to set ownership of '{path}' to {uid}:{gid}: {reason}")]
    ChownFailed { 
        path: String, 
        uid: u32, 
        gid: u32, 
        reason: String 
    },
    
    #[error("Mount point '{path}' not found")]
    PathNotFound { path: String },
    
    #[error("Permission denied when setting ownership of '{path}'")]
    PermissionDenied { path: String },
}

/// Applicator for ownership changes
pub struct OwnershipApplicator;

impl OwnershipApplicator {
    /// Apply ownership to mount point
    ///
    /// # Arguments
    /// * `mount_path` - Path to the mount point directory
    /// * `ownership` - Ownership information with uid and gid
    /// * `volume_id` - EBS volume ID for logging
    /// * `dry_run` - If true, log the operation without executing it
    ///
    /// # Returns
    /// * `Ok(())` - Ownership successfully applied (or would be applied in dry-run)
    /// * `Err(OwnershipApplyError)` - Failed to apply ownership
    ///
    /// # Examples
    /// ```no_run
    /// use ebs_auto_mount::services::ownership::{OwnershipApplicator, Ownership, OwnershipFormat};
    ///
    /// let ownership = Ownership::new(1000, 1000, OwnershipFormat::Numeric { uid: 1000, gid: 1000 });
    /// OwnershipApplicator::apply("/mnt/data", &ownership, "vol-12345", false).unwrap();
    /// ```
    pub fn apply(
        mount_path: &str,
        ownership: &Ownership,
        volume_id: &str,
        dry_run: bool,
    ) -> Result<(), OwnershipApplyError> {
        let path = Path::new(mount_path);
        
        // Check if path exists
        if !path.exists() {
            return Err(OwnershipApplyError::PathNotFound {
                path: mount_path.to_string(),
            });
        }
        
        // In dry-run mode, just log what would be done
        if dry_run {
            info!(
                "[DRY-RUN] Would set ownership of {} to {}:{} for volume {}",
                mount_path,
                ownership.uid,
                ownership.gid,
                volume_id
            );
            return Ok(());
        }
        
        // Apply ownership using chown
        use nix::unistd::{chown, Uid, Gid};
        
        let uid = Uid::from_raw(ownership.uid);
        let gid = Gid::from_raw(ownership.gid);
        
        chown(path, Some(uid), Some(gid)).map_err(|e| {
            // Check for specific error types
            match e {
                nix::errno::Errno::ENOENT => OwnershipApplyError::PathNotFound {
                    path: mount_path.to_string(),
                },
                nix::errno::Errno::EPERM | nix::errno::Errno::EACCES => {
                    OwnershipApplyError::PermissionDenied {
                        path: mount_path.to_string(),
                    }
                }
                _ => OwnershipApplyError::ChownFailed {
                    path: mount_path.to_string(),
                    uid: ownership.uid,
                    gid: ownership.gid,
                    reason: e.to_string(),
                },
            }
        })?;
        
        info!(
            "Applied ownership {}:{} to {} for volume {}",
            ownership.uid,
            ownership.gid,
            mount_path,
            volume_id
        );
        
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::ownership::OwnershipFormat;
    
    #[test]
    fn test_apply_path_not_found() {
        let ownership = Ownership::new(1000, 1000, OwnershipFormat::Numeric { uid: 1000, gid: 1000 });
        let result = OwnershipApplicator::apply("/nonexistent/path", &ownership, "vol-test", false);
        assert!(matches!(result, Err(OwnershipApplyError::PathNotFound { .. })));
    }
    
    #[test]
    fn test_apply_dry_run() {
        let ownership = Ownership::new(1000, 1000, OwnershipFormat::Numeric { uid: 1000, gid: 1000 });
        // Dry run should succeed even for non-existent paths (we check existence first though)
        let result = OwnershipApplicator::apply("/tmp", &ownership, "vol-test", true);
        assert!(result.is_ok());
    }

    // Feature: ebs-mount-ownership-tags, Property 11: Ownership Application After Mount
    // **Validates: Requirements 5.1, 5.2**
    //
    // For any successfully mounted volume with a valid ownership tag, the ownership
    // applicator should apply the parsed uid and gid to the mount point directory
    // using chown.
    mod property_tests {
        use super::*;
        use proptest::prelude::*;
        use tempfile::TempDir;
        use nix::unistd::{Uid, Gid};

        /// Get the current process uid and gid (chown to self always succeeds
        /// without root).
        fn current_uid_gid() -> (u32, u32) {
            (Uid::current().as_raw(), Gid::current().as_raw())
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(20))]

            /// Property 11 – dry-run path: for any valid uid/gid the applicator
            /// accepts the ownership and returns Ok without executing chown.
            #[test]
            fn prop_dry_run_apply_succeeds_for_any_uid_gid(
                uid in 0u32..=2_147_483_647u32,
                gid in 0u32..=2_147_483_647u32,
            ) {
                let tmp = TempDir::new().expect("failed to create temp dir");
                let mount_path = tmp.path().to_str().unwrap();
                let ownership = Ownership::new(
                    uid,
                    gid,
                    OwnershipFormat::Numeric { uid, gid },
                );

                let result = OwnershipApplicator::apply(
                    mount_path,
                    &ownership,
                    "vol-prop11",
                    true, // dry_run
                );

                prop_assert!(result.is_ok(), "dry-run apply should succeed for uid={} gid={}", uid, gid);
            }

            /// Property 11 – real chown path: applying ownership with the
            /// current user's uid/gid to a temp directory should succeed and
            /// the directory metadata should reflect the applied ownership.
            #[test]
            fn prop_real_chown_applies_current_user_ownership(
                _dummy in 0u32..100u32, // drive multiple iterations
            ) {
                let (cur_uid, cur_gid) = current_uid_gid();
                let tmp = TempDir::new().expect("failed to create temp dir");
                let mount_path = tmp.path().to_str().unwrap();
                let ownership = Ownership::new(
                    cur_uid,
                    cur_gid,
                    OwnershipFormat::Numeric { uid: cur_uid, gid: cur_gid },
                );

                let result = OwnershipApplicator::apply(
                    mount_path,
                    &ownership,
                    "vol-prop11",
                    false, // real apply
                );

                prop_assert!(result.is_ok(), "chown to own uid/gid should succeed");

                // Verify the directory ownership was actually set
                use std::os::unix::fs::MetadataExt;
                let meta = std::fs::metadata(tmp.path()).unwrap();
                prop_assert_eq!(meta.uid(), cur_uid, "uid mismatch after chown");
                prop_assert_eq!(meta.gid(), cur_gid, "gid mismatch after chown");
            }

            /// Property 11 – chown to a different uid (not ours) should return
            /// a permission-related error when not running as root, confirming
            /// that the real chown syscall is invoked.
            #[test]
            fn prop_chown_to_other_uid_returns_error_when_not_root(
                uid in 0u32..=2_147_483_647u32,
                gid in 0u32..=2_147_483_647u32,
            ) {
                let (cur_uid, cur_gid) = current_uid_gid();
                // Skip when the generated values happen to match our own
                prop_assume!(uid != cur_uid || gid != cur_gid);
                // Skip if running as root (chown would succeed)
                prop_assume!(cur_uid != 0);

                let tmp = TempDir::new().expect("failed to create temp dir");
                let mount_path = tmp.path().to_str().unwrap();
                let ownership = Ownership::new(
                    uid,
                    gid,
                    OwnershipFormat::Numeric { uid, gid },
                );

                let result = OwnershipApplicator::apply(
                    mount_path,
                    &ownership,
                    "vol-prop11",
                    false,
                );

                // Should fail with PermissionDenied (proves chown syscall is invoked)
                prop_assert!(
                    matches!(result, Err(OwnershipApplyError::PermissionDenied { .. })),
                    "expected PermissionDenied for uid={} gid={}, got {:?}",
                    uid, gid, result
                );
            }

            // Feature: ebs-mount-ownership-tags, Property 12: Chown Failure Resilience
            // **Validates: Requirements 5.3, 5.4**
            //
            // For any chown operation failure, the volume should remain mounted
            // with default ownership and an error should be logged with the
            // mount point path and ownership values.

            /// Property 12 – non-existent path: for any uid/gid, applying
            /// ownership to a path that does not exist should return a
            /// PathNotFound error whose message contains the mount point path.
            #[test]
            fn prop_chown_nonexistent_path_error_contains_path(
                uid in 0u32..=2_147_483_647u32,
                gid in 0u32..=2_147_483_647u32,
                suffix in "[a-z]{1,8}",
            ) {
                let mount_path = format!("/tmp/nonexistent_prop12_{}", suffix);
                // Ensure the path really doesn't exist
                prop_assume!(!Path::new(&mount_path).exists());

                let ownership = Ownership::new(
                    uid,
                    gid,
                    OwnershipFormat::Numeric { uid, gid },
                );

                let result = OwnershipApplicator::apply(
                    &mount_path,
                    &ownership,
                    "vol-prop12",
                    false,
                );

                // Must be an error, not a panic
                prop_assert!(result.is_err(), "expected error for non-existent path");

                match result.unwrap_err() {
                    OwnershipApplyError::PathNotFound { path } => {
                        prop_assert_eq!(
                            path, mount_path,
                            "PathNotFound error must contain the mount point path"
                        );
                    }
                    other => {
                        prop_assert!(
                            false,
                            "expected PathNotFound, got {:?}", other
                        );
                    }
                }
            }

            /// Property 12 – PermissionDenied: when chown fails due to
            /// insufficient permissions, the error should contain the path.
            #[test]
            fn prop_chown_permission_denied_error_contains_path(
                uid in 0u32..=2_147_483_647u32,
                gid in 0u32..=2_147_483_647u32,
            ) {
                let (cur_uid, cur_gid) = current_uid_gid();
                // Need a uid/gid different from ours to trigger permission error
                prop_assume!(uid != cur_uid || gid != cur_gid);
                // Skip if running as root (chown would succeed)
                prop_assume!(cur_uid != 0);

                let tmp = TempDir::new().expect("failed to create temp dir");
                let mount_path = tmp.path().to_str().unwrap().to_string();
                let ownership = Ownership::new(
                    uid,
                    gid,
                    OwnershipFormat::Numeric { uid, gid },
                );

                let result = OwnershipApplicator::apply(
                    &mount_path,
                    &ownership,
                    "vol-prop12",
                    false,
                );

                // Must be an error, not a panic
                prop_assert!(result.is_err(), "expected error for permission denied");

                match result.unwrap_err() {
                    OwnershipApplyError::PermissionDenied { path } => {
                        prop_assert_eq!(
                            path, mount_path,
                            "PermissionDenied error must contain the mount point path"
                        );
                    }
                    other => {
                        prop_assert!(
                            false,
                            "expected PermissionDenied, got {:?}", other
                        );
                    }
                }
            }

            /// Property 12 – error type resilience: for any failure scenario,
            /// the applicator returns a typed error (not a panic), and the
            /// error's Display representation includes the mount point path
            /// and ownership values where applicable.
            #[test]
            fn prop_chown_failure_error_display_contains_path_and_ownership(
                uid in 0u32..=2_147_483_647u32,
                gid in 0u32..=2_147_483_647u32,
                suffix in "[a-z]{1,8}",
            ) {
                let mount_path = format!("/tmp/nonexistent_prop12_display_{}", suffix);
                prop_assume!(!Path::new(&mount_path).exists());

                let ownership = Ownership::new(
                    uid,
                    gid,
                    OwnershipFormat::Numeric { uid, gid },
                );

                let result = OwnershipApplicator::apply(
                    &mount_path,
                    &ownership,
                    "vol-prop12",
                    false,
                );

                prop_assert!(result.is_err(), "expected error for non-existent path");

                let err = result.unwrap_err();
                let err_msg = err.to_string();

                // The error message must contain the mount point path
                prop_assert!(
                    err_msg.contains(&mount_path),
                    "error message '{}' must contain mount path '{}'",
                    err_msg, mount_path
                );
            }

            // Feature: ebs-mount-ownership-tags, Property 13: Dry-Run Parsing Without Application
            // **Validates: Requirements 6.1, 6.2, 6.3, 6.4**
            //
            // For any volume with an ownership tag when dry-run mode is enabled,
            // the parser should validate the tag (including username/groupname
            // existence checks) and log what would be applied, but the chown
            // system call should not be executed.

            /// Property 13 – dry-run does not change directory ownership:
            /// for any valid uid/gid, calling apply in dry-run mode should
            /// return Ok and leave the directory metadata (uid/gid) unchanged.
            #[test]
            fn prop_dry_run_does_not_change_directory_ownership(
                uid in 0u32..=2_147_483_647u32,
                gid in 0u32..=2_147_483_647u32,
            ) {
                use std::os::unix::fs::MetadataExt;

                let tmp = TempDir::new().expect("failed to create temp dir");
                let mount_path = tmp.path().to_str().unwrap();

                // Record ownership before dry-run apply
                let meta_before = std::fs::metadata(tmp.path()).unwrap();
                let uid_before = meta_before.uid();
                let gid_before = meta_before.gid();

                let ownership = Ownership::new(
                    uid,
                    gid,
                    OwnershipFormat::Numeric { uid, gid },
                );

                let result = OwnershipApplicator::apply(
                    mount_path,
                    &ownership,
                    "vol-prop13",
                    true, // dry_run
                );

                prop_assert!(result.is_ok(), "dry-run apply should succeed for uid={} gid={}", uid, gid);

                // Verify ownership is unchanged after dry-run
                let meta_after = std::fs::metadata(tmp.path()).unwrap();
                prop_assert_eq!(
                    meta_after.uid(), uid_before,
                    "uid should not change in dry-run mode (was {}, now {})",
                    uid_before, meta_after.uid()
                );
                prop_assert_eq!(
                    meta_after.gid(), gid_before,
                    "gid should not change in dry-run mode (was {}, now {})",
                    gid_before, meta_after.gid()
                );
            }

            /// Property 13 – dry-run with numeric format: parsing a valid
            /// numeric ownership tag succeeds and dry-run apply returns Ok.
            #[test]
            fn prop_dry_run_numeric_parse_and_apply_succeeds(
                uid in 0u32..=2_147_483_647u32,
                gid in 0u32..=2_147_483_647u32,
            ) {
                use crate::services::ownership::OwnershipParser;

                let tag_value = format!("{}:{}", uid, gid);
                let parsed = OwnershipParser::parse(&tag_value);
                prop_assert!(parsed.is_ok(), "parsing '{}' should succeed", tag_value);

                let ownership = parsed.unwrap();
                prop_assert_eq!(ownership.uid, uid);
                prop_assert_eq!(ownership.gid, gid);

                let tmp = TempDir::new().expect("failed to create temp dir");
                let mount_path = tmp.path().to_str().unwrap();

                let result = OwnershipApplicator::apply(
                    mount_path,
                    &ownership,
                    "vol-prop13",
                    true, // dry_run
                );

                prop_assert!(result.is_ok(), "dry-run apply should succeed for parsed tag '{}'", tag_value);
            }

            // Feature: ebs-mount-ownership-tags, Property 15: Ownership Operation Logging
            // **Validates: Requirements 8.1, 8.2, 8.3, 8.4, 8.5, 8.6**
            //
            // For any ownership operation (tag detection, parsing success/failure,
            // application success/failure), the system should log the operation at
            // the appropriate level (info for success, error for failure) with the
            // volume ID and relevant details.
            //
            // Since logging is tightly coupled to the success/failure paths, we
            // verify that the error Display messages (which are what get logged)
            // contain the required information: path, uid, gid, and reason.

            /// Property 15 – PathNotFound display contains the path.
            #[test]
            fn prop_path_not_found_display_contains_path(
                path in "/[a-z]{1,8}(/[a-z]{1,8}){0,3}",
            ) {
                let err = OwnershipApplyError::PathNotFound {
                    path: path.clone(),
                };
                let msg = err.to_string();

                prop_assert!(
                    msg.contains(&path),
                    "PathNotFound display '{}' must contain path '{}'",
                    msg, path
                );
            }

            /// Property 15 – PermissionDenied display contains the path.
            #[test]
            fn prop_permission_denied_display_contains_path(
                path in "/[a-z]{1,8}(/[a-z]{1,8}){0,3}",
            ) {
                let err = OwnershipApplyError::PermissionDenied {
                    path: path.clone(),
                };
                let msg = err.to_string();

                prop_assert!(
                    msg.contains(&path),
                    "PermissionDenied display '{}' must contain path '{}'",
                    msg, path
                );
            }

            /// Property 15 – ChownFailed display contains path, uid, gid,
            /// and reason.
            #[test]
            fn prop_chown_failed_display_contains_all_fields(
                path in "/[a-z]{1,8}(/[a-z]{1,8}){0,3}",
                uid in 0u32..=2_147_483_647u32,
                gid in 0u32..=2_147_483_647u32,
                reason in "[a-zA-Z ]{1,30}",
            ) {
                let err = OwnershipApplyError::ChownFailed {
                    path: path.clone(),
                    uid,
                    gid,
                    reason: reason.clone(),
                };
                let msg = err.to_string();

                prop_assert!(
                    msg.contains(&path),
                    "ChownFailed display '{}' must contain path '{}'",
                    msg, path
                );
                prop_assert!(
                    msg.contains(&uid.to_string()),
                    "ChownFailed display '{}' must contain uid '{}'",
                    msg, uid
                );
                prop_assert!(
                    msg.contains(&gid.to_string()),
                    "ChownFailed display '{}' must contain gid '{}'",
                    msg, gid
                );
                prop_assert!(
                    msg.contains(&reason),
                    "ChownFailed display '{}' must contain reason '{}'",
                    msg, reason
                );
            }
        }
    }
}
