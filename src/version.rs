use anyhow::{anyhow, Result};

/// Extracts the version string from Cargo.toml content by finding a line matching `version = "X.Y.Z"`.
pub fn parse_version(cargo_toml_content: &str) -> Result<String> {
    for line in cargo_toml_content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("version") {
            if let Some(rest) = trimmed.strip_prefix("version") {
                let rest = rest.trim();
                if let Some(rest) = rest.strip_prefix('=') {
                    let rest = rest.trim();
                    if let Some(rest) = rest.strip_prefix('"') {
                        if let Some(version) = rest.strip_suffix('"') {
                            return Ok(version.to_string());
                        }
                    }
                }
            }
        }
    }
    Err(anyhow!("No version field found in Cargo.toml content"))
}

/// Validates the version matches `^[0-9]+\.[0-9]+\.[0-9]+$` semver format
/// and returns the (major, minor, patch) components. Returns error if invalid.
pub fn validate_version(version: &str) -> Result<(u32, u32, u32)> {
    let parts: Vec<&str> = version.split('.').collect();
    if parts.len() != 3 {
        return Err(anyhow!("Invalid version format: '{}'. Expected MAJOR.MINOR.PATCH", version));
    }

    let major = parts[0]
        .parse::<u32>()
        .map_err(|_| anyhow!("Invalid version format: '{}'. MAJOR is not a valid number", version))?;
    let minor = parts[1]
        .parse::<u32>()
        .map_err(|_| anyhow!("Invalid version format: '{}'. MINOR is not a valid number", version))?;
    let patch = parts[2]
        .parse::<u32>()
        .map_err(|_| anyhow!("Invalid version format: '{}'. PATCH is not a valid number", version))?;

    // Ensure each part is purely numeric (no leading signs, spaces, etc.)
    for part in &parts {
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
            return Err(anyhow!("Invalid version format: '{}'. Each component must be numeric", version));
        }
    }

    Ok((major, minor, patch))
}

/// Returns `"{major}.{minor}.{patch+1}"`.
pub fn increment_patch(major: u32, minor: u32, patch: u32) -> String {
    format!("{}.{}.{}", major, minor, patch + 1)
}

/// Replaces the `version = "old"` line with `version = "new"` in the content.
pub fn update_version_in_cargo_toml(content: &str, old_version: &str, new_version: &str) -> Result<String> {
    let old_line = format!("version = \"{}\"", old_version);
    let new_line = format!("version = \"{}\"", new_version);

    if !content.contains(&old_line) {
        return Err(anyhow!(
            "Could not find version line '{}' in Cargo.toml content",
            old_line
        ));
    }

    Ok(content.replacen(&old_line, &new_line, 1))
}

/// Returns `"ci: bump version to {version} [skip ci]"`.
pub fn format_commit_message(version: &str) -> String {
    format!("ci: bump version to {} [skip ci]", version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_version_basic() {
        let content = "[package]\nname = \"my-crate\"\nversion = \"1.2.3\"\nedition = \"2021\"\n";
        assert_eq!(parse_version(content).unwrap(), "1.2.3");
    }

    #[test]
    fn test_parse_version_missing() {
        let content = "[package]\nname = \"my-crate\"\n";
        assert!(parse_version(content).is_err());
    }

    #[test]
    fn test_validate_version_valid() {
        assert_eq!(validate_version("1.2.3").unwrap(), (1, 2, 3));
        assert_eq!(validate_version("0.0.0").unwrap(), (0, 0, 0));
        assert_eq!(validate_version("100.200.300").unwrap(), (100, 200, 300));
    }

    #[test]
    fn test_validate_version_invalid() {
        assert!(validate_version("1.2").is_err());
        assert!(validate_version("1.2.3.4").is_err());
        assert!(validate_version("abc").is_err());
        assert!(validate_version("1.2.x").is_err());
        assert!(validate_version("").is_err());
        assert!(validate_version("1..3").is_err());
    }

    #[test]
    fn test_increment_patch() {
        assert_eq!(increment_patch(1, 2, 3), "1.2.4");
        assert_eq!(increment_patch(0, 0, 0), "0.0.1");
    }

    #[test]
    fn test_update_version_in_cargo_toml() {
        let content = "[package]\nname = \"my-crate\"\nversion = \"1.0.0\"\nedition = \"2021\"\n";
        let result = update_version_in_cargo_toml(content, "1.0.0", "1.0.1").unwrap();
        assert!(result.contains("version = \"1.0.1\""));
        assert!(!result.contains("version = \"1.0.0\""));
    }

    #[test]
    fn test_update_version_not_found() {
        let content = "[package]\nname = \"my-crate\"\n";
        assert!(update_version_in_cargo_toml(content, "1.0.0", "1.0.1").is_err());
    }

    #[test]
    fn test_format_commit_message() {
        assert_eq!(
            format_commit_message("1.0.1"),
            "ci: bump version to 1.0.1 [skip ci]"
        );
    }
}
