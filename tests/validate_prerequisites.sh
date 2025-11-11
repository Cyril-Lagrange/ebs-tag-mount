#!/bin/bash

# Validation script for integration test prerequisites
# This checks if all requirements are met before running the actual test

# Color codes
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m'

CHECKS_PASSED=0
CHECKS_FAILED=0

check_pass() {
    echo -e "${GREEN}✓${NC} $1"
    CHECKS_PASSED=$((CHECKS_PASSED + 1))
}

check_fail() {
    echo -e "${RED}✗${NC} $1"
    CHECKS_FAILED=$((CHECKS_FAILED + 1))
}

check_warn() {
    echo -e "${YELLOW}⚠${NC} $1"
}

echo "Validating Integration Test Prerequisites"
echo "=========================================="
echo ""

# Check 1: AWS CLI
if command -v aws &> /dev/null; then
    check_pass "AWS CLI is installed"
else
    check_fail "AWS CLI is not installed"
fi

# Check 2: AWS Credentials
if aws sts get-caller-identity &> /dev/null; then
    check_pass "AWS credentials are configured"
    ACCOUNT_ID=$(aws sts get-caller-identity --query Account --output text)
    echo "  Account ID: $ACCOUNT_ID"
else
    check_fail "AWS credentials are not configured or invalid"
fi

# Check 3: Package exists
PACKAGE_PATH=""
if [ -f "../ebs-auto-mount-0.1.0.tar.gz" ]; then
    PACKAGE_PATH="../ebs-auto-mount-0.1.0.tar.gz"
elif [ -f "ebs-auto-mount-0.1.0.tar.gz" ]; then
    PACKAGE_PATH="ebs-auto-mount-0.1.0.tar.gz"
fi

if [ -n "$PACKAGE_PATH" ]; then
    check_pass "Package found: $PACKAGE_PATH"
    SIZE=$(du -h "$PACKAGE_PATH" | cut -f1)
    echo "  Package size: $SIZE"
else
    check_fail "Package not found"
    echo "  Run './build-package.sh' from project root"
    echo "  Expected location: ../ebs-auto-mount-0.1.0.tar.gz (when run from tests/)"
    echo "  Or: ebs-auto-mount-0.1.0.tar.gz (when run from project root)"
fi

# Check 4: Required AWS permissions (basic check)
echo ""
echo "Checking AWS Permissions..."

if aws ec2 describe-instances --max-items 1 &> /dev/null; then
    check_pass "EC2 permissions (describe-instances)"
else
    check_fail "EC2 permissions missing"
fi

if aws s3 ls &> /dev/null; then
    check_pass "S3 permissions (list-buckets)"
else
    check_fail "S3 permissions missing"
fi

if aws iam get-user &> /dev/null 2>&1 || aws iam list-roles --max-items 1 &> /dev/null; then
    check_pass "IAM permissions (basic access)"
else
    check_warn "IAM permissions may be limited (this might be okay)"
fi

# Check 5: Region configuration
REGION="${AWS_REGION:-us-east-1}"
echo ""
echo "Configuration:"
echo "  Region: $REGION"

# Check if Rocky Linux AMI is available
echo ""
echo "Checking Rocky Linux 8 AMI availability..."
AMI_ID=$(aws ec2 describe-images \
    --region "$REGION" \
    --owners 792107900819 \
    --filters "Name=name,Values=Rocky-8-EC2-Base-*.x86_64" \
          "Name=state,Values=available" \
    --query 'sort_by(Images, &CreationDate)[-1].ImageId' \
    --output text 2>/dev/null)

if [ -n "$AMI_ID" ] && [ "$AMI_ID" != "None" ]; then
    check_pass "Rocky Linux 8 AMI found: $AMI_ID"
else
    check_warn "Rocky Linux 8 AMI not found in $REGION (you can specify AMI_ID manually)"
fi

# Check 6: VPC configuration
echo ""
echo "Checking VPC configuration..."

# Try default VPC first
VPC_ID=$(aws ec2 describe-vpcs \
    --region "$REGION" \
    --filters "Name=is-default,Values=true" \
    --query 'Vpcs[0].VpcId' \
    --output text 2>/dev/null)

if [ -n "$VPC_ID" ] && [ "$VPC_ID" != "None" ]; then
    check_pass "Default VPC found: $VPC_ID"
else
    # Try current instance's VPC
    INSTANCE_ID=$(curl -s http://169.254.169.254/latest/meta-data/instance-id 2>/dev/null || echo "")
    
    if [ -n "$INSTANCE_ID" ]; then
        VPC_ID=$(aws ec2 describe-instances \
            --region "$REGION" \
            --instance-ids "$INSTANCE_ID" \
            --query 'Reservations[0].Instances[0].VpcId' \
            --output text 2>/dev/null)
        
        if [ -n "$VPC_ID" ] && [ "$VPC_ID" != "None" ]; then
            check_pass "Current instance's VPC found: $VPC_ID"
        else
            # Try any VPC
            VPC_ID=$(aws ec2 describe-vpcs \
                --region "$REGION" \
                --query 'Vpcs[0].VpcId' \
                --output text 2>/dev/null)
            
            if [ -n "$VPC_ID" ] && [ "$VPC_ID" != "None" ]; then
                check_pass "Available VPC found: $VPC_ID"
            else
                check_fail "No VPC found in region $REGION"
            fi
        fi
    else
        # Not running on EC2, try any VPC
        VPC_ID=$(aws ec2 describe-vpcs \
            --region "$REGION" \
            --query 'Vpcs[0].VpcId' \
            --output text 2>/dev/null)
        
        if [ -n "$VPC_ID" ] && [ "$VPC_ID" != "None" ]; then
            check_pass "Available VPC found: $VPC_ID"
        else
            check_fail "No VPC found in region $REGION"
        fi
    fi
fi

# Summary
echo ""
echo "=========================================="
echo "Summary:"
echo "  Passed: $CHECKS_PASSED"
echo "  Failed: $CHECKS_FAILED"
echo ""

if [ $CHECKS_FAILED -eq 0 ]; then
    echo -e "${GREEN}✓ All checks passed! Ready to run integration tests.${NC}"
    echo ""
    echo "Run the test with:"
    echo "  ./integration_test.sh"
    exit 0
else
    echo -e "${RED}✗ Some checks failed. Please fix the issues above.${NC}"
    exit 1
fi
