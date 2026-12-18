variable "aws_profile" {
  description = "AWS CLI profile to deploy with."
  type        = string
  default     = "personal"
}

variable "region" {
  type    = string
  default = "us-east-1"
}

variable "name" {
  description = "Name for the Lambda function, ECR repository, role and log group."
  type        = string
  default     = "porridge-server"
}

variable "image_tag" {
  description = "Tag of the porridge-server image in ECR to run."
  type        = string
  default     = "latest"
}

variable "ssm_prefix" {
  description = "SSM Parameter Store path holding the secrets (deepgram-api-key, openrouter-api-key, google-client-id, google-client-secret, allowed-emails, session-secret, device-tokens)."
  type        = string
  default     = "/porridge"
}

variable "memory_mb" {
  type    = number
  default = 256
}

variable "timeout_seconds" {
  description = "Longest request, including a streamed chat answer."
  type        = number
  default     = 300
}

variable "reserved_concurrency" {
  description = "Cap on concurrent executions, to bound cost if a session or device token leaks. null = no cap (new accounts often can't reserve any)."
  type        = number
  default     = null
}

variable "log_retention_days" {
  type    = number
  default = 14
}
