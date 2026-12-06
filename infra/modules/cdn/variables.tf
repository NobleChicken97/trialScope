# CloudFront in front of the static-site bucket, cheap price class only.

variable "name_prefix" {
  description = "Resource name prefix, e.g. browspriv-522412052856-staging."
  type        = string
}

variable "s3_bucket_id" {
  description = "Static-site bucket name."
  type        = string
}

variable "s3_bucket_arn" {
  description = "Static-site bucket ARN (used in the bucket policy)."
  type        = string
}

variable "s3_bucket_regional_domain_name" {
  description = "Regional domain name of the static-site bucket."
  type        = string
}

variable "price_class" {
  description = "CloudFront price class. PriceClass_100 is the cheapest (free-tier friendly)."
  type        = string
  default     = "PriceClass_100"
}

variable "api_origin_domain" {
  description = "Public DNS of the API instance. When non-empty, /api/* is routed to it over HTTP:8080 (CloudFront terminates TLS, so the browser stays same-origin and no CORS is needed)."
  type        = string
  default     = ""
}
