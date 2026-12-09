output "instance_status_alarm_name" {
  description = "Name of the EC2 status-check alarm."
  value       = aws_cloudwatch_metric_alarm.instance_status.alarm_name
}

output "cpu_alarm_name" {
  description = "Name of the CPU alarm."
  value       = aws_cloudwatch_metric_alarm.cpu.alarm_name
}

output "cloudfront_5xx_alarm_name" {
  description = "Name of the CloudFront 5xx alarm (created in us-east-1), or empty when no distribution is wired."
  value       = try(aws_cloudwatch_metric_alarm.cloudfront_5xx[0].alarm_name, "")
}

output "sns_topic_arns" {
  description = "SNS topics that receive alarm notifications (empty until alarm_alert_emails is set)."
  value = concat(
    aws_sns_topic.regional[*].arn,
    aws_sns_topic.cloudfront[*].arn,
  )
}
