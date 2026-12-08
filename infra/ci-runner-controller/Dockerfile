# Pure-Rust CI runner controller image (uses fdai-deployment-cli runner-pool-policy).
ARG RUST_BASE_IMAGE=gcr.io/distroless/cc-debian12:nonroot
FROM ${RUST_BASE_IMAGE}

WORKDIR /app
COPY target/release/fdai-deployment-cli /app/fdai-deployment-cli
COPY config/ci-runner-pools.json /app/config/ci-runner-pools.json

USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/app/fdai-deployment-cli", "--serve", "--port", "8080"]
