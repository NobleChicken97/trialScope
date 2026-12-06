# One small EC2 instance for the API. No NAT gateway, no load balancer, no
# EKS: a single public subnet with an internet gateway is the whole network.

variable "name_prefix" {
  description = "Resource name prefix, e.g. browspriv-522412052856-staging."
  type        = string
}

variable "instance_type" {
  description = "Free-tier eligible instance type. Verify the eligible type in the AWS console (PRD 15.2)."
  type        = string
  default     = "t3.micro"
}

variable "vpc_cidr" {
  description = "CIDR of the dedicated VPC."
  type        = string
  default     = "10.42.0.0/16"
}

variable "public_subnet_cidr" {
  description = "CIDR of the public subnet that hosts the instance."
  type        = string
  default     = "10.42.1.0/24"
}

variable "api_ingress_cidrs" {
  description = "CIDRs allowed to reach port 8080. Tighten to the CloudFront origin-facing prefix list once the API is behind CloudFront."
  type        = list(string)
  default     = ["0.0.0.0/0"]
}

variable "root_volume_gb" {
  description = "Root EBS volume size in GiB (free tier allows 30 GiB total gp3)."
  type        = number
  default     = 10
}

variable "artifacts_bucket_arn" {
  description = "Index-artifact bucket the instance may read."
  type        = string
}

variable "log_group_arn" {
  description = "CloudWatch log group the instance may write to."
  type        = string
}

variable "user_data" {
  description = "Optional cloud-init user data (empty keeps the stock image)."
  type        = string
  default     = ""
}
