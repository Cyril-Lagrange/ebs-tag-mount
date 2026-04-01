# Requirements Document

## Introduction

This feature extends the EBS auto-mount system to support configurable ownership (user and group) of mount points through EBS volume tags. Currently, the system mounts volumes with default ownership (typically root:root). This enhancement allows operators to specify the desired ownership via tags on the EBS volume itself, supporting both human-readable username:groupname format and numeric uid:gid format.

## Glossary

- **EBS_Auto_Mount_System**: The Rust-based application that discovers, attaches, formats, and mounts EBS volumes to EC2 instances based on tag matching
- **Mount_Point**: The directory path on the filesystem where an EBS volume is mounted
- **Ownership_Tag**: An EBS volume tag that specifies the desired user and group ownership for the mount point
- **Username_Format**: A string format specifying ownership as "username:groupname" (e.g., "www-data:www-data")
- **Numeric_Format**: A string format specifying ownership as "uid:gid" (e.g., "1000:1000")
- **System_User_Database**: The operating system's user and group database (typically /etc/passwd and /etc/group)
- **Ownership_Parser**: The component responsible for parsing and validating ownership tag values
- **Ownership_Applicator**: The component responsible for applying ownership changes to mount points

## Requirements

### Requirement 1: Read Ownership Tag from EBS Volume

**User Story:** As a system operator, I want to specify mount point ownership via EBS volume tags, so that I can control file access permissions without manual intervention after mounting.

#### Acceptance Criteria

1. THE EBS_Auto_Mount_System SHALL read an ownership tag from each EBS volume during the discovery phase
2. WHERE the ownership tag is present, THE EBS_Auto_Mount_System SHALL parse the tag value before mounting the volume
3. WHERE the ownership tag is absent, THE EBS_Auto_Mount_System SHALL use the default system ownership for the mount point
4. THE EBS_Auto_Mount_System SHALL support a configurable tag key name for the ownership tag with a default value of "EBS-TAG-MOUNT-OWNER"

### Requirement 2: Parse Username Format

**User Story:** As a system operator, I want to specify ownership using usernames and group names, so that I can use human-readable identifiers that match my system configuration.

#### Acceptance Criteria

1. WHEN the ownership tag value contains a colon separator, THE Ownership_Parser SHALL split the value into user and group components
2. WHEN the user component contains only alphabetic characters, hyphens, or underscores, THE Ownership_Parser SHALL treat it as a username
3. WHEN the group component contains only alphabetic characters, hyphens, or underscores, THE Ownership_Parser SHALL treat it as a groupname
4. THE Ownership_Parser SHALL resolve the username to a uid using the System_User_Database
5. THE Ownership_Parser SHALL resolve the groupname to a gid using the System_User_Database
6. IF the username does not exist in the System_User_Database, THEN THE Ownership_Parser SHALL return a validation error with the unresolved username
7. IF the groupname does not exist in the System_User_Database, THEN THE Ownership_Parser SHALL return a validation error with the unresolved groupname

### Requirement 3: Parse Numeric Format

**User Story:** As a system operator, I want to specify ownership using numeric uid and gid values, so that I can set ownership even when usernames are not yet configured in the system.

#### Acceptance Criteria

1. WHEN the ownership tag value contains a colon separator, THE Ownership_Parser SHALL split the value into user and group components
2. WHEN the user component contains only numeric digits, THE Ownership_Parser SHALL treat it as a uid
3. WHEN the group component contains only numeric digits, THE Ownership_Parser SHALL treat it as a gid
4. THE Ownership_Parser SHALL accept uid values from 0 to 2147483647
5. THE Ownership_Parser SHALL accept gid values from 0 to 2147483647
6. IF the uid value is outside the valid range, THEN THE Ownership_Parser SHALL return a validation error
7. IF the gid value is outside the valid range, THEN THE Ownership_Parser SHALL return a validation error

### Requirement 4: Validate Ownership Tag Format

**User Story:** As a system operator, I want clear error messages for invalid ownership tags, so that I can quickly correct configuration mistakes.

#### Acceptance Criteria

1. WHEN the ownership tag value does not contain exactly one colon separator, THE Ownership_Parser SHALL return a format error
2. WHEN the user component is empty, THE Ownership_Parser SHALL return a validation error
3. WHEN the group component is empty, THE Ownership_Parser SHALL return a validation error
4. WHEN the user component contains both alphabetic and numeric characters, THE Ownership_Parser SHALL return a format error indicating mixed format
5. WHEN the group component contains both alphabetic and numeric characters, THE Ownership_Parser SHALL return a format error indicating mixed format
6. THE Ownership_Parser SHALL include the invalid tag value in all error messages
7. THE Ownership_Parser SHALL include the expected format examples in all error messages

### Requirement 5: Apply Ownership to Mount Point

**User Story:** As a system operator, I want the mount point ownership to be set automatically after mounting, so that applications can immediately access the volume with correct permissions.

#### Acceptance Criteria

1. WHEN a volume is successfully mounted, THE Ownership_Applicator SHALL apply the parsed ownership to the mount point directory
2. THE Ownership_Applicator SHALL use the chown system call to set the uid and gid
3. IF the chown operation fails, THEN THE EBS_Auto_Mount_System SHALL log an error with the mount point path and ownership values
4. IF the chown operation fails, THEN THE EBS_Auto_Mount_System SHALL leave the volume mounted with default ownership
5. WHEN the chown operation succeeds, THE EBS_Auto_Mount_System SHALL log the mount point path and applied ownership values

### Requirement 6: Handle Dry Run Mode

**User Story:** As a system operator, I want to test ownership configuration without making changes, so that I can validate my tags before applying them in production.

#### Acceptance Criteria

1. WHEN dry run mode is enabled, THE EBS_Auto_Mount_System SHALL parse and validate ownership tags
2. WHEN dry run mode is enabled, THE EBS_Auto_Mount_System SHALL log the ownership that would be applied
3. WHEN dry run mode is enabled, THE EBS_Auto_Mount_System SHALL not execute the chown system call
4. WHEN dry run mode is enabled, THE Ownership_Parser SHALL validate that usernames and groupnames exist in the System_User_Database

### Requirement 7: Maintain Backward Compatibility

**User Story:** As a system operator, I want existing volumes without ownership tags to continue working, so that I can adopt this feature incrementally.

#### Acceptance Criteria

1. WHEN an EBS volume does not have an ownership tag, THE EBS_Auto_Mount_System SHALL mount the volume using the existing behavior
2. WHEN an EBS volume does not have an ownership tag, THE EBS_Auto_Mount_System SHALL not attempt to change mount point ownership
3. THE EBS_Auto_Mount_System SHALL process volumes with and without ownership tags in the same execution
4. THE EBS_Auto_Mount_System SHALL not require the ownership tag for successful volume mounting

### Requirement 8: Log Ownership Operations

**User Story:** As a system operator, I want detailed logs of ownership operations, so that I can audit and troubleshoot permission issues.

#### Acceptance Criteria

1. WHEN an ownership tag is detected, THE EBS_Auto_Mount_System SHALL log the raw tag value at info level
2. WHEN ownership parsing succeeds, THE EBS_Auto_Mount_System SHALL log the resolved uid and gid at info level
3. WHEN ownership parsing fails, THE EBS_Auto_Mount_System SHALL log the error message at error level
4. WHEN ownership is applied, THE EBS_Auto_Mount_System SHALL log the mount point path and ownership values at info level
5. WHEN ownership application fails, THE EBS_Auto_Mount_System SHALL log the error message and system error at error level
6. THE EBS_Auto_Mount_System SHALL include the volume ID in all ownership-related log messages
