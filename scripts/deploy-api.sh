#!/usr/bin/env bash
# Deploy the ParaLens API to the VM. Reproducible from a clean checkout.
#
#   scripts/deploy-api.sh               build, ship, restart, health-check
#   SKIP_BUILD=1 scripts/deploy-api.sh  ship the image already tagged paralens:<sha>
#   scripts/deploy-api.sh env FILE      install FILE as /opt/paralens/.env (mode 600)
#
# PARALENS_HOST       ssh host (default vmae)
# PARALENS_API_HOSTS  public API hostnames for Caddy, space-separated
#                     (default api.paralens.ai)
# PARALENS_SITE_HOSTS static site hostnames; the first is canonical, the rest
#                     redirect to it (default: none, site not served)
set -euo pipefail

HOST=${PARALENS_HOST:-vmae}
HOSTS=${PARALENS_API_HOSTS:-api.paralens.ai}
SITE_HOSTS=${PARALENS_SITE_HOSTS:-}
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

if [[ ${1:-} == env ]]; then
  file=${2:?usage: deploy-api.sh env FILE}
  ssh "$HOST" 'sudo mkdir -p /opt/paralens && sudo install -m 600 -o root -g root /dev/stdin /opt/paralens/.env' <"$file"
  echo "installed /opt/paralens/.env on $HOST"
  exit 0
fi

TAG=$(git rev-parse --short=12 HEAD)
if ! git diff --quiet HEAD -- crates apps deploy Cargo.toml Cargo.lock; then
  TAG="$TAG-dirty"
fi

if [[ -z ${SKIP_BUILD:-} ]]; then
  docker buildx build --platform linux/amd64 -f deploy/Dockerfile -t "paralens:$TAG" --load .
fi

echo "shipping paralens:$TAG to $HOST"
docker save "paralens:$TAG" | gzip -1 | ssh "$HOST" 'gunzip | sudo docker load'

# Served data: the findings named in deploy/api/serving.json, and feeds.
ssh "$HOST" 'sudo mkdir -p /opt/paralens/data/findings /opt/paralens/data/feeds /opt/paralens/data/payments'
jobs=$(python3 - <<'PY'
import json
print(" ".join(j["job"] + "/" + j["version"] for j in json.load(open("deploy/api/serving.json"))["jobs"]))
PY
)
for job in $jobs; do
  ssh "$HOST" "sudo mkdir -p /opt/paralens/data/findings/$job"
  rsync -az --delete --rsync-path="sudo rsync" ".paralens_data/findings/$job/" "$HOST:/opt/paralens/data/findings/$job/"
done
if [[ -d .paralens_data/feeds ]]; then
  rsync -az --rsync-path="sudo rsync" .paralens_data/feeds/ "$HOST:/opt/paralens/data/feeds/"
fi
# The image runs as distroless nonroot (uid 65532); it writes payments/ only.
ssh "$HOST" 'sudo chown -R 65532:65532 /opt/paralens/data'
# The twins follower writes here; Caddy reads it.
ssh "$HOST" 'sudo mkdir -p /opt/infra/proxy/sites/paralens-twins && sudo chown 65532:65532 /opt/infra/proxy/sites/paralens-twins'

rsync -az --rsync-path="sudo rsync" deploy/api/compose.yaml deploy/api/serving.json "$HOST:/opt/paralens/"
{
  sed "s|__HOSTS__|${HOSTS// /, }|" deploy/api/paralens.caddy
  if [[ -n $SITE_HOSTS ]]; then
    read -r canonical others <<<"$SITE_HOSTS"
    cat <<CADDY

$canonical {
	encode zstd gzip
	header -Server
	handle_path /twins/data/* {
		root * /etc/caddy/sites/paralens-twins
		header Cache-Control "public, max-age=3"
		file_server
	}
	redir /AGENTS.md https://api.paralens.ai/AGENTS.md
	header /sdk/* Access-Control-Allow-Origin *
	handle {
		root * /etc/caddy/sites/paralens-site
		file_server
	}
}
CADDY
    for h in $others; do
      printf '\n%s {\n\tredir https://%s{uri} permanent\n}\n' "$h" "$canonical"
    done
  fi
} | ssh "$HOST" 'sudo tee /opt/infra/proxy/sites/paralens.caddy >/dev/null'
if [[ -n $SITE_HOSTS ]]; then
  rsync -az --delete --rsync-path="sudo rsync" deploy/site/ "$HOST:/opt/infra/proxy/sites/paralens-site/"
fi

ssh "$HOST" "cd /opt/paralens && sudo PARALENS_TAG=$TAG docker compose up -d --remove-orphans && sudo docker exec infra-proxy caddy reload --config /etc/caddy/Caddyfile"

# Keep the last three images.
ssh "$HOST" "sudo docker images paralens --format '{{.Tag}}' | grep -v '^$TAG\$' | tail -n +3 | xargs -r -I{} sudo docker rmi paralens:{} >/dev/null 2>&1 || true"

first=${HOSTS%% *}
for i in $(seq 1 30); do
  if curl -fsS -m 5 "https://$first/healthz" >/dev/null 2>&1; then
    echo "healthy: https://$first ($TAG)"
    curl -fsS -m 10 "https://$first/readyz"; echo
    exit 0
  fi
  sleep 2
done
echo "health check failed for https://$first" >&2
ssh "$HOST" 'sudo docker logs --tail 40 paralens-api-1' >&2 || true
exit 1
