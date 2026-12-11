terraform {
  required_providers {
    aws = {
      source = "hashicorp/aws"
      # CloudFront certificates must be created in us-east-1.
      configuration_aliases = [aws.us_east_1]
    }
  }
}
