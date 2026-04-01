# Implementation Plan: Git Action Build Pipeline

## Overview

Create a GitHub Actions workflow that auto-increments the patch version in Cargo.toml, builds the package using the existing `build-package.sh`, commits the version bump back to `main`, and uploads the artifact. The existing `integration-tests.yml` workflow is deleted. Version logic is extracted into a testable Rust module for property-based testing with `proptest`.

## Tasks

- [x] 1. Delete the existing integration-tests workflow and create the build pipeline workflow file
  - [x] 1.1 Delete `.github/workflows/integration-tests.yml`
    - Remove the file from the repository
    - _Requirements: 6.1, 6.2_

  - [x] 1.2 Create `.github/workflows/build-pipeline.yml` with trigger and toolchain setup
    - Configure `on: push: branches: [main]` trigger
    - Define `build-and-release` job on `ubuntu-latest`
    - Add checkout step using `actions/checkout@v4` with `token: ${{ secrets.GITHUB_TOKEN }}`
    - Add Rust toolchain step using `dtolnay/rust-toolchain@stable`
    - _Requirements: 1.1, 1.2, 1.3_

  - [x] 1.3 Add version read, validate, and increment steps to the workflow
    - Read current version from `Cargo.toml` using `grep` and `sed`
    - Validate version matches `^[0-9]+\.[0-9]+\.[0-9]+$`, fail with `::error::` if invalid
    - Split into MAJOR, MINOR, PATCH using `cut`
    - Increment PATCH by 1, construct NEW_VERSION
    - Export `current_version` and `new_version` as step outputs
    - _Requirements: 2.1, 2.2, 2.4, 2.5_

  - [x] 1.4 Add Cargo.toml update, build, commit, and upload steps
    - Use `sed -i` to replace version line in `Cargo.toml`
    - Run `cargo generate-lockfile` to update `Cargo.lock`
    - Run `chmod +x build-package.sh && ./build-package.sh`
    - Configure git user as `github-actions[bot]`
    - Commit `Cargo.toml` and `Cargo.lock` with message `ci: bump version to {version} [skip ci]`
    - Push commit to `main`
    - Upload `ebs-auto-mount-{version}.tar.gz` using `actions/upload-artifact@v4` with name `ebs-auto-mount-package` and `retention-days: 30`
    - _Requirements: 2.3, 3.1, 3.2, 3.3, 4.1, 4.2, 4.3, 4.4, 5.1, 5.2, 5.3_

- [x] 2. Checkpoint - Verify workflow file
  - Ensure the workflow YAML is valid and all steps are correctly ordered
  - Ensure `.github/workflows/integration-tests.yml` has been deleted
  - Ask the user if questions arise

- [x] 3. Implement testable version logic module in Rust
  - [x] 3.1 Create `src/version.rs` with version parsing, validation, increment, and commit message functions
    - `parse_version(cargo_toml_content: &str) -> Result<String>` — extracts version string from Cargo.toml content
    - `validate_version(version: &str) -> Result<(u32, u32, u32)>` — validates semver format and returns components
    - `increment_patch(major: u32, minor: u32, patch: u32) -> String` — returns `"{major}.{minor}.{patch+1}"`
    - `update_version_in_cargo_toml(content: &str, old_version: &str, new_version: &str) -> Result<String>` — replaces version line
    - `format_commit_message(version: &str) -> String` — returns `"ci: bump version to {version} [skip ci]"`
    - Register module in `src/main.rs`
    - _Requirements: 2.1, 2.2, 2.3, 2.4, 2.5, 4.2, 4.4_

  - [ ]* 3.2 Write property test: Patch version increment preserves major and minor
    - **Property 1: Patch version increment preserves major and minor**
    - Generate random `(u32, u32, u32)` triples (capping values to avoid overflow)
    - Assert `increment_patch(major, minor, patch)` returns `"{major}.{minor}.{patch+1}"`
    - Assert major and minor are unchanged in the output
    - **Validates: Requirements 2.2, 2.4**

  - [ ]* 3.3 Write property test: Version update round-trip
    - **Property 2: Version update round-trip**
    - Generate random valid semver triples, construct a Cargo.toml string containing `version = "X.Y.Z"`
    - Call `update_version_in_cargo_toml` then `parse_version` on the result
    - Assert the parsed version equals the new version
    - **Validates: Requirements 2.1, 2.3**

  - [ ]* 3.4 Write property test: Invalid version strings are rejected
    - **Property 3: Invalid version strings are rejected**
    - Generate random strings that do not match `^[0-9]+\.[0-9]+\.[0-9]+$`
    - Assert `validate_version` returns an error
    - **Validates: Requirements 2.5**

  - [ ]* 3.5 Write property test: Commit message format includes skip-ci
    - **Property 4: Commit message format includes skip-ci**
    - Generate random valid semver strings
    - Assert `format_commit_message(version)` equals `"ci: bump version to {version} [skip ci]"`
    - Assert the result contains the substring `[skip ci]`
    - **Validates: Requirements 4.2, 4.4**

- [x] 4. Final checkpoint - Ensure all tests pass
  - Run `cargo test` to verify all property tests pass
  - Ensure all tests pass, ask the user if questions arise

## Notes

- Tasks marked with `*` are optional and can be skipped for faster MVP
- The version logic Rust module mirrors the shell logic in the workflow, enabling property-based testing
- `proptest` is already in `dev-dependencies` so no dependency changes are needed
- Each property test maps 1:1 to a correctness property from the design document
- Checkpoints ensure incremental validation
