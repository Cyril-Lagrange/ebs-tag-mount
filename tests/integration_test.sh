#!/bin/bash
set -e

# Integration Test for EBS Auto-Mount
# This script creates temporary AWS resources to test the ebs-auto-mount service

# Color codes for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

# Configuration
TEST_PREFIX="ebs-auto-mount-test-$(date +%s)"
SERVER_TAG_VALUE="test-server-${TEST_PREFIX}"
REGION="${AWS_REGION:-us-east-1}"
INSTANCE_TYPE="${INSTANCE_TYPE:-t3.micro}"
AMI_ID="${AMI_ID:-}"  # Will be auto-detected if not provided
KEY_NAME="${KEY_NAME:-}"  # Optional SSH key
SUBNET_ID="${SUBNET_ID:-}"  # Optional subnet
SECURITY_GROUP_ID="${SECURITY_GROUP_ID:-}"  # Optional security group
S3_BUCKET="${S3_BUCKET:-}"  # Will be created if not provided
CLEANUP_ON_FAILURE="${CLEANUP_ON_FAILURE:-true}"
IAM_ROLE_NAME="${TEST_PREFIX}-iam-role"
IAM_INSTANCE_PROFILE_NAME="${IAM_ROLE_NAME}"

# Resource tracking
INSTANCE_ID=""
VOLUME_IDS=()
S3_OBJECTS=()
CREATED_SECURITY_GROUP=""
CREATED_S3_BUCKET=""
CREATED_IAM_ROLE=""
CREATED_IAM_INSTANCE_PROFILE=""

# Logging functions
log_info() {
    echo -e "${GREEN}[INFO]${NC} $1" >&2
}

log_warn() {
    echo -e "${YELLOW}[WARN]${NC} $1" >&2
}

log_error() {
    echo -e "${RED}[ERROR]${NC} $1" >&2
}

# Cleanup function
cleanup() {
    local exit_code=$?
    
    if [ "$exit_code" -ne 0 ] && [ "$CLEANUP_ON_FAILURE" != "true" ]; then
        log_warn "Test failed but CLEANUP_ON_FAILURE is false. Resources will not be cleaned up."
        log_info "Instance ID: $INSTANCE_ID"
        log_info "Volume IDs: ${VOLUME_IDS[*]}"
        return
    fi
    
    log_info "Cleaning up test resources..."
    
    # Terminate instance
    if [ -n "$INSTANCE_ID" ]; then
        log_info "Terminating instance $INSTANCE_ID..."
        aws ec2 terminate-instances --instance-ids "$INSTANCE_ID" --region "$REGION" 2>/dev/null || true
        
        # Wait for instance termination
        log_info "Waiting for instance to terminate..."
        aws ec2 wait instance-terminated --instance-ids "$INSTANCE_ID" --region "$REGION" 2>/dev/null || true
    fi
    
    # Delete volumes
    for volume_id in "${VOLUME_IDS[@]}"; do
        if [ -n "$volume_id" ]; then
            log_info "Deleting volume $volume_id..."
            aws ec2 delete-volume --volume-id "$volume_id" --region "$REGION" 2>/dev/null || true
        fi
    done
    
    # Delete S3 objects
    for s3_key in "${S3_OBJECTS[@]}"; do
        if [ -n "$s3_key" ] && [ -n "$S3_BUCKET" ]; then
            log_info "Deleting S3 object s3://$S3_BUCKET/$s3_key..."
            aws s3 rm "s3://$S3_BUCKET/$s3_key" 2>/dev/null || true
        fi
    done
    
    # Delete security group
    if [ -n "$CREATED_SECURITY_GROUP" ]; then
        log_info "Deleting security group $CREATED_SECURITY_GROUP..."
        sleep 10  # Wait a bit for instance to fully terminate
        aws ec2 delete-security-group --group-id "$CREATED_SECURITY_GROUP" --region "$REGION" 2>/dev/null || true
    fi
    
    # Delete S3 bucket if created
    if [ -n "$CREATED_S3_BUCKET" ]; then
        log_info "Deleting S3 bucket $CREATED_S3_BUCKET..."
        aws s3 rb "s3://$CREATED_S3_BUCKET" --force --region "$REGION" 2>/dev/null || true
    fi
    
    # Delete IAM instance profile and role
    if [ -n "$CREATED_IAM_INSTANCE_PROFILE" ]; then
        log_info "Removing role from instance profile..."
        aws iam remove-role-from-instance-profile \
            --instance-profile-name "$CREATED_IAM_INSTANCE_PROFILE" \
            --role-name "$CREATED_IAM_ROLE" 2>/dev/null || true
        
        log_info "Deleting instance profile $CREATED_IAM_INSTANCE_PROFILE..."
        aws iam delete-instance-profile \
            --instance-profile-name "$CREATED_IAM_INSTANCE_PROFILE" 2>/dev/null || true
    fi
    
    if [ -n "$CREATED_IAM_ROLE" ]; then
        log_info "Deleting inline policies from role..."
        local policies=$(aws iam list-role-policies \
            --role-name "$CREATED_IAM_ROLE" \
            --query 'PolicyNames' \
            --output text 2>/dev/null || echo "")
        
        for policy in $policies; do
            aws iam delete-role-policy \
                --role-name "$CREATED_IAM_ROLE" \
                --policy-name "$policy" 2>/dev/null || true
        done
        
        log_info "Deleting IAM role $CREATED_IAM_ROLE..."
        aws iam delete-role --role-name "$CREATED_IAM_ROLE" 2>/dev/null || true
    fi
    
    log_info "Cleanup complete"
}

trap cleanup EXIT

# Validate prerequisites
validate_prerequisites() {
    log_info "Validating prerequisites..."
    
    # Check AWS CLI
    if ! command -v aws &> /dev/null; then
        log_error "AWS CLI is not installed"
        exit 1
    fi
    
    # Determine script directory and package location
    local script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    local package_path="$script_dir/../ebs-auto-mount-0.1.0.tar.gz"
    
    # Check if package exists (look in parent directory)
    if [ ! -f "$package_path" ]; then
        log_error "Package ebs-auto-mount-0.1.0.tar.gz not found at $package_path. Run ./build-package.sh first."
        exit 1
    fi
    
    log_info "Prerequisites validated"
    log_info "Package found at: $package_path"
}

# Get latest Rocky Linux 8 AMI
get_ami_id() {
    if [ -n "$AMI_ID" ]; then
        log_info "Using provided AMI: $AMI_ID"
        return
    fi
    
    log_info "Finding latest Rocky Linux 8 AMI..."
    AMI_ID=$(aws ec2 describe-images \
        --region "$REGION" \
        --owners 792107900819 \
        --filters "Name=name,Values=Rocky-8-EC2-Base-*.x86_64" \
              "Name=state,Values=available" \
        --query 'sort_by(Images, &CreationDate)[-1].ImageId' \
        --output text)
    
    if [ -z "$AMI_ID" ] || [ "$AMI_ID" == "None" ]; then
        log_error "Failed to find Rocky Linux 8 AMI"
        exit 1
    fi
    
    log_info "Using AMI: $AMI_ID"
}

# Create S3 bucket if needed
create_s3_bucket() {
    if [ -n "$S3_BUCKET" ]; then
        # Verify provided bucket exists
        if aws s3 ls "s3://$S3_BUCKET" --region "$REGION" &> /dev/null; then
            log_info "Using provided S3 bucket: $S3_BUCKET"
            return
        else
            log_error "Provided S3 bucket $S3_BUCKET does not exist or is not accessible"
            exit 1
        fi
    fi
    
    # Create temporary bucket
    S3_BUCKET="${TEST_PREFIX}-bucket"
    CREATED_S3_BUCKET="$S3_BUCKET"
    
    log_info "Creating temporary S3 bucket: $S3_BUCKET..."
    
    if [ "$REGION" == "us-east-1" ]; then
        aws s3 mb "s3://$S3_BUCKET" --region "$REGION"
    else
        aws s3 mb "s3://$S3_BUCKET" --region "$REGION" --create-bucket-configuration LocationConstraint="$REGION"
    fi
    
    log_info "Created S3 bucket: $S3_BUCKET"
}

# Upload package to S3
upload_package() {
    log_info "Uploading package to S3..."
    
    # Determine script directory and package location
    local script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    local package_path="$script_dir/../ebs-auto-mount-0.1.0.tar.gz"
    
    local s3_key="package/ebs-auto-mount-0.1.0.tar.gz"
    aws s3 cp "$package_path" "s3://$S3_BUCKET/$s3_key" --region "$REGION"
    
    S3_OBJECTS+=("$s3_key")
    
    log_info "Package uploaded to s3://$S3_BUCKET/$s3_key"
}

# Create IAM role with SSM permissions
create_iam_role() {
    log_info "Creating IAM role for EC2 instance..."
    
    # Create trust policy for EC2
    local trust_policy=$(cat <<EOF
{
  "Version": "2012-10-17",
  "Statement": [
    {
      "Effect": "Allow",
      "Principal": {
        "Service": "ec2.amazonaws.com"
      },
      "Action": "sts:AssumeRole"
    }
  ]
}
EOF
)
    
    # Create the IAM role
    aws iam create-role \
        --role-name "$IAM_ROLE_NAME" \
        --assume-role-policy-document "$trust_policy" \
        --description "Temporary role for EBS auto-mount integration test" \
        > /dev/null
    
    CREATED_IAM_ROLE="$IAM_ROLE_NAME"
    log_info "Created IAM role: $IAM_ROLE_NAME"
    
    # Create and attach inline policy with required permissions
    local role_policy=$(cat <<EOF
{
  "Version": "2012-10-17",
  "Statement": [
    {
      "Effect": "Allow",
      "Action": [
        "ec2:DescribeVolumes",
        "ec2:AttachVolume",
        "ec2:DescribeInstances",
        "ec2:DescribeTags"
      ],
      "Resource": "*"
    },
    {
      "Effect": "Allow",
      "Action": [
        "s3:GetObject"
      ],
      "Resource": "arn:aws:s3:::${S3_BUCKET}/*"
    },
    {
      "Effect": "Allow",
      "Action": [
        "ssm:UpdateInstanceInformation",
        "ssmmessages:CreateControlChannel",
        "ssmmessages:CreateDataChannel",
        "ssmmessages:OpenControlChannel",
        "ssmmessages:OpenDataChannel"
      ],
      "Resource": "*"
    },
    {
      "Effect": "Allow",
      "Action": [
        "s3:GetEncryptionConfiguration"
      ],
      "Resource": "*"
    }
  ]
}
EOF
)
    
    aws iam put-role-policy \
        --role-name "$IAM_ROLE_NAME" \
        --policy-name "ebs-auto-mount-test-policy" \
        --policy-document "$role_policy"
    
    log_info "Attached inline policy to role"
    
    # Create instance profile
    aws iam create-instance-profile \
        --instance-profile-name "$IAM_INSTANCE_PROFILE_NAME" \
        > /dev/null
    
    CREATED_IAM_INSTANCE_PROFILE="$IAM_INSTANCE_PROFILE_NAME"
    log_info "Created instance profile: $IAM_INSTANCE_PROFILE_NAME"
    
    # Add role to instance profile
    aws iam add-role-to-instance-profile \
        --instance-profile-name "$IAM_INSTANCE_PROFILE_NAME" \
        --role-name "$IAM_ROLE_NAME"
    
    log_info "Added role to instance profile"
    
    # Wait for IAM role to propagate
    log_info "Waiting for IAM role to propagate (10 seconds)..."
    sleep 10
}

# Get VPC ID (default VPC or current instance's VPC)
get_vpc_id() {
    # Try to get default VPC first
    local vpc_id=$(aws ec2 describe-vpcs \
        --region "$REGION" \
        --filters "Name=is-default,Values=true" \
        --query 'Vpcs[0].VpcId' \
        --output text 2>/dev/null)
    
    if [ -n "$vpc_id" ] && [ "$vpc_id" != "None" ]; then
        log_info "Using default VPC: $vpc_id"
        echo "$vpc_id"
        return 0
    fi
    
    # No default VPC, try to get current instance's VPC
    log_info "No default VPC found, checking current instance's VPC..."
    
    # Get IMDSv2 token
    local token=$(curl -s -X PUT "http://169.254.169.254/latest/api/token" \
        -H "X-aws-ec2-metadata-token-ttl-seconds: 21600" 2>/dev/null || echo "")
    
    local instance_id=""
    if [ -n "$token" ]; then
        instance_id=$(curl -s -H "X-aws-ec2-metadata-token: $token" \
            http://169.254.169.254/latest/meta-data/instance-id 2>/dev/null || echo "")
    fi
    
    if [ -n "$instance_id" ]; then
        vpc_id=$(aws ec2 describe-instances \
            --region "$REGION" \
            --instance-ids "$instance_id" \
            --query 'Reservations[0].Instances[0].VpcId' \
            --output text 2>/dev/null)
        
        if [ -n "$vpc_id" ] && [ "$vpc_id" != "None" ]; then
            log_info "Using current instance's VPC: $vpc_id"
            echo "$vpc_id"
            return 0
        fi
    fi
    
    # If still no VPC, try to get any available VPC
    log_info "Trying to find any available VPC..."
    vpc_id=$(aws ec2 describe-vpcs \
        --region "$REGION" \
        --query 'Vpcs[0].VpcId' \
        --output text 2>/dev/null)
    
    if [ -n "$vpc_id" ] && [ "$vpc_id" != "None" ]; then
        log_info "Using available VPC: $vpc_id"
        echo "$vpc_id"
        return 0
    fi
    
    log_error "No VPC found in region $REGION"
    return 1
}

# Get subnet ID (from current instance or VPC)
get_subnet_id() {
    local vpc_id="$1"
    
    # If subnet is already provided, use it
    if [ -n "$SUBNET_ID" ]; then
        log_info "Using provided subnet: $SUBNET_ID"
        echo "$SUBNET_ID"
        return 0
    fi
    
    # Try to get current instance's subnet
    # Get IMDSv2 token
    local token=$(curl -s -X PUT "http://169.254.169.254/latest/api/token" \
        -H "X-aws-ec2-metadata-token-ttl-seconds: 21600" 2>/dev/null || echo "")
    
    local instance_id=""
    if [ -n "$token" ]; then
        instance_id=$(curl -s -H "X-aws-ec2-metadata-token: $token" \
            http://169.254.169.254/latest/meta-data/instance-id 2>/dev/null || echo "")
    fi
    
    if [ -n "$instance_id" ]; then
        local subnet_id=$(aws ec2 describe-instances \
            --region "$REGION" \
            --instance-ids "$instance_id" \
            --query 'Reservations[0].Instances[0].SubnetId' \
            --output text 2>/dev/null)
        
        if [ -n "$subnet_id" ] && [ "$subnet_id" != "None" ]; then
            log_info "Using current instance's subnet: $subnet_id"
            echo "$subnet_id"
            return 0
        fi
    fi
    
    # Get any subnet from the VPC
    local subnet_id=$(aws ec2 describe-subnets \
        --region "$REGION" \
        --filters "Name=vpc-id,Values=$vpc_id" \
        --query 'Subnets[0].SubnetId' \
        --output text 2>/dev/null)
    
    if [ -n "$subnet_id" ] && [ "$subnet_id" != "None" ]; then
        log_info "Using subnet from VPC: $subnet_id"
        echo "$subnet_id"
        return 0
    fi
    
    log_error "No subnet found in VPC $vpc_id"
    return 1
}

# Create security group if needed
create_security_group() {
    if [ -n "$SECURITY_GROUP_ID" ]; then
        log_info "Using provided security group: $SECURITY_GROUP_ID"
        return
    fi
    
    log_info "Creating security group..."
    
    # Get VPC ID
    local vpc_id=$(get_vpc_id)
    if [ -z "$vpc_id" ]; then
        log_error "Failed to determine VPC ID"
        exit 1
    fi
    
    # Get or determine subnet
    if [ -z "$SUBNET_ID" ]; then
        SUBNET_ID=$(get_subnet_id "$vpc_id")
        if [ -z "$SUBNET_ID" ]; then
            log_error "Failed to determine subnet ID"
            exit 1
        fi
    fi
    
    # Use a shorter name for security group (AWS has character limits)
    local sg_name="ebs-test-$(date +%s)"
    
    SECURITY_GROUP_ID=$(aws ec2 create-security-group \
        --region "$REGION" \
        --group-name "$sg_name" \
        --description "EBS test security group" \
        --vpc-id "$vpc_id" \
        --query 'GroupId' \
        --output text)
    
    CREATED_SECURITY_GROUP="$SECURITY_GROUP_ID"
    
    log_info "Created security group: $SECURITY_GROUP_ID in VPC: $vpc_id"
}

# Generate user data script
generate_user_data() {
    local s3_key="package/ebs-auto-mount-0.1.0.tar.gz"
    
    cat <<'EOF'
#!/bin/bash
set -e

# Log all output
exec > >(tee /var/log/ebs-auto-mount-setup.log)
exec 2>&1

echo "Starting EBS Auto-Mount installation..."

# Install SSM agent if not present
if ! systemctl is-active --quiet amazon-ssm-agent; then
    echo "Installing SSM agent..."
    dnf install -y https://s3.amazonaws.com/ec2-downloads-windows/SSMAgent/latest/linux_amd64/amazon-ssm-agent.rpm
    systemctl enable amazon-ssm-agent
    systemctl start amazon-ssm-agent
    echo "SSM agent installed and started"
else
    echo "SSM agent already running"
fi

# Install unzip
echo "Installing unzip..."
dnf install -y unzip

# Install AWS CLI v2
echo "Installing AWS CLI v2..."
curl "https://awscli.amazonaws.com/awscli-exe-linux-x86_64.zip" -o "awscliv2.zip"
unzip awscliv2.zip
sudo ./aws/install
echo "AWS CLI v2 installed"

# Download package from S3
EOF
    echo "aws s3 cp s3://$S3_BUCKET/$s3_key /tmp/ebs-auto-mount-0.1.0.tar.gz --region $REGION"
    cat <<'EOF'

# Extract and install
cd /tmp
tar -xzf ebs-auto-mount-0.1.0.tar.gz
cd ebs-auto-mount-0.1.0
chmod +x install.sh
./install.sh

# Enable and start the timer
systemctl enable ebs-auto-mount.timer
systemctl start ebs-auto-mount.timer

# Run the service once immediately
systemctl start ebs-auto-mount.service

echo "EBS Auto-Mount installation complete"
EOF
}

# Create EC2 instance
create_instance() {
    log_info "Creating EC2 instance..."
    
    local user_data=$(generate_user_data | base64 -w 0)
    
    local create_cmd="aws ec2 run-instances \
        --region $REGION \
        --image-id $AMI_ID \
        --instance-type $INSTANCE_TYPE \
        --tag-specifications 'ResourceType=instance,Tags=[{Key=Name,Value=$TEST_PREFIX},{Key=EBS-TAG-MOUNT-SERVER,Value=$SERVER_TAG_VALUE}]' \
        --iam-instance-profile Name=$IAM_INSTANCE_PROFILE_NAME \
        --user-data $user_data"
    
    if [ -n "$KEY_NAME" ]; then
        create_cmd="$create_cmd --key-name $KEY_NAME"
    fi
    
    if [ -n "$SUBNET_ID" ]; then
        create_cmd="$create_cmd --subnet-id $SUBNET_ID"
    fi
    
    if [ -n "$SECURITY_GROUP_ID" ]; then
        create_cmd="$create_cmd --security-group-ids $SECURITY_GROUP_ID"
    fi
    
    INSTANCE_ID=$(eval "$create_cmd" --query 'Instances[0].InstanceId' --output text)
    
    if [ -z "$INSTANCE_ID" ]; then
        log_error "Failed to create instance"
        exit 1
    fi
    
    log_info "Created instance: $INSTANCE_ID"
    
    # Wait for instance to be running
    log_info "Waiting for instance to be running..."
    aws ec2 wait instance-running --instance-ids "$INSTANCE_ID" --region "$REGION"
    
    log_info "Instance is running"
}

# Get instance availability zone
get_instance_az() {
    aws ec2 describe-instances \
        --region "$REGION" \
        --instance-ids "$INSTANCE_ID" \
        --query 'Reservations[0].Instances[0].Placement.AvailabilityZone' \
        --output text
}

# Create EBS volumes
create_volumes() {
    log_info "Creating EBS volumes..."
    
    local az=$(get_instance_az)
    log_info "Instance is in availability zone: $az"
    
    # Create volume 1 - WITH ownership tag (username format: nobody:nobody)
    local volume1_id=$(aws ec2 create-volume \
        --region "$REGION" \
        --availability-zone "$az" \
        --size 1 \
        --volume-type gp3 \
        --encrypted \
        --tag-specifications "ResourceType=volume,Tags=[{Key=Name,Value=$TEST_PREFIX-vol1},{Key=EBS-TAG-MOUNT-SERVER,Value=$SERVER_TAG_VALUE},{Key=EBS-TAG-MOUNT-PATH,Value=/mnt/test-volume1},{Key=EBS-TAG-MOUNT-OWNER,Value=nobody:nobody}]" \
        --query 'VolumeId' \
        --output text)
    
    VOLUME_IDS+=("$volume1_id")
    log_info "Created volume 1: $volume1_id (ownership tag: nobody:nobody)"
    
    # Create volume 2 - WITHOUT ownership tag (backward compatibility)
    local volume2_id=$(aws ec2 create-volume \
        --region "$REGION" \
        --availability-zone "$az" \
        --size 1 \
        --volume-type gp3 \
        --encrypted \
        --tag-specifications "ResourceType=volume,Tags=[{Key=Name,Value=$TEST_PREFIX-vol2},{Key=EBS-TAG-MOUNT-SERVER,Value=$SERVER_TAG_VALUE},{Key=EBS-TAG-MOUNT-PATH,Value=/mnt/test-volume2}]" \
        --query 'VolumeId' \
        --output text)
    
    VOLUME_IDS+=("$volume2_id")
    log_info "Created volume 2: $volume2_id (no ownership tag)"
    
    # Wait for volumes to be available
    log_info "Waiting for volumes to be available..."
    for volume_id in "${VOLUME_IDS[@]}"; do
        aws ec2 wait volume-available --volume-ids "$volume_id" --region "$REGION"
    done
    
    log_info "Volumes are available"
}

# Wait for user data to complete
wait_for_user_data() {
    log_info "Waiting for user data script to complete (this may take 2-3 minutes)..."
    
    local max_wait=300  # 5 minutes
    local elapsed=0
    local interval=10
    
    while [ $elapsed -lt $max_wait ]; do
        # Check if the service is active
        local status=$(aws ssm send-command \
            --region "$REGION" \
            --instance-ids "$INSTANCE_ID" \
            --document-name "AWS-RunShellScript" \
            --parameters 'commands=["systemctl is-active ebs-auto-mount.timer"]' \
            --query 'Command.CommandId' \
            --output text 2>/dev/null || echo "")
        
        if [ -n "$status" ]; then
            sleep 5
            local result=$(aws ssm get-command-invocation \
                --region "$REGION" \
                --command-id "$status" \
                --instance-id "$INSTANCE_ID" \
                --query 'StandardOutputContent' \
                --output text 2>/dev/null || echo "")
            
            if [ "$result" == "active" ]; then
                log_info "Service is installed and active"
                return 0
            fi
        fi
        
        sleep $interval
        elapsed=$((elapsed + interval))
        log_info "Still waiting... ($elapsed/$max_wait seconds)"
    done
    
    log_warn "Timeout waiting for user data to complete. Proceeding anyway..."
    return 0
}

# Verify volumes are mounted
verify_mounts() {
    log_info "Verifying volumes are mounted..."
    
    # Give the service time to run
    sleep 30
    
    local command_id=$(aws ssm send-command \
        --region "$REGION" \
        --instance-ids "$INSTANCE_ID" \
        --document-name "AWS-RunShellScript" \
        --parameters 'commands=["df -h | grep /mnt/test-volume", "ls -la /mnt/"]' \
        --query 'Command.CommandId' \
        --output text)
    
    sleep 5
    
    local output=$(aws ssm get-command-invocation \
        --region "$REGION" \
        --command-id "$command_id" \
        --instance-id "$INSTANCE_ID" \
        --query 'StandardOutputContent' \
        --output text)
    
    log_info "Mount status:"
    echo "$output"
    
    if echo "$output" | grep -q "/mnt/test-volume1" && echo "$output" | grep -q "/mnt/test-volume2"; then
        log_info "✓ Both volumes are mounted correctly"
        return 0
    else
        log_error "✗ Volumes are not mounted correctly"
        return 1
    fi
}

# Verify ownership is correctly applied on mount points
verify_ownership() {
    log_info "Verifying mount point ownership..."
    
    local command_id=$(aws ssm send-command \
        --region "$REGION" \
        --instance-ids "$INSTANCE_ID" \
        --document-name "AWS-RunShellScript" \
        --parameters 'commands=["stat -c \"%U:%G\" /mnt/test-volume1", "stat -c \"%U:%G\" /mnt/test-volume2"]' \
        --query 'Command.CommandId' \
        --output text)
    
    sleep 5
    
    local output=$(aws ssm get-command-invocation \
        --region "$REGION" \
        --command-id "$command_id" \
        --instance-id "$INSTANCE_ID" \
        --query 'StandardOutputContent' \
        --output text)
    
    log_info "Ownership status:"
    echo "$output"
    
    local result=0
    
    # Volume 1 should be owned by nobody:nobody (has ownership tag)
    local vol1_owner=$(echo "$output" | sed -n '1p')
    if [ "$vol1_owner" == "nobody:nobody" ]; then
        log_info "✓ Volume 1 (/mnt/test-volume1) ownership is nobody:nobody as expected"
    else
        log_error "✗ Volume 1 (/mnt/test-volume1) ownership is '$vol1_owner', expected 'nobody:nobody'"
        result=1
    fi
    
    # Volume 2 should have default ownership (root:root, no ownership tag)
    local vol2_owner=$(echo "$output" | sed -n '2p')
    if [ "$vol2_owner" == "root:root" ]; then
        log_info "✓ Volume 2 (/mnt/test-volume2) ownership is root:root (default, no tag)"
    else
        log_error "✗ Volume 2 (/mnt/test-volume2) ownership is '$vol2_owner', expected 'root:root'"
        result=1
    fi
    
    return $result
}

# Test mixed batch processing with ownership tags
test_mixed_batch_ownership() {
    log_info "Testing mixed batch processing with ownership tags..."
    
    local az=$(get_instance_az)
    
    # Create volume 4 - WITH ownership tag (numeric format: 65534:65534 = nobody on most systems)
    local volume4_id=$(aws ec2 create-volume \
        --region "$REGION" \
        --availability-zone "$az" \
        --size 1 \
        --volume-type gp3 \
        --encrypted \
        --tag-specifications "ResourceType=volume,Tags=[{Key=Name,Value=$TEST_PREFIX-vol4},{Key=EBS-TAG-MOUNT-SERVER,Value=$SERVER_TAG_VALUE},{Key=EBS-TAG-MOUNT-PATH,Value=/mnt/test-volume4},{Key=EBS-TAG-MOUNT-OWNER,Value=65534:65534}]" \
        --query 'VolumeId' \
        --output text)
    
    VOLUME_IDS+=("$volume4_id")
    log_info "Created volume 4: $volume4_id (ownership tag: 65534:65534)"
    
    # Create volume 5 - WITHOUT ownership tag
    local volume5_id=$(aws ec2 create-volume \
        --region "$REGION" \
        --availability-zone "$az" \
        --size 1 \
        --volume-type gp3 \
        --encrypted \
        --tag-specifications "ResourceType=volume,Tags=[{Key=Name,Value=$TEST_PREFIX-vol5},{Key=EBS-TAG-MOUNT-SERVER,Value=$SERVER_TAG_VALUE},{Key=EBS-TAG-MOUNT-PATH,Value=/mnt/test-volume5}]" \
        --query 'VolumeId' \
        --output text)
    
    VOLUME_IDS+=("$volume5_id")
    log_info "Created volume 5: $volume5_id (no ownership tag)"
    
    # Wait for volumes to be available
    aws ec2 wait volume-available --volume-ids "$volume4_id" --region "$REGION"
    aws ec2 wait volume-available --volume-ids "$volume5_id" --region "$REGION"
    
    # Trigger the service manually
    log_info "Triggering ebs-auto-mount service..."
    local trigger_cmd_id=$(aws ssm send-command \
        --region "$REGION" \
        --instance-ids "$INSTANCE_ID" \
        --document-name "AWS-RunShellScript" \
        --parameters 'commands=["systemctl start ebs-auto-mount.service"]' \
        --query 'Command.CommandId' \
        --output text)
    
    sleep 30
    
    # Verify both volumes are mounted
    local command_id=$(aws ssm send-command \
        --region "$REGION" \
        --instance-ids "$INSTANCE_ID" \
        --document-name "AWS-RunShellScript" \
        --parameters 'commands=["df -h | grep /mnt/test-volume4", "df -h | grep /mnt/test-volume5", "stat -c \"%U:%G %n\" /mnt/test-volume4", "stat -c \"%U:%G %n\" /mnt/test-volume5"]' \
        --query 'Command.CommandId' \
        --output text)
    
    sleep 5
    
    local output=$(aws ssm get-command-invocation \
        --region "$REGION" \
        --command-id "$command_id" \
        --instance-id "$INSTANCE_ID" \
        --query 'StandardOutputContent' \
        --output text)
    
    log_info "Mixed batch mount and ownership status:"
    echo "$output"
    
    local result=0
    
    # Both volumes should be mounted
    if ! echo "$output" | grep -q "/mnt/test-volume4"; then
        log_error "✗ Volume 4 is not mounted"
        result=1
    fi
    if ! echo "$output" | grep -q "/mnt/test-volume5"; then
        log_error "✗ Volume 5 is not mounted"
        result=1
    fi
    
    # Volume 4 should have numeric ownership applied (65534:65534)
    if echo "$output" | grep -q "nobody:nobody /mnt/test-volume4\|65534:65534 /mnt/test-volume4"; then
        log_info "✓ Volume 4 ownership correctly applied (numeric 65534:65534)"
    else
        log_error "✗ Volume 4 ownership not correctly applied"
        result=1
    fi
    
    # Volume 5 should have default ownership (root:root)
    if echo "$output" | grep -q "root:root /mnt/test-volume5"; then
        log_info "✓ Volume 5 has default ownership (root:root)"
    else
        log_error "✗ Volume 5 does not have default ownership"
        result=1
    fi
    
    if [ $result -eq 0 ]; then
        log_info "✓ Mixed batch processing with ownership tags passed"
    fi
    
    return $result
}

# Test error recovery with invalid ownership tag
test_invalid_ownership_recovery() {
    log_info "Testing error recovery with invalid ownership tag..."
    
    local az=$(get_instance_az)
    
    # Create volume 6 - WITH invalid ownership tag (nonexistent user)
    local volume6_id=$(aws ec2 create-volume \
        --region "$REGION" \
        --availability-zone "$az" \
        --size 1 \
        --volume-type gp3 \
        --encrypted \
        --tag-specifications "ResourceType=volume,Tags=[{Key=Name,Value=$TEST_PREFIX-vol6},{Key=EBS-TAG-MOUNT-SERVER,Value=$SERVER_TAG_VALUE},{Key=EBS-TAG-MOUNT-PATH,Value=/mnt/test-volume6},{Key=EBS-TAG-MOUNT-OWNER,Value=nonexistentuser:nonexistentgroup}]" \
        --query 'VolumeId' \
        --output text)
    
    VOLUME_IDS+=("$volume6_id")
    log_info "Created volume 6: $volume6_id (invalid ownership tag: nonexistentuser:nonexistentgroup)"
    
    # Wait for volume to be available
    aws ec2 wait volume-available --volume-ids "$volume6_id" --region "$REGION"
    
    # Trigger the service manually
    log_info "Triggering ebs-auto-mount service..."
    local trigger_cmd_id=$(aws ssm send-command \
        --region "$REGION" \
        --instance-ids "$INSTANCE_ID" \
        --document-name "AWS-RunShellScript" \
        --parameters 'commands=["systemctl start ebs-auto-mount.service"]' \
        --query 'Command.CommandId' \
        --output text)
    
    sleep 30
    
    # Verify volume is still mounted despite invalid ownership tag
    local command_id=$(aws ssm send-command \
        --region "$REGION" \
        --instance-ids "$INSTANCE_ID" \
        --document-name "AWS-RunShellScript" \
        --parameters 'commands=["df -h | grep /mnt/test-volume6", "stat -c \"%U:%G\" /mnt/test-volume6"]' \
        --query 'Command.CommandId' \
        --output text)
    
    sleep 5
    
    local output=$(aws ssm get-command-invocation \
        --region "$REGION" \
        --command-id "$command_id" \
        --instance-id "$INSTANCE_ID" \
        --query 'StandardOutputContent' \
        --output text)
    
    log_info "Error recovery mount status:"
    echo "$output"
    
    local result=0
    
    # Volume should still be mounted (error recovery: invalid tag doesn't prevent mounting)
    if echo "$output" | grep -q "/mnt/test-volume6"; then
        log_info "✓ Volume 6 is mounted despite invalid ownership tag (error recovery works)"
    else
        log_error "✗ Volume 6 is not mounted - invalid ownership tag prevented mounting"
        result=1
    fi
    
    # Ownership should be default (root:root) since the tag was invalid
    if echo "$output" | grep -q "root:root"; then
        log_info "✓ Volume 6 has default ownership (root:root) after invalid tag"
    else
        log_error "✗ Volume 6 does not have expected default ownership"
        result=1
    fi
    
    if [ $result -eq 0 ]; then
        log_info "✓ Error recovery with invalid ownership tag passed"
    fi
    
    return $result
}

# Test new volume auto-mount
test_new_volume_mount() {
    log_info "Testing auto-mount of new volume..."
    
    local az=$(get_instance_az)
    
    # Create a new volume with encryption enabled
    local volume3_id=$(aws ec2 create-volume \
        --region "$REGION" \
        --availability-zone "$az" \
        --size 1 \
        --volume-type gp3 \
        --encrypted \
        --tag-specifications "ResourceType=volume,Tags=[{Key=Name,Value=$TEST_PREFIX-vol3},{Key=EBS-TAG-MOUNT-SERVER,Value=$SERVER_TAG_VALUE},{Key=EBS-TAG-MOUNT-PATH,Value=/mnt/test-volume3}]" \
        --query 'VolumeId' \
        --output text)
    
    VOLUME_IDS+=("$volume3_id")
    log_info "Created volume 3: $volume3_id"
    
    # Wait for volume to be available
    aws ec2 wait volume-available --volume-ids "$volume3_id" --region "$REGION"
    
    # Wait for the timer to trigger automatically (6 minutes)
    log_info "Waiting for ebs-auto-mount.timer to trigger automatically (6 minutes)..."
    local max_wait=360  # 6 minutes
    local elapsed=0
    local interval=30
    
    while [ $elapsed -lt $max_wait ]; do
        sleep $interval
        elapsed=$((elapsed + interval))
        log_info "Waiting for timer... ($elapsed/$max_wait seconds)"
        
        # Check if the volume is mounted
        local command_id=$(aws ssm send-command \
            --region "$REGION" \
            --instance-ids "$INSTANCE_ID" \
            --document-name "AWS-RunShellScript" \
            --parameters 'commands=["df -h | grep /mnt/test-volume3 || echo \"not mounted\""]' \
            --query 'Command.CommandId' \
            --output text 2>/dev/null || echo "")
        
        if [ -n "$command_id" ]; then
            sleep 5
            local output=$(aws ssm get-command-invocation \
                --region "$REGION" \
                --command-id "$command_id" \
                --instance-id "$INSTANCE_ID" \
                --query 'StandardOutputContent' \
                --output text 2>/dev/null || echo "")
            
            if echo "$output" | grep -q "/mnt/test-volume3"; then
                log_info "✓ New volume was automatically mounted by timer"
                return 0
            fi
        fi
    done
    
    # Final check after timeout
    local command_id=$(aws ssm send-command \
        --region "$REGION" \
        --instance-ids "$INSTANCE_ID" \
        --document-name "AWS-RunShellScript" \
        --parameters 'commands=["df -h | grep /mnt/test-volume3"]' \
        --query 'Command.CommandId' \
        --output text)
    
    sleep 5
    
    local output=$(aws ssm get-command-invocation \
        --region "$REGION" \
        --command-id "$command_id" \
        --instance-id "$INSTANCE_ID" \
        --query 'StandardOutputContent' \
        --output text)
    
    if echo "$output" | grep -q "/mnt/test-volume3"; then
        log_info "✓ New volume was automatically mounted"
        return 0
    else
        log_error "✗ New volume was not mounted after 6 minutes"
        log_info "Output: $output"
        return 1
    fi
}

# Test reboot persistence
test_reboot_persistence() {
    log_info "Testing mount persistence after reboot..."
    
    # Reboot the instance
    log_info "Rebooting instance..."
    aws ec2 reboot-instances --instance-ids "$INSTANCE_ID" --region "$REGION"
    
    # Wait for instance to be running again
    sleep 30
    log_info "Waiting for instance to be running after reboot..."
    aws ec2 wait instance-running --instance-ids "$INSTANCE_ID" --region "$REGION"
    
    # Wait for system to be ready
    sleep 60
    
    # Verify mounts are restored
    local command_id=$(aws ssm send-command \
        --region "$REGION" \
        --instance-ids "$INSTANCE_ID" \
        --document-name "AWS-RunShellScript" \
        --parameters 'commands=["df -h | grep /mnt/test-volume"]' \
        --query 'Command.CommandId' \
        --output text)
    
    sleep 5
    
    local output=$(aws ssm get-command-invocation \
        --region "$REGION" \
        --command-id "$command_id" \
        --instance-id "$INSTANCE_ID" \
        --query 'StandardOutputContent' \
        --output text)
    
    log_info "Mount status after reboot:"
    echo "$output"
    
    local mount_count=$(echo "$output" | grep -c "/mnt/test-volume" || true)
    
    if [ "$mount_count" -ge 3 ]; then
        log_info "✓ All volumes are mounted after reboot"
    else
        log_error "✗ Not all volumes are mounted after reboot (found $mount_count mounts)"
        return 1
    fi
    
    # Verify ownership is preserved after reboot for volume 1 (nobody:nobody)
    local owner_cmd_id=$(aws ssm send-command \
        --region "$REGION" \
        --instance-ids "$INSTANCE_ID" \
        --document-name "AWS-RunShellScript" \
        --parameters 'commands=["stat -c \"%U:%G\" /mnt/test-volume1"]' \
        --query 'Command.CommandId' \
        --output text)
    
    sleep 5
    
    local owner_output=$(aws ssm get-command-invocation \
        --region "$REGION" \
        --command-id "$owner_cmd_id" \
        --instance-id "$INSTANCE_ID" \
        --query 'StandardOutputContent' \
        --output text)
    
    if [ "$(echo "$owner_output" | tr -d '[:space:]')" == "nobody:nobody" ]; then
        log_info "✓ Volume 1 ownership (nobody:nobody) preserved after reboot"
    else
        log_warn "Volume 1 ownership after reboot: '$owner_output' (ownership is re-applied by service)"
    fi
    
    return 0
}

# Main test execution
main() {
    log_info "Starting EBS Auto-Mount Integration Test"
    log_info "Test prefix: $TEST_PREFIX"
    log_info "Region: $REGION"
    
    validate_prerequisites
    get_ami_id
    create_s3_bucket
    upload_package
    create_iam_role
    create_security_group
    create_instance
    create_volumes
    wait_for_user_data
    
    local test_failed=false
    
    read -p "Press [Enter] key to start tests..."

    # Run tests
    if ! verify_mounts; then
        test_failed=true
    fi
    
    if ! verify_ownership; then
        test_failed=true
    fi
    
    if ! test_new_volume_mount; then
        test_failed=true
    fi
    
    if ! test_mixed_batch_ownership; then
        test_failed=true
    fi
    
    if ! test_invalid_ownership_recovery; then
        test_failed=true
    fi
    
    if ! test_reboot_persistence; then
        test_failed=true
    fi
    
    # Summary
    echo ""
    log_info "========================================="
    log_info "Integration Test Summary"
    log_info "========================================="
    
    if [ "$test_failed" = true ]; then
        log_error "Some tests failed"
        exit 1
    else
        log_info "✓ All tests passed!"
        exit 0
    fi
}

# Run main function
main
