# S3 buckets for browsPriv: the static site (served by CloudFront) and the
# published index artifacts (read by the API instance). Both are private.

variable "name_prefix" {
  description = "Resource name prefix, e.g. browspriv-522412052856-staging."
  type        = string
}

variable "force_destroy" {
  description = "Allow destroying non-empty buckets (true for disposable staging)."
  type        = bool
  default     = false
}
