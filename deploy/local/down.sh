#!/bin/bash
# Remove what install.sh and up.sh added. The cluster itself stays.
# The order matters. See docs/spec/local.md "Remove".
. "$(dirname "$0")/lib.sh"
require_cluster

# A kind the cluster does not serve has nothing to delete.
drop_all() {
  if k get crd "$1" >/dev/null 2>&1; then
    k -n kluge delete "$1" --all --wait=true --timeout=180s >/dev/null
  fi
}

if k get namespace kluge >/dev/null 2>&1; then
  # 1. The runs, while the controllers that own their finalizers are up.
  drop_all runs.kluge.dev
  drop_all jobsets.jobset.x-k8s.io
  k -n kluge delete jobs --all --wait=true --timeout=180s >/dev/null
  # 2. The controller, which has the team volume mounted.
  k -n kluge scale deployment/kluge-controller --replicas=0 >/dev/null 2>&1 || true
  # 3. Every pod but the volume's server has unmounted when it is gone.
  for _ in $(seq 1 90); do
    left="$(k -n kluge get pods -l 'app!=team-volume' -o name)"
    [ -z "${left}" ] && break
    sleep 2
  done
  if [ -n "${left}" ]; then
    echo "these pods are still there, so the volume was left in place:" >&2
    echo "${left}" >&2
    exit 1
  fi
  # 4. The volume's server, then the chart and its namespace. Kueue is
  # still up to release the queue.
  k delete --ignore-not-found --wait=true --timeout=180s -f "${HERE}/team-volume.yaml" >/dev/null
fi
# Helm keeps its record outside the namespace. It cannot uninstall a chart
# whose kinds are gone: if it says so, run up.sh and then this again.
if helm status kluge --kube-context "${CONTEXT}" >/dev/null 2>&1; then
  helm uninstall kluge --kube-context "${CONTEXT}" --wait --timeout 3m >/dev/null
fi
k delete namespace kluge --ignore-not-found --wait=true --timeout=180s >/dev/null

k delete --ignore-not-found --wait=true -f \
  "https://github.com/kubernetes-sigs/kueue/releases/download/${KUEUE_VERSION}/manifests.yaml" >/dev/null
k delete --ignore-not-found --wait=true -f \
  "https://github.com/kubernetes-sigs/jobset/releases/download/${JOBSET_VERSION}/manifests.yaml" >/dev/null

for node in ${WORKERS}; do
  k taint node "${node}" kluge.dev/pool- >/dev/null 2>&1 || true
  k taint node "${node}" nvidia.com/gpu- >/dev/null 2>&1 || true
  k label node "${node}" kluge.dev/gpu- >/dev/null
  k patch node "${node}" --subresource=status --type=json \
    -p '[{"op":"remove","path":"/status/capacity/nvidia.com~1gpu"}]' >/dev/null 2>&1 || true
  k patch node "${node}" --subresource=status --type=json \
    -p '[{"op":"remove","path":"/status/allocatable/nvidia.com~1gpu"}]' >/dev/null 2>&1 || true
done

echo "removed: the runs, the chart, the team volume, kueue, jobset, the pool and gpu taints, the gpu label, the simulated gpus"
