#!/bin/bash
# Remove what up.sh added. The cluster itself stays.
. "$(dirname "$0")/lib.sh"
require_cluster

k delete --ignore-not-found --wait=true -f \
  "https://github.com/kubernetes-sigs/kueue/releases/download/${KUEUE_VERSION}/manifests.yaml" >/dev/null
k delete --ignore-not-found --wait=true -f \
  "https://github.com/kubernetes-sigs/jobset/releases/download/${JOBSET_VERSION}/manifests.yaml" >/dev/null

for node in ${WORKERS}; do
  k taint node "${node}" kluge.dev/pool- >/dev/null 2>&1 || true
  k label node "${node}" kluge.dev/gpu- >/dev/null
  k patch node "${node}" --subresource=status --type=json \
    -p '[{"op":"remove","path":"/status/capacity/nvidia.com~1gpu"}]' >/dev/null 2>&1 || true
  k patch node "${node}" --subresource=status --type=json \
    -p '[{"op":"remove","path":"/status/allocatable/nvidia.com~1gpu"}]' >/dev/null 2>&1 || true
done

echo "removed: kueue, jobset, the pool taint, the gpu label, the simulated gpus"
