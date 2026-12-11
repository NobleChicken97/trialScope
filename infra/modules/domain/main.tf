# Custom domain for the CloudFront distribution.
#
# Two-stage on purpose: the certificate is created and its DNS validation
# records are OUTPUT for the operator to add at their DNS provider (this
# project's domain is on Namecheap, not Route 53). Only once those records are
# live does `enable_alias` get switched on and the distribution take the
# alternate domain name. That keeps `terraform apply` from blocking for up to
# 30 minutes waiting on a record only a human can create.
#
# The certificate MUST live in us-east-1: CloudFront only accepts ACM
# certificates from that region, regardless of where the rest of the stack is.

resource "aws_acm_certificate" "this" {
  provider = aws.us_east_1

  domain_name       = var.domain_name
  validation_method = "DNS"

  lifecycle {
    create_before_destroy = true
  }

  tags = {
    Name = "${var.name_prefix}-cert"
  }
}

# Only created when the operator has confirmed the validation records exist.
resource "aws_acm_certificate_validation" "this" {
  provider = aws.us_east_1

  count = var.enable_alias ? 1 : 0

  certificate_arn         = aws_acm_certificate.this.arn
  validation_record_fqdns = [for dvo in aws_acm_certificate.this.domain_validation_options : dvo.resource_record_name]

  timeouts {
    create = "45m"
  }
}
