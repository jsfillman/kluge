#!/bin/bash
# Run one of the controller's test files as root on Linux, in a container.
# The tests that change uids do nothing anywhere else.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
exec docker run --rm --platform linux/amd64 \
  -v "${ROOT}:/src:ro" -v kluge-linux-target:/target -v kluge-linux-cargo:/usr/local/cargo/registry \
  -e CARGO_TARGET_DIR=/target -e RUSTUP_TOOLCHAIN="$(docker run --rm --platform linux/amd64 rust:1-bookworm rustup show active-toolchain | cut -d' ' -f1)" \
  -w /src rust:1-bookworm cargo test --locked -p kluge-controller --test "$1"
