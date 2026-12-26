#!/usr/bin/env bash
# Run the liquidation forward test on the VM (crates/risk/README.md).
# Separate from the API: its own compose project, image tag and directory.
#
#   scripts/deploy-risk.sh          build, ship, start (or resume)
#   scripts/deploy-risk.sh score    print the score so far: counts, no addresses
#   scripts/deploy-risk.sh stop     stop recording; the log stays on the VM
#
# PARALENS_HOST  ssh host (default vmae)
# SKIP_BUILD=1   ship the image already tagged paralens-risk:<sha>
set -euo pipefail

HOST=${PARALENS_HOST:-vmae}
cd "$(dirname "$0")/.."

case ${1:-start} in
  score)
    ssh "$HOST" 'cd /opt/paralens-risk && sudo docker compose exec -T recorder /usr/local/bin/paralens risk score /data'
    exit 0
    ;;
  stop)
    ssh "$HOST" 'cd /opt/paralens-risk && sudo docker compose stop'
    exit 0
    ;;
  start) ;;
  *)
    echo "usage: deploy-risk.sh [start|score|stop]" >&2
    exit 2
    ;;
esac

TAG=$(git rev-parse --short=12 HEAD)
if ! git diff --quiet HEAD -- crates apps deploy Cargo.toml Cargo.lock; then
  TAG="$TAG-dirty"
fi
if [[ -z ${SKIP_BUILD:-} ]]; then
  docker buildx build --platform linux/amd64 -f deploy/Dockerfile -t "paralens-risk:$TAG" --load .
fi

echo "shipping paralens-risk:$TAG to $HOST"
docker save "paralens-risk:$TAG" | gzip -1 | ssh "$HOST" 'gunzip | sudo docker load'

# The image runs as distroless nonroot (uid 65532).
ssh "$HOST" 'sudo install -d -m 700 -o 65532 -g 65532 /opt/paralens-risk/data'
rsync -az --rsync-path="sudo rsync" deploy/risk/compose.yaml "$HOST:/opt/paralens-risk/"
# compose reads the tag from here, so `score` and `stop` need not know it.
ssh "$HOST" "echo PARALENS_TAG=$TAG | sudo tee /opt/paralens-risk/.env >/dev/null && cd /opt/paralens-risk && sudo docker compose up -d"

for _ in $(seq 1 30); do
  if ssh "$HOST" 'sudo test -s /opt/paralens-risk/data/accounts.json'; then
    echo "recording on $HOST"
    exit 0
  fi
  sleep 2
done
echo "the recorder wrote nothing in a minute" >&2
ssh "$HOST" 'cd /opt/paralens-risk && sudo docker compose logs --tail 40' >&2 || true
exit 1
