# Design Document: Git Action Build Pipeline

## Overview

This design describes a GitHub Actions workflow that automates version bumping, building, and artifact publishing for the `ebs-auto-mount` Rust project. On every push to `main`, the pipeline:

1. Reads the current semantic version from `Cargo.toml`
2. Increments the patch version (e.g., `1.0.0` → `1.0.1`)
3. Updates `Cargo.toml` with the new version
4. Runs the existing `build-package.sh` to compile and package
5. Commits the version bump back to `main` (without re-triggering the pipeline)
6. Uploads the resulting `ebs-auto-mount-{version}.tar.gz` as a GitHub Actions artifact

The existing `.github/workflows/integration-tests.yml` is deleted as part of this change.

### Key Design Decisions

- **Infinite loop prevention**: The version-bump commit uses `[skip ci]` in the commit message to prevent re-triggering the workflow. This is the simplest and most widely understood mechanism in GitHub Actions.
- **Single workflow file**: The pipeline is a single `.github/workflows/build-pipeline.yml` file with sequential steps in one job, keeping the configuration simple and easy to reason about.
- **Reuse of `build-package.sh`**: The existing build script is invoked as-is, ensuring CI builds match local builds exactly.
- **`sed`-based version patching**: The version in `Cargo.toml` is updated using `sed`, which is lightweight and avoids installing additional tools. `cargo generate-lockfile` regenerates `Cargo.lock` after the edit.

## Architecture

The pipeline is a single GitHub Actions workflow with one job containing sequential steps:

```mermaid
flowchart TD
    A[Push to main] --> B{Commit message contains skip ci?}
    B -- Yes --> Z[Skip workflow]
    B -- No --> C[Checkout repository]
    C --> D[Install Rust toolchain]
    D --> E[Read current version from Cargo.toml]
    E --> F[Increment patch version]
    F --> G[Update Cargo.toml with new version]
    G --> H[Run build-package.sh]
    H --> I{Build succeeded?}
    I -- No --> X[Fail workflow]
    I -- Yes --> J[Commit version bump to main]
    J --> K[Upload artifact]
    K --> L[Done]
```

### Trigger Configuration

```yaml
on:
  push:
    branches: [main]
```

The workflow triggers on pushes to `main` only. Pull request merges into `main` are pushes, so they are covered. The version-bump commit includes `[skip ci]` to break the re-trigger loop.

## Components and Interfaces

### 1. Workflow File: `.github/workflows/build-pipeline.yml`

The single workflow file. Contains one job (`build-and-release`) with the following steps:

| Step | Description | Key Actions |
|------|-------------|-------------|
| Checkout | Clone repo with full history | `actions/checkout@v4` with `token: ${{ secrets.GITHUB_TOKEN }}` |
| Install Rust | Set up stable Rust toolchain | `dtolnay/rust-toolchain@stable` |
| Read Version | Extract current version from `Cargo.toml` | `grep` + `sed` to parse version string |
| Validate Version | Ensure version matches semver pattern | Regex check, fail with descriptive error if invalid |
| Increment Patch | Compute new patch version | Shell arithmetic on the patch component |
| Update Cargo.toml | Write new version into `Cargo.toml` | `sed -i` to replace version line |
| Update Cargo.lock | Regenerate lockfile | `cargo generate-lockfile` |
| Build Package | Run existing build script | `./build-package.sh` |
| Commit Version | Push updated `Cargo.toml` and `Cargo.lock` | `git commit` with `[skip ci]` in message |
| Upload Artifact | Publish the tar.gz | `actions/upload-artifact@v4` |

### 2. Existing Script: `build-package.sh`

Unchanged. The script reads the version from `Cargo.toml` (which has already been updated by the pipeline), runs `cargo build --release`, and produces `ebs-auto-mount-{version}.tar.gz` in the repo root.

### 3. File Deletion: `.github/workflows/integration-tests.yml`

This file is deleted from the repository as part of the implementation. It is not referenced by any other workflow or script.

## Data Models

### Semantic Version Structure

The version string in `Cargo.toml` follows the `MAJOR.MINOR.PATCH` format:

```
version = "1.0.0"
         │ │ │
         │ │ └── PATCH (incremented by pipeline)
         │ └──── MINOR (preserved)
         └────── MAJOR (preserved)
```

### Version Parsing and Increment Logic (Shell)

```bash
# Read
CURRENT_VERSION=$(grep '^version = ' Cargo.toml | sed 's/version = "\(.*\)"/\1/')

# Validate
if [[ ! "$CURRENT_VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "::error::Invalid version in Cargo.toml: $CURRENT_VERSION"
  exit 1
fi

# Split
MAJOR=$(echo "$CURRENT_VERSION" | cut -d. -f1)
MINOR=$(echo "$CURRENT_VERSION" | cut -d. -f2)
PATCH=$(echo "$CURRENT_VERSION" | cut -d. -f3)

# Increment
NEW_PATCH=$((PATCH + 1))
NEW_VERSION="$MAJOR.$MINOR.$NEW_PATCH"

# Write
sed -i "s/^version = \"$CURRENT_VERSION\"/version = \"$NEW_VERSION\"/" Cargo.toml
```

### Workflow Outputs

| Output | Example Value |
|--------|---------------|
| `current_version` | `1.0.0` |
| `new_version` | `1.0.1` |
| Artifact name | `ebs-auto-mount-package` |
| Artifact file | `ebs-auto-mount-1.0.1.tar.gz` |
| Commit message | `ci: bump version to 1.0.1 [skip ci]` |

### Git Commit Identity

```
Author: github-actions[bot] <github-actions[bot]@users.noreply.github.com>
```


## Correctness Properties

*A property is a characteristic or behavior that should hold true across all valid executions of a system — essentially, a formal statement about what the system should do. Properties serve as the bridge between human-readable specifications and machine-verifiable correctness guarantees.*

### Property 1: Patch version increment preserves major and minor

*For any* valid semantic version string `MAJOR.MINOR.PATCH` where MAJOR, MINOR, and PATCH are non-negative integers, incrementing the patch version should produce the string `MAJOR.MINOR.(PATCH+1)` with MAJOR and MINOR unchanged.

**Validates: Requirements 2.2, 2.4**

### Property 2: Version update round-trip

*For any* valid `Cargo.toml` content containing a `version = "X.Y.Z"` line, updating the version to a new value and then reading the version back should return the new value exactly.

**Validates: Requirements 2.1, 2.3**

### Property 3: Invalid version strings are rejected

*For any* string that does not match the pattern `^[0-9]+\.[0-9]+\.[0-9]+$`, the version validation step should fail (exit non-zero) and produce an error message containing the invalid string.

**Validates: Requirements 2.5**

### Property 4: Commit message format includes skip-ci

*For any* valid semantic version string, the generated commit message should equal `ci: bump version to {version} [skip ci]` and must contain the substring `[skip ci]`.

**Validates: Requirements 4.2, 4.4**

## Error Handling

| Scenario | Handling |
|----------|----------|
| Invalid version in `Cargo.toml` | Workflow fails with `::error::` annotation showing the invalid value. Exit code 1. |
| `build-package.sh` fails | Workflow step fails naturally (set -euo pipefail in script). GitHub Actions marks the job as failed. No version commit occurs because subsequent steps don't run. |
| Git push fails (e.g., branch protection) | The commit step fails. The artifact upload still runs if the build succeeded (these are independent concerns, but in a linear job the push failure stops execution). Consider using `if: success()` on the upload step if decoupling is desired. |
| Missing `Cargo.toml` | The `grep` command fails, `set -e` propagates the failure, workflow stops. |
| Network issues during `cargo build` | Cargo exits non-zero, `build-package.sh` propagates the failure. |

The pipeline uses `set -euo pipefail` semantics (inherited from `build-package.sh`) and GitHub Actions' default step failure behavior to ensure errors halt execution early.

## Testing Strategy

### Unit Tests (Shell Script Validation)

Since the core logic lives in shell steps within the YAML workflow, unit tests focus on extracting and testing the version manipulation logic in isolation:

- **Version parsing**: Verify `grep`/`sed` extraction against known `Cargo.toml` content
- **Version validation**: Test the regex against valid and invalid version strings
- **Version increment**: Test arithmetic on patch component
- **Cargo.toml update**: Verify `sed` replacement produces correct output
- **Commit message generation**: Verify format string

These can be implemented as a shell test script (e.g., `tests/test-version-logic.sh`) or as property-based tests using a framework.

### Property-Based Tests

Property-based tests use `proptest` (already in `dev-dependencies`) to verify the version logic functions across many random inputs.

**Configuration:**
- Library: `proptest` (Rust) for version logic extracted into testable functions
- Minimum 100 iterations per property
- Each test tagged with: **Feature: git-action-build-pipeline, Property {number}: {property_text}**

**Approach:** Extract the version parsing, validation, increment, and commit message logic into a small Rust module or standalone shell functions that can be tested independently. The property tests generate random semver triples and invalid strings to exercise the logic.

Each correctness property (1–4) maps to exactly one property-based test:

| Property | Test Description | Generator |
|----------|-----------------|-----------|
| 1 | Increment preserves major/minor, bumps patch | Random (u32, u32, u32) triples |
| 2 | Write then read version round-trip | Random semver + random Cargo.toml content |
| 3 | Invalid strings rejected | Random strings not matching semver pattern |
| 4 | Commit message format | Random valid semver strings |

### Integration Validation

Manual or CI-based validation that the full workflow runs correctly on a test branch:
- Push a test commit to `main` and verify the pipeline runs
- Verify the artifact is uploaded with correct name and retention
- Verify the version-bump commit appears with correct message and author
- Verify the version-bump commit does not re-trigger the pipeline
