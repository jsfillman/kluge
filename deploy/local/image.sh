#!/bin/bash
# Build kluge-controller:dev and import it into every node.
# The nodes cannot pull from Docker Desktop's image store, so the image
# is saved and imported with ctr. See docs/proofs/E23-T2.md.
. "$(dirname "$0")/lib.sh"
require_cluster

IMAGE="${IMAGE:-kluge-controller:dev}"
ROOT="$(cd "${HERE}/../.." && pwd)"

docker build --platform linux/amd64 -f "${ROOT}/kluge-controller/Dockerfile" -t "${IMAGE}" "${ROOT}"

for node in ${CONTROL} ${WORKERS}; do
  docker save "${IMAGE}" | docker exec -i "${node}" ctr -n k8s.io images import - >/dev/null
  echo "imported ${IMAGE} into ${node}"
done
