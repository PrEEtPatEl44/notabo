# Deploy porridge-server to AWS

What this creates in the `personal` profile's account (us-east-1 by default):

| Resource | Purpose |
|---|---|
| ECR repository `porridge-server` | Holds the server image (keeps the 10 newest) |
| Lambda function `porridge-server` (arm64, 256 MB) | Runs the image through the Lambda Web Adapter |
| Function URL (`RESPONSE_STREAM`) | Public HTTPS endpoint; the server checks device tokens itself |
| IAM role | Logs, plus read-only access to `/porridge/*` in SSM |
| CloudWatch log group | 14-day retention |

**Cost:** well under $1/month for one person. Token requests and short chats
fit in Lambda's free tier, SSM standard parameters are free, and the image is
a few tens of MB in ECR.

**Secrets** live in SSM Parameter Store as SecureStrings. You create them with
the AWS CLI, so their values never pass through Terraform or its state file.

> The `personal` profile currently signs in as the account **root** user.
> Consider an IAM Identity Center admin role for day-to-day deploys.

## First deploy

Run from the repository root unless noted. Needs Docker and Terraform
(`brew install terraform`, or `docker run hashicorp/terraform`).

```sh
# 1. Create the image registry first (the function needs an image to exist)
cd infra/aws
terraform init
terraform apply -target=aws_ecr_repository.server
cd ../..

# 2. Store the secrets (prompts keep them out of shell history)
read -rs DG && aws ssm put-parameter --profile personal --name /porridge/deepgram-api-key   --type SecureString --value "$DG" && unset DG
read -rs OR && aws ssm put-parameter --profile personal --name /porridge/openrouter-api-key --type SecureString --value "$OR" && unset OR
cargo run -q -p porridge-server -- new-device-token laptop   # keep the token for the app
aws ssm put-parameter --profile personal --name /porridge/device-tokens --type SecureString --value "laptop:<hash printed above>"

# 3. Build and push the image (the first build takes several minutes)
REPO=$(terraform -chdir=infra/aws output -raw ecr_repository_url)
aws ecr get-login-password --profile personal --region us-east-1 | docker login --username AWS --password-stdin "${REPO%%/*}"
docker build --platform linux/arm64 -t "$REPO:latest" .
docker push "$REPO:latest"

# 4. Create everything else
terraform -chdir=infra/aws apply
curl "$(terraform -chdir=infra/aws output -raw server_url)/healthz"   # → ok
```

The Deepgram key needs the **Member** role or higher, or token requests fail
with a 503 that says so.

**Bound the cost of a leaked device token:** create the server's OpenRouter key
with a credit limit (OpenRouter supports per-key limits and expiry), and
consider `-var reserved_concurrency=2` once your account's Lambda concurrency
quota allows reserving it.

## Updating

```sh
docker build --platform linux/arm64 -t "$REPO:latest" . && docker push "$REPO:latest"
aws lambda update-function-code --profile personal --function-name porridge-server --image-uri "$REPO:latest"
```

Secrets are read when a new Lambda instance starts. After changing one in
SSM, force a fresh start by running `update-function-code` as above.

## Adding or revoking a device

Edit `/porridge/device-tokens` (comma-separated `name:hash` entries), then
force a fresh start as above.

## Removing everything

```sh
terraform -chdir=infra/aws destroy   # the ECR repo must be empty first
aws ssm delete-parameters --profile personal --names /porridge/deepgram-api-key /porridge/openrouter-api-key /porridge/device-tokens
```
