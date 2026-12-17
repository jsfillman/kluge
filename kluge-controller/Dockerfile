# Build context is the repository root:
#   docker build -f kluge-controller/Dockerfile -t kluge-controller:dev .
FROM rust:1-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY kluge-check kluge-check
COPY kluge-cli kluge-cli
COPY kluge-controller kluge-controller
RUN cargo build --release --locked -p kluge-controller

FROM debian:bookworm-slim
LABEL org.opencontainers.image.source="https://github.com/jsfillman/kluge"
COPY --from=build /src/target/release/kluge-controller /usr/local/bin/kluge-controller
USER 65532:65532
EXPOSE 8080 8443
ENTRYPOINT ["/usr/local/bin/kluge-controller"]
