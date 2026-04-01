# Design Document: EBS Mount Ownership Tags

## Overview

This design extends the EBS auto-mount system to support configurable ownership of mount points through EBS volume tags. The feature enables operators to specify user and group ownership via tags, supporting both human-readable username:groupname format and numeric uid:gid format.

The implementation adds two new components to the existing architecture:
- **Ownership Parser**: Validates and parses ownership tag values into uid/gid pairs
- **Ownership Applicator**: Applies parsed ownership to mounted directories

The design maintains backward compatibility by making ownership tags optional. Volumes without ownership tags continue to use default system ownership (typically root:root).

### Key Design Decisions

1. **Tag-based configuration**: Ownership is specified via EBS volume tags rather than configuration files, maintaining consistency with the existing tag-based architecture
2. **Dual format support**: Both username:groupname and uid:gid formats are supported to accommodate different operational workflows
3. **Fail-safe approach**: Ownership application failures do not prevent mounting; volumes remain mounted with default ownership
4. **Dry-run validation**: Ownership parsing and validation occur in dry-run mode without applying changes

## Architecture

### Component Integration

The ownership feature integrates into the existing processing pipeline at the mount stage:

```mermaid
graph TD
    A[Discovery Service] -->|Volume Candidates| B[Attachment Service]
    B -->|Attached Volume| C[Filesystem Service]
    C -->|Formatted Volume| D[Mount Service]
    D -->|Mounted Volume| E[Ownership Parser]
    E -->|Parsed Ownership| F[Ownership Applicator]
    F -->|Ownership Applied| G[Processing Complete]
    
    H[Config] -->|Tag Key| E
    I[EBS Tags] -->|Ownership Tag| E
```

### Data Flow

1. **Tag Reading**: Discovery service reads ownership tag during volume discovery
2. **Tag Parsing**: Ownership parser validates and converts tag value to uid/gid
3. **Ownership Application**: After successful mount, ownership applicator sets mount point ownership
4. **Error Handling**: Parsing errors prevent mounting; application errors log warnings but preserve mount

### Module Structure

New modules will be added to the services directory:

```
src/services/
├── ownership/
│   ├── mod.rs           # Module exports
│   ├── parser.rs        # Ownership tag parsing and validation
│   └── applicator.rs    # Ownership application via chown
```

## Components and Interfaces

### Ownership Parser

The parser component validates and converts ownership tag values into uid/gid pairs.

#### Interface

```rust
pub struct OwnershipParser;

impl OwnershipParser {
    /// Parse ownership tag value into uid and gid
    pub fn parse(tag_value: &str) -> Result<Ownership, OwnershipParseError>;
    
    /// Validate tag format without resolving usernames
    pub fn validate_format(tag_value: &str) -> Result<(), OwnershipParseError>;
}

pub struct Ownership {
    pub uid: u32,
    pub gid: u32,
    pub format: OwnershipFormat,
}

pub enum OwnershipFormat {
    Username { user: String, group: String },
    Numeric { uid: u32, gid: u32 },
}

pub enum OwnershipParseError {
    InvalidFormat { value: String, reason: String },
    MissingColon { value: String },
    EmptyComponent { value: String, component: String },
    MixedFormat { value: String, component: String },
    UserNotFound { username: String },
    GroupNotFound { groupname: String },
    InvalidUid { value: String },
    InvalidGid { value: String },
}
```

#### Parsing Logic

The parser follows this algorithm:

1. **Split on colon**: Separate user and group components
2. **Validate structure**: Ensure exactly one colon and non-empty components
3. **Detect format**: Check if components are numeric or alphabetic
4. **Resolve identifiers**:
   - For username format: Look up uid/gid in system database
   - For numeric format: Validate range (0-2147483647)
5. **Return ownership**: Construct Ownership struct with resolved values

#### User/Group Resolution

Username and groupname resolution uses standard Rust libraries:

```rust
use nix::unistd::{User, Group};

// Resolve username to uid
let user = User::from_name(username)?
    .ok_or(OwnershipParseError::UserNotFound { username })?;
let uid = user.uid.as_raw();

// Resolve groupname to gid
let group = Group::from_name(groupname)?
    .ok_or(OwnershipParseError::GroupNotFound { groupname })?;
let gid = group.gid.as_raw();
```

### Ownership Applicator

The applicator component sets mount point ownership using the chown system call.

#### Interface

```rust
pub struct OwnershipApplicator;

impl OwnershipApplicator {
    /// Apply ownership to mount point
    pub fn apply(
        mount_path: &str,
        ownership: &Ownership,
        volume_id: &str,
        dry_run: bool
    ) -> Result<(), OwnershipApplyError>;
}

pub enum OwnershipApplyError {
    ChownFailed { 
        path: String, 
        uid: u32, 
        gid: u32, 
        reason: String 
    },
    PathNotFound { path: String },
    PermissionDenied { path: String },
}
```

#### Application Logic

The applicator uses the nix crate for safe chown operations:

```rust
use nix::unistd::{chown, Uid, Gid};
use std::path::Path;

pub fn apply(
    mount_path: &str,
    ownership: &Ownership,
    volume_id: &str,
    dry_run: bool
) -> Result<(), OwnershipApplyError> {
    let path = Path::new(mount_path);
    
    if !path.exists() {
        return Err(OwnershipApplyError::PathNotFound {
            path: mount_path.to_string()
        });
    }
    
    if dry_run {
        info!("[DRY-RUN] Would set ownership of {} to {}:{} for volume {}",
              mount_path, ownership.uid, ownership.gid, volume_id);
        return Ok(());
    }
    
    let uid = Uid::from_raw(ownership.uid);
    let gid = Gid::from_raw(ownership.gid);
    
    chown(path, Some(uid), Some(gid))
        .map_err(|e| OwnershipApplyError::ChownFailed {
            path: mount_path.to_string(),
            uid: ownership.uid,
            gid: ownership.gid,
            reason: e.to_string(),
        })?;
    
    info!("Applied ownership {}:{} to {} for volume {}",
          ownership.uid, ownership.gid, mount_path, volume_id);
    
    Ok(())
}
```

### Configuration Extension

The Config struct is extended to support the ownership tag key:

```rust
pub struct Config {
    // ... existing fields ...
    
    /// Tag key for mount point ownership (default: "EBS-TAG-MOUNT-OWNER")
    pub ownership_tag_key: String,
}
```

Environment variable: `EBS_AUTO_MOUNT_OWNER_TAG_KEY`

### VolumeCandidate Extension

The VolumeCandidate struct is extended to carry ownership information:

```rust
pub struct VolumeCandidate {
    pub volume_id: String,
    pub mount_path: String,
    pub current_state: VolumeState,
    pub ownership_tag: Option<String>,  // New field
}
```

### Integration Points

#### Discovery Service

The discovery service is modified to read the ownership tag:

```rust
// In extract_volume_tags method
fn extract_volume_tags(&self, volume: &Volume) -> HashMap<String, String> {
    let mut tags = HashMap::new();
    
    if let Some(tag_list) = &volume.tags {
        for tag in tag_list {
            if let (Some(key), Some(value)) = (&tag.key, &tag.value) {
                tags.insert(key.clone(), value.clone());
            }
        }
    }
    
    tags
}

// In find_matching_volumes method
let ownership_tag = tags.get(&config.ownership_tag_key).cloned();

VolumeCandidate {
    volume_id: volume_id.clone(),
    mount_path,
    current_state,
    ownership_tag,  // Pass through to candidate
}
```

#### Main Processing Pipeline

The main processing pipeline is modified to apply ownership after mounting:

```rust
// In process_single_volume function, after successful mount:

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
```

## Data Models

### Ownership

Represents parsed ownership information:

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ownership {
    /// User ID
    pub uid: u32,
    /// Group ID
    pub gid: u32,
    /// Original format of the ownership specification
    pub format: OwnershipFormat,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum OwnershipFormat {
    /// Username and groupname format
    Username { user: String, group: String },
    /// Numeric uid and gid format
    Numeric { uid: u32, gid: u32 },
}
```

### Error Types

#### OwnershipParseError

```rust
#[derive(Debug, thiserror::Error)]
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
```

#### OwnershipApplyError

```rust
#[derive(Debug, thiserror::Error)]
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
```


## Correctness Properties

A property is a characteristic or behavior that should hold true across all valid executions of a system—essentially, a formal statement about what the system should do. Properties serve as the bridge between human-readable specifications and machine-verifiable correctness guarantees.

### Property 1: Ownership Tag Reading

For any EBS volume discovered during the discovery phase, if the volume has an ownership tag with the configured tag key, then the tag value should be captured in the VolumeCandidate.

**Validates: Requirements 1.1, 1.4**

### Property 2: Conditional Ownership Processing

For any volume candidate, if an ownership tag is present, then parsing should occur before mounting; if absent, then no ownership operations should be attempted and the volume should mount with default ownership.

**Validates: Requirements 1.2, 1.3, 7.1, 7.2, 7.4**

### Property 3: Colon Separator Parsing

For any ownership tag value containing exactly one colon, the parser should split it into two non-empty components (user and group).

**Validates: Requirements 2.1, 4.1**

### Property 4: Format Detection

For any ownership tag component, if it contains only alphabetic characters, hyphens, or underscores, it should be treated as a name (username or groupname); if it contains only numeric digits, it should be treated as an ID (uid or gid); if it contains both, it should be rejected with a mixed format error.

**Validates: Requirements 2.2, 2.3, 3.2, 3.3, 4.4, 4.5**

### Property 5: Username and Groupname Resolution

For any valid username and groupname in the system user database, parsing an ownership tag in the format "username:groupname" should resolve to the corresponding uid and gid.

**Validates: Requirements 2.4, 2.5**

### Property 6: Non-existent User/Group Error Handling

For any username or groupname that does not exist in the system user database, the parser should return a validation error identifying the non-existent name.

**Validates: Requirements 2.6, 2.7**

### Property 7: Numeric Range Validation

For any numeric uid and gid values in the range 0 to 2147483647, parsing an ownership tag in the format "uid:gid" should succeed and return those values.

**Validates: Requirements 3.4, 3.5**

### Property 8: Out-of-Range Rejection

For any numeric uid or gid value outside the range 0 to 2147483647, the parser should return a validation error.

**Validates: Requirements 3.6, 3.7**

### Property 9: Empty Component Rejection

For any ownership tag value where either the user or group component is empty (e.g., ":group" or "user:"), the parser should return a validation error.

**Validates: Requirements 4.2, 4.3**

### Property 10: Error Message Completeness

For any parsing error, the error message should include both the invalid tag value and expected format examples.

**Validates: Requirements 4.6, 4.7**

### Property 11: Ownership Application After Mount

For any successfully mounted volume with a valid ownership tag, the ownership applicator should apply the parsed uid and gid to the mount point directory using chown.

**Validates: Requirements 5.1, 5.2**

### Property 12: Chown Failure Resilience

For any chown operation failure, the volume should remain mounted with default ownership and an error should be logged with the mount point path and ownership values.

**Validates: Requirements 5.3, 5.4**

### Property 13: Dry-Run Parsing Without Application

For any volume with an ownership tag when dry-run mode is enabled, the parser should validate the tag (including username/groupname existence checks) and log what would be applied, but the chown system call should not be executed.

**Validates: Requirements 6.1, 6.2, 6.3, 6.4**

### Property 14: Mixed Volume Processing

For any batch of volumes containing both volumes with ownership tags and volumes without ownership tags, all volumes should be processed successfully in the same execution.

**Validates: Requirements 7.3**

### Property 15: Ownership Operation Logging

For any ownership operation (tag detection, parsing success/failure, application success/failure), the system should log the operation at the appropriate level (info for success, error for failure) with the volume ID and relevant details.

**Validates: Requirements 8.1, 8.2, 8.3, 8.4, 8.5, 8.6**

## Error Handling

### Parsing Errors

Parsing errors are treated as non-fatal warnings. When a parsing error occurs:

1. **Log the error**: Error message includes volume ID, tag value, and reason
2. **Continue mounting**: Volume is mounted with default ownership
3. **Mark operation**: Processing result indicates parsing failure but mount success

This approach ensures that misconfigured tags do not prevent volume availability.

### Application Errors

Application errors (chown failures) are also treated as non-fatal:

1. **Log the error**: Error message includes volume ID, mount path, uid/gid, and system error
2. **Preserve mount**: Volume remains mounted with default ownership
3. **Mark operation**: Processing result indicates application failure but mount success

Common causes of application errors:
- **Permission issues**: Process lacks CAP_CHOWN capability
- **Invalid uid/gid**: Numeric values valid in parsing but rejected by kernel
- **Filesystem limitations**: Some filesystems may not support ownership changes

### Validation Errors

Validation errors occur during parsing and prevent ownership application:

- **Format errors**: Invalid tag format (missing colon, empty components, mixed format)
- **Resolution errors**: Username or groupname not found in system database
- **Range errors**: Numeric uid/gid outside valid range

All validation errors include:
- Original tag value
- Specific reason for failure
- Expected format examples

### Error Recovery

No automatic retry is performed for ownership operations. Operators should:

1. **Review logs**: Identify the specific error from log messages
2. **Correct tag**: Update the EBS volume tag with valid value
3. **Re-run**: Execute the auto-mount system again or manually apply ownership

## Testing Strategy

### Dual Testing Approach

The feature will be validated using both unit tests and property-based tests:

- **Unit tests**: Verify specific examples, edge cases, and error conditions
- **Property tests**: Verify universal properties across all inputs

Both testing approaches are complementary and necessary for comprehensive coverage. Unit tests catch concrete bugs in specific scenarios, while property tests verify general correctness across a wide range of inputs.

### Property-Based Testing

Property-based testing will use the `proptest` crate for Rust. Each correctness property from the design will be implemented as a property-based test.

**Configuration**:
- Minimum 100 iterations per property test (due to randomization)
- Each test tagged with comment referencing design property
- Tag format: `// Feature: ebs-mount-ownership-tags, Property N: [property text]`

**Test Coverage**:

1. **Parsing Properties** (Properties 3-10):
   - Generate random ownership tag values
   - Test format detection, validation, and error handling
   - Verify error messages contain required information

2. **Integration Properties** (Properties 1-2, 11-15):
   - Generate random volume candidates with/without ownership tags
   - Test end-to-end processing including discovery, parsing, and application
   - Verify logging and dry-run behavior

**Generators**:

```rust
// Generate valid username format tags
prop::string::string_regex("[a-z_][a-z0-9_-]*:[a-z_][a-z0-9_-]*").unwrap()

// Generate valid numeric format tags
prop::num::u32::ANY.prop_flat_map(|uid| {
    prop::num::u32::ANY.prop_map(move |gid| format!("{}:{}", uid, gid))
})

// Generate invalid tags (missing colon, empty components, mixed format)
// ... custom generators for error cases
```

### Unit Testing

Unit tests will focus on:

1. **Specific Examples**:
   - Common usernames (root, www-data, ubuntu)
   - Common numeric IDs (0:0, 1000:1000)
   - Edge cases (maximum uid/gid values)

2. **Error Conditions**:
   - Non-existent usernames
   - Out-of-range numeric values
   - Malformed tag formats

3. **Integration Points**:
   - Discovery service tag reading
   - Main pipeline ownership application
   - Dry-run mode behavior

4. **Logging Verification**:
   - Capture log output during tests
   - Verify log messages contain required information
   - Verify log levels are correct

### Test Organization

```
tests/
├── unit/
│   ├── ownership_parser_test.rs
│   ├── ownership_applicator_test.rs
│   └── integration_test.rs
└── property/
    ├── parser_properties.rs
    ├── applicator_properties.rs
    └── integration_properties.rs
```

### Manual Testing

Manual testing on EC2 instances will verify:

1. **Real system integration**: Actual EBS volumes with ownership tags
2. **Permission handling**: Running with/without root privileges
3. **Filesystem compatibility**: Testing on XFS, ext4 filesystems
4. **User database interaction**: Real username/groupname resolution

Test scenarios:
- Volume with username format tag (e.g., "www-data:www-data")
- Volume with numeric format tag (e.g., "1000:1000")
- Volume without ownership tag (backward compatibility)
- Mixed batch of volumes with different tag configurations
- Dry-run mode with various tag formats
- Invalid tags (non-existent users, malformed formats)

