#!/bin/bash
# Wrapper script to run ebs-auto-mount in the host mount namespace
# This ensures mounts persist after the systemd service exits

# Execute the binary in the init (PID 1) mount namespace
exec nsenter --mount=/proc/1/ns/mnt -- /usr/local/bin/ebs-auto-mount "$@"
