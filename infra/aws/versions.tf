terraform {
  required_version = ">= 1.6"
  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.0"
    }
  }
  # State is local (git-ignored). Move it to S3 if more than one person deploys.
}

provider "aws" {
  profile = var.aws_profile
  region  = var.region
  default_tags {
    tags = { Project = "porridge", ManagedBy = "terraform" }
  }
}
