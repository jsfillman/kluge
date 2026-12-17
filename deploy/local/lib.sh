# Shared by the scripts in deploy/local. Sourced, not run.
set -euo pipefail

CONTEXT=docker-desktop
CONTROL=desktop-control-plane
WORKERS="desktop-worker desktop-worker2"
GPUS=4
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck disable=SC1091
. "${HERE}/versions.env"
# shellcheck disable=SC1091
. "${HERE}/../team-volume/lib.sh"

KUBECTL_BIN="${KUBECTL_BIN:-/usr/local/bin/kubectl.docker}"

k() {
  "${KUBECTL_BIN}" --context "${CONTEXT}" "$@"
}

require_cluster() {
  if ! k get nodes >/dev/null 2>&1; then
    echo "context ${CONTEXT} does not answer. Start Docker Desktop and enable Kubernetes." >&2
    exit 1
  fi
  for node in ${CONTROL} ${WORKERS}; do
    if ! k get node "${node}" >/dev/null 2>&1; then
      echo "node ${node} is missing. docs/spec/local.md names three nodes." >&2
      exit 1
    fi
  done
}
