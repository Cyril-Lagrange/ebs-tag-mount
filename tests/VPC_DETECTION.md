# VPC Detection Logic

## Overview

The integration test script includes intelligent VPC and subnet detection to work in various AWS environments, including those without a default VPC.

## Detection Flow

### VPC Detection

The script attempts to find a VPC in the following order:

1. **Default VPC** (preferred)
   - Looks for VPC with `is-default=true` flag
   - Most common in new AWS accounts
   - Command: `aws ec2 describe-vpcs --filters "Name=is-default,Values=true"`

2. **Current Instance's VPC** (if running on EC2)
   - Queries EC2 metadata service for current instance ID
   - Gets VPC ID from the current instance
   - Useful when running tests from an EC2 instance
   - Commands:
     ```bash
     curl http://169.254.169.254/latest/meta-data/instance-id
     aws ec2 describe-instances --instance-ids <instance-id>
     ```

3. **Any Available VPC** (fallback)
   - Selects the first available VPC in the region
   - Last resort option
   - Command: `aws ec2 describe-vpcs`

### Subnet Detection

Once a VPC is identified, the script finds a subnet:

1. **Provided Subnet** (if `SUBNET_ID` is set)
   - Uses the explicitly provided subnet
   - Skips automatic detection

2. **Current Instance's Subnet** (if running on EC2)
   - Uses the same subnet as the current instance
   - Ensures network compatibility

3. **Any Subnet in VPC** (fallback)
   - Selects the first available subnet in the VPC
   - Command: `aws ec2 describe-subnets --filters "Name=vpc-id,Values=<vpc-id>"`

## Use Cases

### Scenario 1: Standard AWS Account with Default VPC
```bash
# No configuration needed
./integration_test.sh
```
**Result**: Uses default VPC and any subnet within it.

### Scenario 2: Production Account without Default VPC
```bash
# Running from an EC2 instance in a custom VPC
./integration_test.sh
```
**Result**: Uses the current instance's VPC and subnet.

### Scenario 3: Custom VPC from Local Machine
```bash
# Specify subnet manually
export SUBNET_ID="subnet-12345678"
./integration_test.sh
```
**Result**: Uses the VPC containing the specified subnet.

### Scenario 4: Multiple VPCs, No Default
```bash
# Script will use the first available VPC
./integration_test.sh
```
**Result**: Uses any available VPC and subnet.

## Environment Variables

Override automatic detection with these variables:

```bash
# Specify subnet (VPC will be inferred)
export SUBNET_ID="subnet-12345678"

# Specify security group (must be in the same VPC)
export SECURITY_GROUP_ID="sg-12345678"

# Specify region
export AWS_REGION="us-west-2"
```

## Error Handling

### No VPC Found
```
[ERROR] No VPC found in region us-east-1
```
**Solution**: 
- Verify you have VPCs in the region
- Check AWS credentials have EC2 permissions
- Specify a subnet manually: `export SUBNET_ID="subnet-xxxxx"`

### No Subnet Found
```
[ERROR] No subnet found in VPC vpc-12345678
```
**Solution**:
- Verify the VPC has subnets
- Create a subnet in the VPC
- Specify a subnet manually: `export SUBNET_ID="subnet-xxxxx"`

### VPC/Subnet Mismatch
```
[ERROR] Subnet subnet-xxxxx is not in VPC vpc-xxxxx
```
**Solution**:
- Ensure SUBNET_ID and SECURITY_GROUP_ID are in the same VPC
- Let the script auto-detect both

## Logging

The script logs VPC detection steps:

```
[INFO] Creating security group...
[INFO] Using default VPC: vpc-12345678
[INFO] Using subnet from VPC: subnet-87654321
[INFO] Created security group: sg-abcdef12 in VPC: vpc-12345678
```

Or when running from EC2:

```
[INFO] Creating security group...
[INFO] No default VPC found, checking current instance's VPC...
[INFO] Using current instance's VPC: vpc-12345678
[INFO] Using current instance's subnet: subnet-87654321
[INFO] Created security group: sg-abcdef12 in VPC: vpc-12345678
```

## Best Practices

1. **Let the script auto-detect** - Works in most scenarios
2. **Run from EC2** - Automatically uses the same network environment
3. **Specify subnet for control** - When you need specific network configuration
4. **Check validation script** - Run `./validate_prerequisites.sh` to verify VPC setup

## Troubleshooting

### Check Available VPCs
```bash
aws ec2 describe-vpcs --region us-east-1
```

### Check Subnets in a VPC
```bash
aws ec2 describe-subnets --filters "Name=vpc-id,Values=vpc-12345678"
```

### Check Current Instance's VPC (if on EC2)
```bash
INSTANCE_ID=$(curl -s http://169.254.169.254/latest/meta-data/instance-id)
aws ec2 describe-instances --instance-ids $INSTANCE_ID \
  --query 'Reservations[0].Instances[0].[VpcId,SubnetId]' \
  --output table
```

### Verify Security Group VPC
```bash
aws ec2 describe-security-groups --group-ids sg-12345678 \
  --query 'SecurityGroups[0].VpcId' \
  --output text
```

## Technical Details

### Metadata Service
The script uses the EC2 instance metadata service (IMDS) to detect if it's running on EC2:
- Endpoint: `http://169.254.169.254/latest/meta-data/`
- Timeout: 1 second (implicit in curl)
- No authentication required (instance-local only)

### AWS API Calls
VPC detection makes these API calls:
1. `ec2:DescribeVpcs` - Find VPCs
2. `ec2:DescribeInstances` - Get current instance details
3. `ec2:DescribeSubnets` - Find subnets in VPC

### Fallback Chain
```
Default VPC → Current Instance VPC → Any VPC → Error
     ↓              ↓                    ↓
Provided Subnet → Current Instance Subnet → Any Subnet → Error
```

## Examples

### Example 1: Auto-detection Success
```bash
$ ./integration_test.sh
[INFO] Creating security group...
[INFO] Using default VPC: vpc-0a1b2c3d
[INFO] Using subnet from VPC: subnet-4e5f6g7h
[INFO] Created security group: sg-8i9j0k1l in VPC: vpc-0a1b2c3d
```

### Example 2: Running from EC2
```bash
$ ./integration_test.sh
[INFO] Creating security group...
[INFO] No default VPC found, checking current instance's VPC...
[INFO] Using current instance's VPC: vpc-custom123
[INFO] Using current instance's subnet: subnet-custom456
[INFO] Created security group: sg-test789 in VPC: vpc-custom123
```

### Example 3: Manual Override
```bash
$ export SUBNET_ID="subnet-production"
$ ./integration_test.sh
[INFO] Creating security group...
[INFO] Using default VPC: vpc-0a1b2c3d
[INFO] Using provided subnet: subnet-production
[INFO] Created security group: sg-8i9j0k1l in VPC: vpc-0a1b2c3d
```

## Security Considerations

- The script only reads VPC/subnet information, never modifies existing VPCs
- Security groups are created with minimal permissions (no ingress rules)
- All created resources are tagged with the test prefix for easy identification
- Automatic cleanup removes all created security groups

## Future Enhancements

Potential improvements:
- [ ] Support for VPC peering scenarios
- [ ] IPv6 subnet detection
- [ ] Multi-AZ subnet selection
- [ ] VPC endpoint detection for private subnets
- [ ] Network ACL validation
