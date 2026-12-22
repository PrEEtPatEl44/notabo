# syntax=docker/dockerfile:1
# porridge-server: one image for self-hosting (docker compose) and AWS Lambda.
# On Lambda, the Lambda Web Adapter extension turns invocations into HTTP
# requests; anywhere else it stays idle and the server listens on $PORT.

FROM rust:1-bookworm AS build
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --locked --release -p porridge-server --features aws \
 && cp target/release/porridge-server /porridge-server

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=public.ecr.aws/awsguru/aws-lambda-adapter:1.1.0 /lambda-adapter /opt/extensions/lambda-adapter
COPY --from=build /porridge-server /usr/local/bin/porridge-server
ENV PORT=8080 \
    RUST_LOG=info \
    AWS_LWA_READINESS_CHECK_PATH=/healthz \
    AWS_LWA_INVOKE_MODE=response_stream
EXPOSE 8080
# The base image starts in /home/nonroot, which only its own user can open.
# Lambda runs as another user and would fail with ProcessPermissionDenied.
WORKDIR /
USER nonroot
ENTRYPOINT ["/usr/local/bin/porridge-server"]
