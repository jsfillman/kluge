#!/bin/bash
# Install the chart on Docker Desktop's cluster. Run up.sh and image.sh first.
. "$(dirname "$0")/lib.sh"
require_cluster

helm upgrade --install kluge "${HERE}/../kluge" \
  --kube-context "${CONTEXT}" \
  -f "${HERE}/values.yaml" >/dev/null
k apply -f "${HERE}/team-volume.yaml" >/dev/null
k -n kluge rollout status deployment/team-volume --timeout=300s
k -n kluge rollout status deployment/kluge-controller --timeout=300s
