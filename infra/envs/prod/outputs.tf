output "site_url" {
  description = "CloudFront URL of the static frontend."
  value       = "https://${module.cdn.distribution_domain_name}"
}

output "site_bucket" {
  description = "S3 bucket that holds the static frontend."
  value       = module.storage.site_bucket_id
}

output "distribution_id" {
  description = "CloudFront distribution id (for cache invalidations)."
  value       = module.cdn.distribution_id
}

output "server_public_ip" {
  description = "Public IPv4 of the API instance (SSM is the supported shell path)."
  value       = module.compute.public_ip
}

output "instance_id" {
  description = "EC2 instance id for SSM Session Manager."
  value       = module.compute.instance_id
}
