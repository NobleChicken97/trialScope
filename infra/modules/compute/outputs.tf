output "instance_id" {
  description = "EC2 instance id (target for SSM Session Manager)."
  value       = aws_instance.server.id
}

output "public_ip" {
  description = "Public IPv4 of the API instance."
  value       = aws_instance.server.public_ip
}

output "public_dns" {
  description = "Public DNS name of the API instance (CloudFront API origin)."
  value       = aws_instance.server.public_dns
}

output "private_ip" {
  description = "Private IPv4 of the API instance."
  value       = aws_instance.server.private_ip
}

output "security_group_id" {
  description = "Security group attached to the instance."
  value       = aws_security_group.server.id
}

output "vpc_id" {
  description = "VPC that hosts the instance."
  value       = aws_vpc.this.id
}

output "iam_role_arn" {
  description = "Instance role ARN."
  value       = aws_iam_role.instance.arn
}
