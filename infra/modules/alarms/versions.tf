# The CloudFront 5xx alarm must be created in us-east-1, where CloudFront
# publishes its metrics; the caller passes that provider in as aws.us_east_1.

terraform {
  required_version = ">= 1.6"

  required_providers {
    aws = {
      source                = "hashicorp/aws"
      version               = ">= 5.40, < 7.0"
      configuration_aliases = [aws.us_east_1]
    }
  }
}
