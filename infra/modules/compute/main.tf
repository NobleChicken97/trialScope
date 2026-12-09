# Single-instance compute for the API (Option A in ADR 016).
#
# Cost rules from docs/budget.md and PRD 4.3: no NAT gateway, no ALB, no EKS,
# one t3.micro-class instance, a small gp3 root volume, short log retention.
# Access is SSM Session Manager only - there is no key pair and no port 22.

data "aws_availability_zones" "available" {
  state = "available"
}

data "aws_ami" "ubuntu" {
  most_recent = true
  owners      = ["099720109477"] # Canonical

  filter {
    name   = "name"
    values = ["ubuntu/images/hvm-ssd*/ubuntu-noble-24.04-amd64-server-*"]
  }

  filter {
    name   = "virtualization-type"
    values = ["hvm"]
  }
}

# --- Network: one VPC, one public subnet, an internet gateway, no NAT --------

resource "aws_vpc" "this" {
  cidr_block           = var.vpc_cidr
  enable_dns_support   = true
  enable_dns_hostnames = true

  tags = { Name = "${var.name_prefix}-vpc" }
}

resource "aws_internet_gateway" "this" {
  vpc_id = aws_vpc.this.id

  tags = { Name = "${var.name_prefix}-igw" }
}

resource "aws_subnet" "public" {
  vpc_id                  = aws_vpc.this.id
  cidr_block              = var.public_subnet_cidr
  availability_zone       = data.aws_availability_zones.available.names[0]
  map_public_ip_on_launch = true

  tags = { Name = "${var.name_prefix}-public" }
}

resource "aws_route_table" "public" {
  vpc_id = aws_vpc.this.id

  route {
    cidr_block = "0.0.0.0/0"
    gateway_id = aws_internet_gateway.this.id
  }

  tags = { Name = "${var.name_prefix}-public" }
}

resource "aws_route_table_association" "public" {
  subnet_id      = aws_subnet.public.id
  route_table_id = aws_route_table.public.id
}

# --- Security group: 8080 in from CloudFront only, 80/443 out, nothing else --
#
# The API speaks plain HTTP on 8080 and CloudFront terminates TLS for the
# browser. Ingress is therefore limited to the AWS-managed prefix list that
# holds CloudFront's origin-facing addresses - the ranges CloudFront connects
# FROM when it fetches from a custom origin. A port scan from the internet
# sees a closed port; CloudFront still reaches the API.
# https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/LocationsOfEdgeServers.html
# For a direct check of the origin, set var.operator_debug_cidr to your own /32
# temporarily (it creates one extra rule), then clear it and re-apply.

data "aws_ec2_managed_prefix_list" "cloudfront_origin" {
  name = "com.amazonaws.global.cloudfront.origin-facing"
}

# The description is left as the original string on purpose: changing it forces
# the provider to replace the security group, and that is churn without benefit
# on a live instance. The rule descriptions below carry the detail.
resource "aws_security_group" "server" {
  name        = "${var.name_prefix}-server"
  description = "API on 8080; no SSH."
  vpc_id      = aws_vpc.this.id

  tags = { Name = "${var.name_prefix}-server" }
}

resource "aws_vpc_security_group_ingress_rule" "cloudfront_api" {
  security_group_id = aws_security_group.server.id
  description       = "HTTP API from CloudFront origin-facing addresses"
  prefix_list_id    = data.aws_ec2_managed_prefix_list.cloudfront_origin.id
  from_port         = 8080
  to_port           = 8080
  ip_protocol       = "tcp"
}

resource "aws_vpc_security_group_ingress_rule" "operator_debug" {
  for_each = toset(var.operator_debug_cidr == "" ? [] : [var.operator_debug_cidr])

  security_group_id = aws_security_group.server.id
  description       = "Temporary operator debug access to the API"
  cidr_ipv4         = each.value
  from_port         = 8080
  to_port           = 8080
  ip_protocol       = "tcp"
}

resource "aws_vpc_security_group_egress_rule" "https" {
  security_group_id = aws_security_group.server.id
  description       = "HTTPS out: SSM, S3, package mirrors"
  cidr_ipv4         = "0.0.0.0/0"
  from_port         = 443
  to_port           = 443
  ip_protocol       = "tcp"
}

resource "aws_vpc_security_group_egress_rule" "http" {
  security_group_id = aws_security_group.server.id
  description       = "HTTP out: apt mirrors"
  cidr_ipv4         = "0.0.0.0/0"
  from_port         = 80
  to_port           = 80
  ip_protocol       = "tcp"
}

# --- IAM: SSM core policy plus a scoped inline policy -----------------------

data "aws_iam_policy_document" "assume" {
  statement {
    actions = ["sts:AssumeRole"]

    principals {
      type        = "Service"
      identifiers = ["ec2.amazonaws.com"]
    }
  }
}

resource "aws_iam_role" "instance" {
  name               = "${var.name_prefix}-instance"
  description        = "EC2 role for the browsPriv API instance."
  assume_role_policy = data.aws_iam_policy_document.assume.json
}

# Required for SSM Session Manager (no SSH). AWS managed because the agent
# needs the full ssm/ssmmessages/ec2messages set.
resource "aws_iam_role_policy_attachment" "ssm" {
  role       = aws_iam_role.instance.name
  policy_arn = "arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore"
}

data "aws_iam_policy_document" "instance" {
  statement {
    sid       = "ListIndexArtifacts"
    actions   = ["s3:ListBucket"]
    resources = [var.artifacts_bucket_arn]
  }

  statement {
    sid       = "ReadIndexArtifacts"
    actions   = ["s3:GetObject"]
    resources = ["${var.artifacts_bucket_arn}/*"]
  }

  statement {
    sid       = "WriteLogs"
    actions   = ["logs:CreateLogStream", "logs:PutLogEvents"]
    resources = ["${var.log_group_arn}:*"]
  }
}

resource "aws_iam_role_policy" "instance" {
  name   = "${var.name_prefix}-instance"
  role   = aws_iam_role.instance.id
  policy = data.aws_iam_policy_document.instance.json
}

resource "aws_iam_instance_profile" "instance" {
  name = "${var.name_prefix}-instance"
  role = aws_iam_role.instance.name
}

# --- Instance ---------------------------------------------------------------

resource "aws_instance" "server" {
  ami                    = data.aws_ami.ubuntu.id
  instance_type          = var.instance_type
  subnet_id              = aws_subnet.public.id
  vpc_security_group_ids = [aws_security_group.server.id]
  iam_instance_profile   = aws_iam_instance_profile.instance.name

  # No key_name: shell access is through SSM Session Manager only.
  metadata_options {
    http_endpoint               = "enabled"
    http_tokens                 = "required" # IMDSv2 only
    http_put_response_hop_limit = 1
  }

  root_block_device {
    volume_type           = "gp3"
    volume_size           = var.root_volume_gb
    encrypted             = true
    delete_on_termination = true
  }

  user_data                   = var.user_data
  user_data_replace_on_change = true

  tags = { Name = "${var.name_prefix}-server" }
}
