# Requirements Document

## Introduction

This feature adds a GitHub Actions build pipeline that automatically increments the patch version in Cargo.toml and builds a distributable package whenever code is committed or merged into the `main` branch. The pipeline leverages the existing `build-package.sh` script and produces a versioned tar.gz artifact.

## Glossary

- **Build_Pipeline**: The GitHub Actions workflow responsible for version incrementing, building, and packaging the ebs-auto-mount binary
- **Cargo_Toml**: The Rust project manifest file (`Cargo.toml`) that serves as the single source of truth for the package version
- **Patch_Version**: The third digit in a semantic version string (MAJOR.MINOR.PATCH), e.g., the `0` in `1.0.0`
- **Build_Script**: The existing `build-package.sh` shell script that compiles the Rust binary and creates a tar.gz archive
- **Package_Artifact**: The tar.gz archive produced by the Build_Script containing the binary, install scripts, configuration files, and documentation

## Requirements

### Requirement 1: Pipeline Trigger

**User Story:** As a developer, I want the build pipeline to run automatically when code is pushed or merged to main, so that every main-branch change produces a versioned package.

#### Acceptance Criteria

1. WHEN a commit is pushed to the `main` branch, THE Build_Pipeline SHALL execute the version increment and build jobs
2. WHEN a pull request is merged into the `main` branch, THE Build_Pipeline SHALL execute the version increment and build jobs
3. THE Build_Pipeline SHALL NOT execute on pushes to branches other than `main`

### Requirement 2: Patch Version Auto-Increment

**User Story:** As a developer, I want the patch version to be automatically incremented in Cargo.toml, so that each build on main produces a uniquely versioned package without manual version management.

#### Acceptance Criteria

1. WHEN the Build_Pipeline executes, THE Build_Pipeline SHALL read the current version from Cargo_Toml
2. WHEN the Build_Pipeline executes, THE Build_Pipeline SHALL increment the Patch_Version by 1 (e.g., `1.0.0` becomes `1.0.1`)
3. WHEN the Patch_Version is incremented, THE Build_Pipeline SHALL update Cargo_Toml with the new version before building
4. THE Build_Pipeline SHALL preserve the MAJOR and MINOR version components unchanged during the increment
5. IF Cargo_Toml does not contain a valid semantic version string, THEN THE Build_Pipeline SHALL fail the workflow with a descriptive error message

### Requirement 3: Package Build

**User Story:** As a developer, I want the pipeline to build and package the project using the existing build script, so that the output is consistent with local builds.

#### Acceptance Criteria

1. WHEN the version has been incremented, THE Build_Pipeline SHALL execute the Build_Script to compile and package the project
2. THE Build_Script SHALL produce a Package_Artifact named `ebs-auto-mount-{version}.tar.gz` using the incremented version
3. IF the Build_Script exits with a non-zero status, THEN THE Build_Pipeline SHALL fail the workflow and report the build error

### Requirement 4: Version Commit

**User Story:** As a developer, I want the incremented version to be committed back to the repository, so that the version in Cargo.toml always reflects the latest build.

#### Acceptance Criteria

1. WHEN the build completes successfully, THE Build_Pipeline SHALL commit the updated Cargo_Toml and Cargo.lock back to the `main` branch
2. THE Build_Pipeline SHALL use a dedicated commit message format: `ci: bump version to {version}`
3. THE Build_Pipeline SHALL configure the git commit author as a bot identity (e.g., `github-actions[bot]`)
4. THE Build_Pipeline SHALL ensure the version commit does not re-trigger the Build_Pipeline (to prevent infinite loops)

### Requirement 5: Artifact Upload

**User Story:** As a developer, I want the built package to be available as a downloadable artifact in GitHub Actions, so that I can retrieve the package from any successful build.

#### Acceptance Criteria

1. WHEN the build completes successfully, THE Build_Pipeline SHALL upload the Package_Artifact as a GitHub Actions artifact
2. THE Build_Pipeline SHALL retain the uploaded artifact for 30 days
3. THE Build_Pipeline SHALL name the artifact `ebs-auto-mount-package`

### Requirement 6: Remove Existing Integration-Tests Workflow

**User Story:** As a developer, I want the unused integration-tests workflow to be removed, so that the repository only contains active CI workflows.

#### Acceptance Criteria

1. THE Build_Pipeline implementation SHALL delete the existing `.github/workflows/integration-tests.yml` workflow file
2. THE Build_Pipeline SHALL be the only workflow file in `.github/workflows/`
