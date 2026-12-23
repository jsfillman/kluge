#!/bin/bash
# Prepare Docker Desktop's cluster: the reserved pool, simulated GPUs,
# JobSet, and Kueue. Idempotent. See docs/spec/local.md.
. "$(dirname "$0")/lib.sh"
require_cluster

for node in ${WORKERS}; do
  k taint node "${node}" kluge.dev/pool=reserved:NoSchedule --overwrite >/dev/null
  # What a cloud puts on a GPU node. See docs/spec/local.md.
  k taint node "${node}" nvidia.com/gpu:NoSchedule --overwrite >/dev/null
  k label node "${node}" kluge.dev/gpu=sim --overwrite >/dev/null
  k patch node "${node}" --subresource=status --type=json \
    -p "[{\"op\":\"add\",\"path\":\"/status/capacity/nvidia.com~1gpu\",\"value\":\"${GPUS}\"}]" >/dev/null
done

# The controllers live on the control-plane node. Nothing but a run
# lands on a worker.
PIN='{"spec":{"template":{"spec":{"nodeSelector":{"node-role.kubernetes.io/control-plane":""},"tolerations":[{"key":"node-role.kubernetes.io/control-plane","operator":"Exists","effect":"NoSchedule"}]}}}}'

k apply --server-side -f \
  "https://github.com/kubernetes-sigs/jobset/releases/download/${JOBSET_VERSION}/manifests.yaml" >/dev/null
k -n jobset-system patch deployment jobset-controller-manager --type=merge -p "${PIN}" >/dev/null
k -n jobset-system rollout status deployment/jobset-controller-manager --timeout=300s >/dev/null

k apply --server-side -f \
  "https://github.com/kubernetes-sigs/kueue/releases/download/${KUEUE_VERSION}/manifests.yaml" >/dev/null
k -n kueue-system patch deployment kueue-controller-manager --type=merge -p "${PIN}" >/dev/null
k -n kueue-system rollout status deployment/kueue-controller-manager --timeout=300s >/dev/null

for node in ${WORKERS}; do
  for _ in $(seq 1 30); do
    have="$(k get node "${node}" -o jsonpath='{.status.allocatable.nvidia\.com/gpu}')"
    [ "${have}" = "${GPUS}" ] && break
    sleep 1
  done
  if [ "${have}" != "${GPUS}" ]; then
    echo "${node} does not report ${GPUS} allocatable nvidia.com/gpu" >&2
    exit 1
  fi
done

echo "pool: ${CONTEXT}, 2 machines of ${GPUS} sim (simulated). jobset ${JOBSET_VERSION}, kueue ${KUEUE_VERSION}"
