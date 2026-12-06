# Staging environment: disposable, same topology as prod, smaller budget.
# Nothing is deployed yet - CP12 owns the first deploy (docs/checkpoints.md).

terraform {
  required_version = ">= 1.6"

  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = ">= 5.40, < 7.0"
    }
  }

  # Remote state with DynamoDB locking. The bucket and lock table must exist
  # before `terraform init`; create them once with approval (infra/README.md).
  backend "s3" {
    bucket         = "browspriv-tfstate-522412052856"
    key            = "staging/terraform.tfstate"
    region         = "ap-south-1"
    dynamodb_table = "browspriv-tfstate-lock"
    encrypt        = true
  }
}
