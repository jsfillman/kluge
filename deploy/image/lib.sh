# The secret a node pulls the controller's private image with. Sourced by a
# script that defines k, the kubectl for its cluster, after the kluge
# namespace exists. See docs/spec/cluster.md "What the admin does".
#
# The token file holds a GitHub token that can read packages and nothing
# else. It is not in the repository.

image_pull_secret() {
  local token_file="$1"
  if [ ! -s "${token_file}" ]; then
    echo "no token in ${token_file}" >&2
    return 1
  fi
  # Built here and piped, so the token is never an argument that ps shows.
  # The same as kubectl create secret docker-registry --docker-server=ghcr.io.
  local auth config
  auth="$(printf '%s:%s' jsfillman "$(cat "${token_file}")" | base64 | tr -d '\n')"
  config="$(printf '{"auths":{"ghcr.io":{"auth":"%s"}}}' "${auth}" | base64 | tr -d '\n')"
  printf 'apiVersion: v1\nkind: Secret\nmetadata:\n  name: ghcr-pull\n  namespace: kluge\ntype: kubernetes.io/dockerconfigjson\ndata:\n  .dockerconfigjson: %s\n' "${config}" \
    | k apply -f - >/dev/null
}
