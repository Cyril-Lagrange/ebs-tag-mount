//! CLI argument parsing for the EBS Auto-Mount system

use clap::{Arg, ArgAction, Command};
use crate::models::CliArgs;

/// Build the CLI command structure
pub fn build_cli() -> Command {
    Command::new("ebs-auto-mount")
        .version(env!("CARGO_PKG_VERSION"))
        .author("EBS Auto-Mount System")
        .about("Automatically discover, attach, format, and mount EBS volumes to EC2 instances")
        .arg(
            Arg::new("server-tag-key")
                .long("server-tag-key")
                .value_name("TAG_KEY")
                .help("Tag key used to match EC2 instances with EBS volumes (env: EBS_AUTO_MOUNT_SERVER_TAG_KEY)")
        )
        .arg(
            Arg::new("mount-path-tag-key")
                .long("mount-path-tag-key")
                .value_name("TAG_KEY")
                .help("Tag key on EBS volumes that specifies the mount path (env: EBS_AUTO_MOUNT_PATH_TAG_KEY)")
        )
        .arg(
            Arg::new("filesystem-type")
                .long("filesystem-type")
                .value_name("TYPE")
                .help("Filesystem type to use when formatting volumes (env: EBS_AUTO_MOUNT_FILESYSTEM_TYPE)")
                .value_parser(["xfs", "ext4", "ext3"])
        )
        .arg(
            Arg::new("attachment-timeout")
                .long("attachment-timeout")
                .value_name("SECONDS")
                .help("Maximum time to wait for volume attachment completion (env: EBS_AUTO_MOUNT_ATTACHMENT_TIMEOUT)")
                .value_parser(clap::value_parser!(u64))
        )
        .arg(
            Arg::new("auto-format")
                .long("auto-format")
                .help("Automatically format volumes that don't have a filesystem (env: EBS_AUTO_MOUNT_AUTO_FORMAT)")
                .action(ArgAction::SetTrue)
        )
        .arg(
            Arg::new("no-auto-format")
                .long("no-auto-format")
                .help("Don't automatically format volumes")
                .action(ArgAction::SetTrue)
                .conflicts_with("auto-format")
        )
        .arg(
            Arg::new("create-mount-dirs")
                .long("create-mount-dirs")
                .help("Create mount directories if they don't exist (env: EBS_AUTO_MOUNT_CREATE_DIRS)")
                .action(ArgAction::SetTrue)
        )
        .arg(
            Arg::new("no-create-mount-dirs")
                .long("no-create-mount-dirs")
                .help("Don't create mount directories")
                .action(ArgAction::SetTrue)
                .conflicts_with("create-mount-dirs")
        )
        .arg(
            Arg::new("log-level")
                .long("log-level")
                .short('v')
                .value_name("LEVEL")
                .help("Set the logging level (env: EBS_AUTO_MOUNT_LOG_LEVEL)")
                .value_parser(["error", "warn", "info", "debug", "trace"])
        )
        .arg(
            Arg::new("dry-run")
                .long("dry-run")
                .short('n')
                .help("Show what would be done without making actual changes (env: EBS_AUTO_MOUNT_DRY_RUN)")
                .action(ArgAction::SetTrue)
        )
        .arg(
            Arg::new("config-file")
                .long("config")
                .short('c')
                .value_name("FILE")
                .help("Path to configuration file")
        )
}

/// Parse CLI arguments into CliArgs structure
pub fn parse_args() -> CliArgs {
    let matches = build_cli().get_matches();
    
    CliArgs {
        server_tag_key: matches.get_one::<String>("server-tag-key").cloned(),
        mount_path_tag_key: matches.get_one::<String>("mount-path-tag-key").cloned(),
        filesystem_type: matches.get_one::<String>("filesystem-type").cloned(),
        attachment_timeout: matches.get_one::<u64>("attachment-timeout").copied(),
        auto_format: if matches.get_flag("auto-format") {
            Some(true)
        } else if matches.get_flag("no-auto-format") {
            Some(false)
        } else {
            None
        },
        create_mount_dirs: if matches.get_flag("create-mount-dirs") {
            Some(true)
        } else if matches.get_flag("no-create-mount-dirs") {
            Some(false)
        } else {
            None
        },
        log_level: matches.get_one::<String>("log-level").cloned(),
        dry_run: matches.get_flag("dry-run"),
    }
}

/// Parse CLI arguments from provided arguments (useful for testing)
pub fn parse_args_from<I, T>(args: I) -> CliArgs 
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    let matches = build_cli().try_get_matches_from(args).unwrap_or_else(|e| {
        e.exit();
    });
    
    CliArgs {
        server_tag_key: matches.get_one::<String>("server-tag-key").cloned(),
        mount_path_tag_key: matches.get_one::<String>("mount-path-tag-key").cloned(),
        filesystem_type: matches.get_one::<String>("filesystem-type").cloned(),
        attachment_timeout: matches.get_one::<u64>("attachment-timeout").copied(),
        auto_format: if matches.get_flag("auto-format") {
            Some(true)
        } else if matches.get_flag("no-auto-format") {
            Some(false)
        } else {
            None
        },
        create_mount_dirs: if matches.get_flag("create-mount-dirs") {
            Some(true)
        } else if matches.get_flag("no-create-mount-dirs") {
            Some(false)
        } else {
            None
        },
        log_level: matches.get_one::<String>("log-level").cloned(),
        dry_run: matches.get_flag("dry-run"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cli_parsing_defaults() {
        let args = parse_args_from(vec!["ebs-auto-mount"]);
        assert!(args.server_tag_key.is_none());
        assert!(args.mount_path_tag_key.is_none());
        assert!(!args.dry_run);
    }

    #[test]
    fn test_cli_parsing_with_args() {
        let args = parse_args_from(vec![
            "ebs-auto-mount",
            "--server-tag-key", "MY-SERVER-TAG",
            "--filesystem-type", "ext4",
            "--dry-run",
        ]);
        
        assert_eq!(args.server_tag_key, Some("MY-SERVER-TAG".to_string()));
        assert_eq!(args.filesystem_type, Some("ext4".to_string()));
        assert!(args.dry_run);
    }

    #[test]
    fn test_cli_auto_format_flags() {
        let args = parse_args_from(vec!["ebs-auto-mount", "--auto-format"]);
        assert_eq!(args.auto_format, Some(true));
        
        let args = parse_args_from(vec!["ebs-auto-mount", "--no-auto-format"]);
        assert_eq!(args.auto_format, Some(false));
    }
}