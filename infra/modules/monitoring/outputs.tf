output "log_group_name" {
  description = "CloudWatch log group name for the server."
  value       = aws_cloudwatch_log_group.server.name
}

output "log_group_arn" {
  description = "CloudWatch log group ARN (granted to the instance role)."
  value       = aws_cloudwatch_log_group.server.arn
}

output "budget_name" {
  description = "Name of the monthly budget."
  value       = aws_budgets_budget.monthly.name
}
