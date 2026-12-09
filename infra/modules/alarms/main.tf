# Three cheap CloudWatch alarms for a single-instance deployment, plus an
# optional SNS topic so an alarm can actually reach a human.
#
# Why a separate module: the monitoring module owns the log group that the
# compute module needs, so monitoring cannot depend on the instance it would
# alarm on (that is a cycle). This module is created last and reads ids only.
#
# Two regions are involved:
#   * EC2 metrics (status check, CPU) are regional, so those alarms live in the
#     stack's region with the regional SNS topic.
#   * CloudFront publishes its metrics only in us-east-1, and an alarm action
#     must target an SNS topic in the alarm's own region, so the 5xx alarm and
#     its topic live in us-east-1. CloudFront 5xx is the only live 5xx signal
#     today: the instance ships no logs yet, so a Logs metric filter and alarm
#     would never fire (audit debt #5).
#
# Cost: standard-resolution alarms are $0.10 each per month and SNS email is
# within the free tier, so the whole module is well under $0.50/month.

data "aws_caller_identity" "current" {}

locals {
  notify = length(var.alarm_alert_emails) > 0
}

# --- Notification: regional topic (status check, CPU) -----------------------

resource "aws_sns_topic" "regional" {
  count = local.notify ? 1 : 0
  name  = "${var.name_prefix}-alarms"

  tags = { Name = "${var.name_prefix}-alarms" }
}

data "aws_iam_policy_document" "regional" {
  count = local.notify ? 1 : 0

  statement {
    sid       = "AllowCloudWatchAlarmsToPublish"
    actions   = ["sns:Publish"]
    resources = [aws_sns_topic.regional[0].arn]

    principals {
      type        = "Service"
      identifiers = ["cloudwatch.amazonaws.com"]
    }

    # Confused-deputy guard: only alarm actions from this account may publish.
    condition {
      test     = "StringEquals"
      variable = "aws:SourceAccount"
      values   = [data.aws_caller_identity.current.account_id]
    }
  }
}

resource "aws_sns_topic_policy" "regional" {
  count  = local.notify ? 1 : 0
  arn    = aws_sns_topic.regional[0].arn
  policy = data.aws_iam_policy_document.regional[0].json
}

resource "aws_sns_topic_subscription" "regional_email" {
  for_each = local.notify ? toset(var.alarm_alert_emails) : toset([])

  topic_arn = aws_sns_topic.regional[0].arn
  protocol  = "email"
  endpoint  = each.value
}

# --- Notification: us-east-1 topic (CloudFront 5xx) -------------------------

resource "aws_sns_topic" "cloudfront" {
  count    = local.notify && var.distribution_id != "" ? 1 : 0
  provider = aws.us_east_1
  name     = "${var.name_prefix}-alarms-cloudfront"

  tags = { Name = "${var.name_prefix}-alarms-cloudfront" }
}

data "aws_iam_policy_document" "cloudfront" {
  count    = local.notify && var.distribution_id != "" ? 1 : 0
  provider = aws.us_east_1

  statement {
    sid       = "AllowCloudWatchAlarmsToPublish"
    actions   = ["sns:Publish"]
    resources = [aws_sns_topic.cloudfront[0].arn]

    principals {
      type        = "Service"
      identifiers = ["cloudwatch.amazonaws.com"]
    }

    condition {
      test     = "StringEquals"
      variable = "aws:SourceAccount"
      values   = [data.aws_caller_identity.current.account_id]
    }
  }
}

resource "aws_sns_topic_policy" "cloudfront" {
  count    = local.notify && var.distribution_id != "" ? 1 : 0
  provider = aws.us_east_1
  arn      = aws_sns_topic.cloudfront[0].arn
  policy   = data.aws_iam_policy_document.cloudfront[0].json
}

resource "aws_sns_topic_subscription" "cloudfront_email" {
  for_each = local.notify && var.distribution_id != "" ? toset(var.alarm_alert_emails) : toset([])

  provider  = aws.us_east_1
  topic_arn = aws_sns_topic.cloudfront[0].arn
  protocol  = "email"
  endpoint  = each.value
}

# --- Alarms -----------------------------------------------------------------

# Instance AND system status checks, combined. Two consecutive one-minute
# failures: the API is unreachable or the hypervisor is unhappy. Missing data
# means the instance disappeared, so that breaches too.
resource "aws_cloudwatch_metric_alarm" "instance_status" {
  alarm_name          = "${var.name_prefix}-instance-status-check"
  alarm_description   = "EC2 instance or system status check failed for 2 minutes: the API is down or unreachable."
  namespace           = "AWS/EC2"
  metric_name         = "StatusCheckFailed"
  dimensions          = { InstanceId = var.instance_id }
  statistic           = "Maximum"
  period              = 60
  evaluation_periods  = 2
  datapoints_to_alarm = 2
  threshold           = 1
  comparison_operator = "GreaterThanOrEqualToThreshold"
  treat_missing_data  = "breaching"

  alarm_actions = aws_sns_topic.regional[*].arn
  ok_actions    = aws_sns_topic.regional[*].arn
}

# Sustained CPU, not a spike: three 5-minute averages above the threshold. A
# t3.micro on a BM25 API should idle near zero; 80% for 15 minutes means a
# runaway query, a reload loop or a noisy neighbour in the burst credits.
resource "aws_cloudwatch_metric_alarm" "cpu" {
  alarm_name          = "${var.name_prefix}-cpu-high"
  alarm_description   = "Average CPU above ${var.cpu_alarm_threshold}% for 15 minutes."
  namespace           = "AWS/EC2"
  metric_name         = "CPUUtilization"
  dimensions          = { InstanceId = var.instance_id }
  statistic           = "Average"
  period              = 300
  evaluation_periods  = 3
  datapoints_to_alarm = 3
  threshold           = var.cpu_alarm_threshold
  comparison_operator = "GreaterThanThreshold"
  treat_missing_data  = "notBreaching"

  alarm_actions = aws_sns_topic.regional[*].arn
  ok_actions    = aws_sns_topic.regional[*].arn
}

# 5xx rate at the edge: CloudFront counts origin 5xx (the API answering 500)
# and edge errors together, so this is the closest thing to an error-rate SLO
# without shipping logs. Two 5-minute periods above the threshold, and missing
# data (no traffic) is not a breach.
resource "aws_cloudwatch_metric_alarm" "cloudfront_5xx" {
  count    = var.distribution_id == "" ? 0 : 1
  provider = aws.us_east_1

  alarm_name          = "${var.name_prefix}-cloudfront-5xx-rate"
  alarm_description   = "CloudFront 5xx error rate above ${var.error_rate_threshold}% for 10 minutes."
  namespace           = "AWS/CloudFront"
  metric_name         = "5xxErrorRate"
  dimensions          = { DistributionId = var.distribution_id, Region = "Global" }
  statistic           = "Average"
  period              = 300
  evaluation_periods  = 2
  datapoints_to_alarm = 2
  threshold           = var.error_rate_threshold
  comparison_operator = "GreaterThanThreshold"
  treat_missing_data  = "notBreaching"

  alarm_actions = aws_sns_topic.cloudfront[*].arn
  ok_actions    = aws_sns_topic.cloudfront[*].arn
}
