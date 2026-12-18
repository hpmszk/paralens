#!/usr/bin/env bash
# Serve api.paralens.ai and paralens.ai from the VM once DNS points at it.
# Safe to re-run. Steps: wait for public DNS, set the public URL, deploy
# with the real hostnames (Caddy obtains certificates), verify over HTTPS.
set -euo pipefail
cd "$(dirname "$0")/.."

VM_IP=${VM_IP:-129.225.114.72}
API=${API_HOST:-api.paralens.ai}
SITE=${SITE_HOSTS:-paralens.ai www.paralens.ai}
INTERIM=${INTERIM_HOST:-api.129-225-114-72.sslip.io}
HOST=${PARALENS_HOST:-vmae}

for h in $API $SITE; do
  for i in $(seq 1 60); do
    ok=1
    for r in 1.1.1.1 8.8.8.8; do
      [[ $(dig +short @"$r" A "$h" | tail -1) == "$VM_IP" ]] || ok=0
    done
    [[ $ok == 1 ]] && break
    [[ $i == 60 ]] && { echo "$h does not resolve to $VM_IP yet; rerun later" >&2; exit 1; }
    sleep 30
  done
  echo "dns ok: $h"
done

ssh "$HOST" "sudo sed -i 's|^PARALENS_PUBLIC_URL=.*|PARALENS_PUBLIC_URL=https://$API|' /opt/paralens/.env && sudo grep -c '^PARALENS_PUBLIC_URL=https://$API\$' /opt/paralens/.env >/dev/null"
echo "public URL: https://$API"

PARALENS_API_HOSTS="$API $INTERIM" PARALENS_SITE_HOSTS="$SITE" SKIP_BUILD=${SKIP_BUILD:-1} scripts/deploy-api.sh

# The image is recreated only when its tag changes; restart so the new .env applies.
tag=$(ssh "$HOST" "sudo docker inspect -f '{{.Config.Image}}' paralens-api-1" | cut -d: -f2)
ssh "$HOST" "cd /opt/paralens && sudo PARALENS_TAG=$tag docker compose up -d --force-recreate" 2>&1 | grep -v -E 'Network|Container' || true

check() { # url expected-status
  for i in $(seq 1 30); do
    code=$(curl -s -o /dev/null -w '%{http_code}' -m 10 "$1" || true)
    [[ $code == "$2" ]] && { echo "ok $code $1"; return 0; }
    sleep 4
  done
  echo "FAILED $1 (last $code, want $2)" >&2; return 1
}
check "https://$API/healthz" 200
check "https://$API/v1/pricing" 200
check "https://${SITE%% *}/" 200
for h in ${SITE#* }; do check "https://$h/" 301; done
links=$(curl -s "https://$API/" | python3 -c 'import sys,json;print(json.load(sys.stdin)["links"]["openapi"])')
[[ $links == "https://$API/openapi.json" ]] && echo "ok links use https://$API" || { echo "links still say $links" >&2; exit 1; }
