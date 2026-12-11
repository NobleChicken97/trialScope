output "certificate_arn" {
  description = "ARN of the requested certificate (us-east-1)."
  value       = aws_acm_certificate.this.arn
}

output "certificate_status" {
  description = "Validation status of the certificate."
  value       = aws_acm_certificate.this.status
}

output "validation_records" {
  description = "Add these at the DNS provider to validate the certificate: one CNAME per entry."
  value = [
    for dvo in aws_acm_certificate.this.domain_validation_options : {
      name  = dvo.resource_record_name
      type  = dvo.resource_record_type
      value = dvo.resource_record_value
    }
  ]
}

output "validated_certificate_arn" {
  description = "Certificate ARN once validated; null until enable_alias is true."
  value       = try(aws_acm_certificate_validation.this[0].certificate_arn, null)
}
