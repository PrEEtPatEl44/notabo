output "server_url" {
  description = "Set this as the Porridge server URL in the app."
  value       = trimsuffix(aws_lambda_function_url.server.function_url, "/")
}

output "ecr_repository_url" {
  value = aws_ecr_repository.server.repository_url
}
