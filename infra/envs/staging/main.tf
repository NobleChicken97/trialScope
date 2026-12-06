# Staging stack: one small instance, S3 + CloudFront for the static site,
# short-retention logs and a budget alarm. Tags come from provider default_tags.

variable "env" {
  description = "Environment name; also the Env tag."
  type        = string
  default     = "staging"
}

variable "budget_alert_emails" {
  description = "Addresses for the monthly budget alarm. Empty disables notifications."
  type        = list(string)
  default     = []
}

variable "api_ingress_cidrs" {
  description = "CIDRs allowed to reach the API on 8080."
  type        = list(string)
  default     = ["0.0.0.0/0"]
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
  api_ingress_cidrs    = var.api_ingress_cidrs
  artifacts_bucket_arn = module.storage.artifacts_bucket_arn
  log_group_arn        = module.monitoring.log_group_arn
  user_data = templatefile("${path.module}/user_data.sh.tftpl", {
    artifacts_bucket = module.storage.artifacts_bucket_id
  })
}

module "cdn" {
  source = "../../modules/cdn"

  name_prefix                   = local.name_prefix
  s3_bucket_id                  = module.storage.site_bucket_id
  s3_bucket_arn                 = module.storage.site_bucket_arn
  s3_bucket_regional_domain_name = module.storage.site_bucket_regional_domain_name
  api_origin_domain             = module.compute.public_dns
}
