# CloudFront distribution for the static frontend, reading the private site
# bucket through an Origin Access Control. No custom domain or ACM certificate:
# the default CloudFront domain keeps the design free of Route 53 costs
# (PRD 15.2).

resource "aws_cloudfront_origin_access_control" "site" {
  name                              = "${var.name_prefix}-site"
  description                       = "OAC for the browsPriv static site bucket"
  origin_access_control_origin_type = "s3"
  signing_behavior                  = "always"
  signing_protocol                  = "sigv4"
}

data "aws_cloudfront_cache_policy" "optimized" {
  name = "Managed-CachingOptimized"
}

data "aws_cloudfront_cache_policy" "disabled" {
  name = "Managed-CachingDisabled"
}

data "aws_cloudfront_origin_request_policy" "all_viewer" {
  name = "Managed-AllViewer"
}

# Security response headers for the static site.
#
# The CSP is written against what the current Vite build actually emits: one
# external module script and one external stylesheet from `/assets`, no inline
# <script>, no external font or image URL, and every API call same-origin under
# `/api`. `style-src` keeps `'unsafe-inline'` because React writes `style="..."`
# attributes; `script-src 'self'` is strict. `frame-ancestors 'none'` is the
# modern replacement for `X-Frame-Options: DENY`.
#
# HSTS is sent on the CloudFront domain only (there is no custom domain yet);
# include_subdomains is harmless there and correct once a domain is attached.
resource "aws_cloudfront_response_headers_policy" "site" {
  name    = "${var.name_prefix}-security-headers"
  comment = "HSTS, nosniff, referrer policy and a conservative CSP for the static site."

  security_headers_config {
    strict_transport_security {
      access_control_max_age_sec = 31536000
      include_subdomains         = true
      preload                    = false
      override                   = true
    }

    content_type_options {
      override = true
    }

    referrer_policy {
      referrer_policy = "strict-origin-when-cross-origin"
      override        = true
    }

    content_security_policy {
      content_security_policy = local.content_security_policy
      override                = true
    }
  }
}

locals {
  # One CSP for the whole document. Keep it in step with the Vite build: a new
  # inline script, an external font, or a third-party API call needs a change
  # here, and the browser console will say so first.
  content_security_policy = join("; ", [
    "default-src 'self'",
    "base-uri 'self'",
    "object-src 'none'",
    "script-src 'self'",
    "style-src 'self' 'unsafe-inline'",
    "img-src 'self' data:",
    "connect-src 'self'",
    "frame-ancestors 'none'",
    "form-action 'self'",
  ])
}

# SPA routing belongs to the site behavior only. A distribution-wide
# custom_error_response used to rewrite 403/404 to index.html, which also
# changed API 404s into HTML 200s. This viewer-request function rewrites only
# extensionless paths on the default (S3) behavior; /api/* has no association,
# so its status codes reach the client unchanged. The three indexable pages have
# prerendered shells (`about/index.html`, `glossary/index.html`,
# `info/index.html`); other routes fall back to the SPA shell.
# Keep the `shells` map below in step with web/src/lib/staticRoutes.json: the
# web app and scripts/local_stack.mjs derive their route list from that file.
resource "aws_cloudfront_function" "spa_rewrite" {
  name    = "browspriv-spa-rewrite"
  runtime = "cloudfront-js-2.0"
  comment = "SPA rewrite for site behavior"
  publish = true

  code = <<-EOT
    function handler(event) {
      var request = event.request;
      var uri = request.uri.replace(/\/+$/, '') || '/';
      if (uri.startsWith('/api/')) {
        return request;
      }
      // Known routes get their prerendered shell (the SPA still hydrates);
      // anything else extensionless is a not-found page, not the home page.
      var shells = {
        '/': '/index.html',
        '/search': '/index.html',
        '/match': '/match/index.html',
        '/about': '/about/index.html',
        '/info': '/info/index.html',
        '/glossary': '/glossary/index.html'
      };
      if (shells[uri]) {
        request.uri = shells[uri];
        return request;
      }
      var last = uri.substring(uri.lastIndexOf('/') + 1);
      if (last.indexOf('.') === -1) {
        request.uri = '/404/index.html';
      }
      return request;
    }
  EOT
}

resource "aws_cloudfront_distribution" "site" {
  enabled             = true
  is_ipv6_enabled     = true
  default_root_object = "index.html"
  comment             = "${var.name_prefix} static site"
  price_class         = var.price_class

  origin {
    domain_name              = var.s3_bucket_regional_domain_name
    origin_id                = "s3-site"
    origin_access_control_id = aws_cloudfront_origin_access_control.site.id
  }

  dynamic "origin" {
    for_each = var.api_origin_domain == "" ? [] : [var.api_origin_domain]
    content {
      domain_name = origin.value
      origin_id   = "api"
      custom_origin_config {
        http_port              = 8080
        https_port             = 443
        origin_protocol_policy = "http-only"
        origin_ssl_protocols   = ["TLSv1.2"]
      }
    }
  }

  default_cache_behavior {
    allowed_methods            = ["GET", "HEAD", "OPTIONS"]
    cached_methods             = ["GET", "HEAD"]
    target_origin_id           = "s3-site"
    viewer_protocol_policy     = "redirect-to-https"
    compress                   = true
    cache_policy_id            = data.aws_cloudfront_cache_policy.optimized.id
    response_headers_policy_id = aws_cloudfront_response_headers_policy.site.id

    function_association {
      event_type   = "viewer-request"
      function_arn = aws_cloudfront_function.spa_rewrite.arn
    }
  }

  dynamic "ordered_cache_behavior" {
    for_each = var.api_origin_domain == "" ? [] : [1]
    content {
      path_pattern             = "/api/*"
      allowed_methods          = ["GET", "HEAD", "OPTIONS", "PUT", "POST", "PATCH", "DELETE"]
      cached_methods           = ["GET", "HEAD"]
      target_origin_id         = "api"
      viewer_protocol_policy   = "https-only"
      compress                 = true
      cache_policy_id          = data.aws_cloudfront_cache_policy.disabled.id
      origin_request_policy_id = data.aws_cloudfront_origin_request_policy.all_viewer.id
    }
  }

  restrictions {
    geo_restriction {
      restriction_type = "none"
    }
  }

  viewer_certificate {
    cloudfront_default_certificate = var.acm_certificate_arn == ""
    acm_certificate_arn            = var.acm_certificate_arn == "" ? null : var.acm_certificate_arn
    ssl_support_method             = var.acm_certificate_arn == "" ? null : "sni-only"
    minimum_protocol_version       = var.acm_certificate_arn == "" ? null : "TLSv1.2_2021"
  }

  aliases = var.domain_aliases
}

data "aws_iam_policy_document" "site" {
  statement {
    sid       = "AllowCloudFrontOAC"
    actions   = ["s3:GetObject"]
    resources = ["${var.s3_bucket_arn}/*"]

    principals {
      type        = "Service"
      identifiers = ["cloudfront.amazonaws.com"]
    }

    condition {
      test     = "StringEquals"
      variable = "AWS:SourceArn"
      values   = [aws_cloudfront_distribution.site.arn]
    }
  }
}

resource "aws_s3_bucket_policy" "site" {
  bucket = var.s3_bucket_id
  policy = data.aws_iam_policy_document.site.json
}
