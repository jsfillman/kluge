#!/bin/bash
# Build the controller's image and push it to GitHub Packages, tagged with
# its commit. Prints the reference by digest. See docs/spec/cluster.md
# "What the admin does".
#   deploy/image/push.sh           build, push, print the digest
#   deploy/image/push.sh --print   print the tag and do nothing else
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
REPO=ghcr.io/jsfillman/kluge-controller
DOCKER="${DOCKER:-docker}"
TAG="${REPO}:$(git -C "${ROOT}" rev-parse --short=12 HEAD)"

if [ "${1:-}" = --print ]; then
  echo "${TAG}"
  exit 0
fi

# What the Dockerfile copies. A change there would not be in the commit the
# tag names.
changed="$(git -C "${ROOT}" status --porcelain -- Cargo.toml Cargo.lock rust-toolchain.toml kluge-check kluge-cli kluge-controller)"
if [ -n "${changed}" ]; then
  echo "uncommitted changes in what the image is built from:" >&2
  echo "${changed}" >&2
  exit 1
fi

"${DOCKER}" build --platform linux/amd64 -f "${ROOT}/kluge-controller/Dockerfile" -t "${TAG}" "${ROOT}"
if ! "${DOCKER}" push "${TAG}"; then
  echo "push refused. Give gh the scope and log in once:" >&2
  echo "  gh auth refresh -h github.com -s write:packages" >&2
  echo "  gh auth token | docker login ghcr.io -u jsfillman --password-stdin" >&2
  exit 1
fi
digest="$("${DOCKER}" inspect --format '{{index .RepoDigests 0}}' "${TAG}")"
echo "${digest}"
