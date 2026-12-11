variable "name_prefix" {
  description = "Resource name prefix, e.g. browspriv-522412052856-staging."
  type        = string
}

variable "domain_name" {
  description = "Fully qualified hostname to serve, e.g. trialScope.noblechicken.me."
  type        = string
}

variable "enable_alias" {
  description = "Set true only after the DNS validation records exist at the provider. Until then the certificate is requested and its records are output, but CloudFront keeps the default certificate."
  type        = bool
  default     = false
}
