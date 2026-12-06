# Cost guardrails and short-retention logs.

variable "name_prefix" {
  description = "Resource name prefix, e.g. browspriv-522412052856-staging."
  type        = string
}

variable "env" {
  description = "Environment name (staging or prod); used in the log group name."
  type        = string
}

variable "log_retention_days" {
  description = "CloudWatch log retention. Keep it short: logs are a known cost trap (PRD 4.3)."
  type        = number
  default     = 7
}

variable "budget_limit_usd" {
  description = "Monthly AWS budget in USD for the budget alarm."
  type        = number
  default     = 10
}

variable "budget_alert_emails" {
  description = "Addresses notified by the budget alarm. Empty list creates the budget without notifications."
  type        = list(string)
  default     = []
}
