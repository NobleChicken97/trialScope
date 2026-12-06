output "site_bucket_id" {
  description = "Name of the static-site bucket."
  value       = aws_s3_bucket.site.id
}

output "site_bucket_arn" {
  description = "ARN of the static-site bucket."
  value       = aws_s3_bucket.site.arn
}

output "site_bucket_regional_domain_name" {
  description = "Regional domain name used as the CloudFront origin."
  value       = aws_s3_bucket.site.bucket_regional_domain_name
}

output "artifacts_bucket_id" {
  description = "Name of the index-artifact bucket."
  value       = aws_s3_bucket.artifacts.id
}

output "artifacts_bucket_arn" {
  description = "ARN of the index-artifact bucket."
  value       = aws_s3_bucket.artifacts.arn
}
