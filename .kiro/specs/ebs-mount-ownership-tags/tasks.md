# Implementation Plan: EBS Mount Ownership Tags

## Overview

This implementation adds ownership tag support to the EBS auto-mount system. The feature enables operators to specify mount point ownership via EBS volume tags in either username:groupname or uid:gid format. The implementation adds two new components (Ownership Parser and Ownership Applicator) and integrates them into the existing mount pipeline.

## Tasks

- [x] 1. Set up ownership module structure and core types
  - Create `src/services/ownership/` directory
  - Create `mod.rs`, `parser.rs`, and `applicator.rs` files
  - Define `Ownership`, `OwnershipFormat`, `OwnershipParseError`, and `OwnershipApplyError` types
  - Add module exports in `mod.rs`
  - Update `src/services/mod.rs` to include ownership module
  - _Requirements: 1.1, 2.1, 3.1, 4.1, 5.1_

- [x] 2. Implement ownership parser
  - [x] 2.1 Implement basic parsing logic in `parser.rs`
    - Create `OwnershipParser` struct with `parse()` and `validate_format()` methods
    - Implement colon splitting and component extraction
    - Implement format detection (alphabetic vs numeric)
    - Add validation for empty components and missing colon
    - _Requirements: 2.1, 3.1, 4.1, 4.2, 4.3_

  - [ ]* 2.2 Write property test for colon separator parsing
    - **Property 3: Colon Separator Parsing**
    - **Validates: Requirements 2.1, 4.1**

  - [ ]* 2.3 Write property test for format detection
    - **Property 4: Format Detection**
    - **Validates: Requirements 2.2, 2.3, 3.2, 3.3, 4.4, 4.5**

  - [x] 2.4 Implement username/groupname resolution
    - Add nix crate dependency for User and Group lookups
    - Implement username to uid resolution using `User::from_name()`
    - Implement groupname to gid resolution using `Group::from_name()`
    - Handle non-existent user/group errors
    - _Requirements: 2.4, 2.5, 2.6, 2.7_

  - [ ]* 2.5 Write property test for username/groupname resolution
    - **Property 5: Username and Groupname Resolution**
    - **Validates: Requirements 2.4, 2.5**

  - [ ]* 2.6 Write property test for non-existent user/group handling
    - **Property 6: Non-existent User/Group Error Handling**
    - **Validates: Requirements 2.6, 2.7**

  - [x] 2.7 Implement numeric format parsing
    - Parse uid and gid as u32 values
    - Validate range (0 to 2147483647)
    - Return appropriate errors for invalid values
    - _Requirements: 3.2, 3.3, 3.4, 3.5, 3.6, 3.7_

  - [ ]* 2.8 Write property test for numeric range validation
    - **Property 7: Numeric Range Validation**
    - **Validates: Requirements 3.4, 3.5**

  - [ ]* 2.9 Write property test for out-of-range rejection
    - **Property 8: Out-of-Range Rejection**
    - **Validates: Requirements 3.6, 3.7**

  - [x] 2.10 Implement comprehensive error messages
    - Include invalid tag value in all error variants
    - Add expected format examples to error messages
    - Use thiserror crate for error formatting
    - _Requirements: 4.6, 4.7_

  - [ ]* 2.11 Write property test for empty component rejection
    - **Property 9: Empty Component Rejection**
    - **Validates: Requirements 4.2, 4.3**

  - [ ]* 2.12 Write property test for error message completeness
    - **Property 10: Error Message Completeness**
    - **Validates: Requirements 4.6, 4.7**

- [x] 3. Checkpoint - Ensure parser tests pass
  - Ensure all tests pass, ask the user if questions arise.

- [x] 4. Implement ownership applicator
  - [x] 4.1 Implement ownership application logic in `applicator.rs`
    - Create `OwnershipApplicator` struct with `apply()` method
    - Implement chown system call using nix crate
    - Add path existence validation
    - Handle permission denied errors
    - Add dry-run mode support (log without executing chown)
    - _Requirements: 5.1, 5.2, 5.3, 5.4, 6.1, 6.2, 6.3_

  - [x] 4.2 Write property test for ownership application after mount
    - **Property 11: Ownership Application After Mount**
    - **Validates: Requirements 5.1, 5.2**

  - [x] 4.3 Write property test for chown failure resilience
    - **Property 12: Chown Failure Resilience**
    - **Validates: Requirements 5.3, 5.4**

  - [x] 4.4 Write property test for dry-run parsing without application
    - **Property 13: Dry-Run Parsing Without Application**
    - **Validates: Requirements 6.1, 6.2, 6.3, 6.4**

- [x] 5. Extend configuration and data models
  - [x] 5.1 Add ownership_tag_key to Config struct
    - Add `ownership_tag_key: String` field to Config
    - Set default value to "EBS-TAG-MOUNT-OWNER"
    - Add environment variable support: `EBS_AUTO_MOUNT_OWNER_TAG_KEY`
    - _Requirements: 1.4_

  - [x] 5.2 Add ownership_tag field to VolumeCandidate struct
    - Add `ownership_tag: Option<String>` field to VolumeCandidate
    - Update all VolumeCandidate construction sites
    - _Requirements: 1.1, 1.2_

- [x] 6. Integrate ownership into discovery service
  - [x] 6.1 Modify discovery service to read ownership tag
    - Update `extract_volume_tags()` method to capture all tags
    - Read ownership tag using configured tag key
    - Pass ownership tag value to VolumeCandidate
    - _Requirements: 1.1, 1.4_

  - [x] 6.2 Write property test for ownership tag reading
    - **Property 1: Ownership Tag Reading**
    - **Validates: Requirements 1.1, 1.4**

  - [x] 6.3 Write property test for conditional ownership processing
    - **Property 2: Conditional Ownership Processing**
    - **Validates: Requirements 1.2, 1.3, 7.1, 7.2, 7.4**

- [x] 7. Checkpoint - Ensure integration tests pass
  - Ensure all tests pass, ask the user if questions arise.

- [x] 8. Integrate ownership into main processing pipeline
  - [x] 8.1 Add ownership application step after mounting
    - In `process_single_volume()`, after successful mount, check for ownership tag
    - Call `OwnershipParser::parse()` if tag is present
    - Call `OwnershipApplicator::apply()` if parsing succeeds
    - Handle parsing and application errors gracefully (log but don't fail mount)
    - Skip ownership operations if tag is absent
    - _Requirements: 1.2, 1.3, 5.1, 5.2, 5.3, 5.4, 7.1, 7.2, 7.3, 7.4_

  - [ ]* 8.2 Write property test for mixed volume processing
    - **Property 14: Mixed Volume Processing**
    - **Validates: Requirements 7.3**

- [x] 9. Implement comprehensive logging
  - [x] 9.1 Add logging for all ownership operations
    - Log ownership tag detection at info level with volume ID and tag value
    - Log successful parsing at info level with volume ID, uid, and gid
    - Log parsing errors at error level with volume ID and error message
    - Log successful ownership application at info level with volume ID, mount path, uid, and gid
    - Log application errors at error level with volume ID, mount path, and system error
    - Log dry-run operations at info level with "[DRY-RUN]" prefix
    - _Requirements: 8.1, 8.2, 8.3, 8.4, 8.5, 8.6_

  - [x] 9.2 Write property test for ownership operation logging
    - **Property 15: Ownership Operation Logging**
    - **Validates: Requirements 8.1, 8.2, 8.3, 8.4, 8.5, 8.6**

- [ ] 10. Add unit tests for specific scenarios
  - [ ]* 10.1 Write unit tests for parser
    - Test common usernames (root, www-data, ubuntu)
    - Test common numeric IDs (0:0, 1000:1000)
    - Test edge cases (maximum uid/gid values)
    - Test non-existent usernames
    - Test malformed tag formats
    - _Requirements: 2.1-2.7, 3.1-3.7, 4.1-4.7_

  - [ ]* 10.2 Write unit tests for applicator
    - Test successful ownership application
    - Test path not found error
    - Test permission denied error
    - Test dry-run mode behavior
    - _Requirements: 5.1-5.5, 6.1-6.4_

- [x] 11 Update integration tests
  - Update integration test located in tests folder
  - Test end-to-end processing with ownership tags
  - Test backward compatibility (volumes without tags)
  - Test mixed batch processing
  - Test error recovery scenarios
  - _Requirements: 7.1-7.4_

- [x] 12. Final checkpoint - Ensure all tests pass
  - Ensure all tests pass, ask the user if questions arise.

## Notes

- Tasks marked with `*` are optional and can be skipped for faster MVP
- Each task references specific requirements for traceability
- Checkpoints ensure incremental validation
- Property tests validate universal correctness properties across all inputs
- Unit tests validate specific examples and edge cases
- The implementation maintains backward compatibility by making ownership tags optional
- Parsing and application errors are non-fatal; volumes remain mounted with default ownership
