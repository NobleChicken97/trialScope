# Staging stack: one small instance, S3 + CloudFront for the static site,
# short-retention logs and a budget alarm. Tags come from provider default_tags.

variable "env" {
  description = "Environment name; also the Env tag."
  type        = string
  default     = "staging"
}

variable "domain_name" {
  description = "Custom hostname to serve, e.g. trialScope.noblechicken.me. Empty keeps the default CloudFront domain."
  type        = string
  default     = ""
}

variable "enable_custom_domain" {
  description = "Set true only after the ACM DNS validation records exist at the DNS provider (Namecheap). Until then the certificate is requested and its records are output."
  type        = bool
  default     = false
}

variable "budget_alert_emails" {
  description = "Addresses for the monthly budget alarm. Empty disables notifications."
  type        = list(string)
  default     = []
}

variable "alarm_alert_emails" {
  description = "Addresses subscribed to the CloudWatch alarm topics. Empty creates the alarms without notifications."
  type        = list(string)
  default     = []
}

variable "operator_debug_cidr" {
  description = "Optional CIDR allowed to reach the API origin on 8080 directly, for debugging. Empty keeps 8080 reachable only from CloudFront."
  type        = string
  default     = ""
}

locals {
  name_prefix = "browspriv-522412052856-${var.env}"
}

provider "aws" {
  region = "ap-south-1"

  default_tags {
    tags = {
      Project = "browsPriv"
      Env     = var.env
    }
  }
}

# CloudFront publishes its metrics only in us-east-1, so its 5xx alarm (and the
# SNS topic it notifies) must be created there.
provider "aws" {
  alias  = "us_east_1"
  region = "us-east-1"

  default_tags {
    tags = {
      Project = "browsPriv"
      Env     = var.env
    }
  }
}

module "storage" {
  source = "../../modules/storage"

  name_prefix = local.name_prefix

  # Staging is disposable; `terraform destroy` should not fail on leftovers.
  force_destroy = true
}

module "monitoring" {
  source = "../../modules/monitoring"

  name_prefix         = local.name_prefix
  env                 = var.env
  budget_limit_usd    = 5
  budget_alert_emails = var.budget_alert_emails
}

module "compute" {
  source = "../../modules/compute"

  name_prefix          = local.name_prefix
  instance_type        = "t3.micro"
  operator_debug_cidr  = var.operator_debug_cidr
  artifacts_bucket_arn = module.storage.artifacts_bucket_arn
  log_group_arn        = module.monitoring.log_group_arn
  user_data = templatefile("${path.module}/user_data.sh.tftpl", {
    artifacts_bucket = module.storage.artifacts_bucket_id
  })
}

module "cdn" {
  source = "../../modules/cdn"

  name_prefix                    = local.name_prefix
  s3_bucket_id                   = module.storage.site_bucket_id
  s3_bucket_arn                  = module.storage.site_bucket_arn
  s3_bucket_regional_domain_name = module.storage.site_bucket_regional_domain_name
  api_origin_domain              = module.compute.public_dns

  domain_aliases      = var.enable_custom_domain && var.domain_name != "" ? [var.domain_name] : []
  acm_certificate_arn = var.enable_custom_domain ? module.domain.validated_certificate_arn : ""
}

module "domain" {
  source = "../../modules/domain"

  providers = {
    aws.us_east_1 = aws.us_east_1
  }

  name_prefix  = local.name_prefix
  domain_name  = var.domain_name != "" ? var.domain_name : "example.invalid"
  enable_alias = var.enable_custom_domain && var.domain_name != ""
}

output "custom_domain" {
  description = "Custom hostname once enabled, else empty."
  value       = var.enable_custom_domain ? var.domain_name : ""
}

output "certificate_validation_records" {
  description = "Add these CNAMEs at the DNS provider to validate the certificate."
  value       = module.domain.validation_records
}

output "certificate_status" {
  description = "ACM certificate status (PENDING_VALIDATION until the records are live)."
  value       = module.domain.certificate_status
}

# Created last: it reads ids from compute and cdn, and nothing depends on it.
module "alarms" {
  source = "../../modules/alarms"

  providers = {
    aws           = aws
    aws.us_east_1 = aws.us_east_1
  }

  name_prefix        = local.name_prefix
  instance_id        = module.compute.instance_id
  distribution_id    = module.cdn.distribution_id
  alarm_alert_emails = var.alarm_alert_emails
}
