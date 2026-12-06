terraform {
  required_version = ">= 1.10" # use_lockfile

  required_providers {
    kind = {
      source  = "tehcyx/kind"
      version = "~> 0.13"
    }
    helm = {
      source  = "hashicorp/helm"
      version = "~> 3.3"
    }
  }

  # moto stands in for AWS. Locking is S3-native (If-None-Match), no DynamoDB.
  backend "s3" {
    bucket = "waity-tofu-state"
    key    = "cluster/terraform.tfstate"
    region = "us-east-1"

    access_key = "test"
    secret_key = "test"

    use_lockfile   = true
    use_path_style = true

    endpoints = {
      s3 = "http://127.0.0.1:4566"
    }

    skip_credentials_validation = true
    skip_metadata_api_check     = true
    skip_requesting_account_id  = true
    skip_region_validation      = true
  }
}
