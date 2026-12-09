# Cheap alarms for the single-instance deployment. No dashboards, no agents:
# three standard-resolution metric alarms and an optional SNS email topic.

variable "name_prefix" {
  description = "Resource name prefix, e.g. browspriv-522412052856-staging."
  type        = string
}

variable "instance_id" {
  description = "EC2 instance whose status check and CPU are alarmed."
  type        = string
}

variable "distribution_id" {
  description = "CloudFront distribution whose 5xx rate is alarmed. Empty disables that alarm (static-only stacks)."
  type        = string
  default     = ""
}

variable "alarm_alert_emails" {
  description = "Addresses subscribed to the alarm SNS topics. Empty creates the alarms without notifications (they are still visible in the console)."
  type        = list(string)
  default     = []
}

variable "cpu_alarm_threshold" {
  description = "Average CPUUtilization percentage that raises the CPU alarm."
  type        = number
  default     = 80
}

variable "error_rate_threshold" {
  description = "CloudFront 5xx error percentage that raises the error-rate alarm."
  type        = number
  default     = 5
}
