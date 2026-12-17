# The team volume, on any cluster. Sourced by a script that defines k, the
# kubectl for its cluster, after the kluge namespace exists.
# See docs/spec/local.md "Storage".

TEAM_VOLUME="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

team_volume_up() {
  k apply -f "${TEAM_VOLUME}/server.yaml" >/dev/null
  k -n kluge rollout status deployment/team-volume --timeout=300s
  local server
  server="$(k -n kluge get service team-volume -o 'jsonpath={.spec.clusterIP}')"
  if [ -z "${server}" ]; then
    echo "the team-volume Service has no address" >&2
    return 1
  fi
  sed "s/\${SERVER}/${server}/" "${TEAM_VOLUME}/claim.yaml" | k apply -f - >/dev/null
}

# Every pod that mounts the volume must be gone first, or a node keeps a
# mount it cannot drop.
team_volume_down() {
  k -n kluge delete pvc team --ignore-not-found --wait=true --timeout=180s >/dev/null
  k delete pv kluge-team --ignore-not-found --wait=true --timeout=180s >/dev/null
  k delete --ignore-not-found --wait=true --timeout=180s -f "${TEAM_VOLUME}/server.yaml" >/dev/null
}
