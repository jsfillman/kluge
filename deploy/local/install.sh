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

# A new NFS server refuses writes for 90 seconds while it waits for the
# clients of an earlier one. There are none. Without this the first run
# sits silent on its first write.
k -n kluge exec deployment/team-volume -- sh -c 'echo Y > /proc/fs/nfsd/v4_end_grace'
