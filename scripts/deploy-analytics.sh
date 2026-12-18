#!/usr/bin/env bash
# Deploy the analytics stack (deploy/analytics) to the VM and serve Grafana at
# https://$ANALYTICS_HOST. Safe to re-run.
#
# The Grafana admin password lives in .env as GRAFANA_ADMIN_PASSWORD (created
# here on first run) and on the VM in /opt/analytics/.env (mode 600). It is
# sent over ssh stdin and never printed.
set -euo pipefail
cd "$(dirname "$0")/.."

HOST=${PARALENS_HOST:-vmae}
ANALYTICS_HOST=${ANALYTICS_HOST:-analytics.paralens.ai}

python3 deploy/analytics/gen_dashboards.py >/dev/null

if ! grep -q '^GRAFANA_ADMIN_PASSWORD=.' .env 2>/dev/null; then
  printf '\n# Grafana at https://%s (user: admin)\nGRAFANA_ADMIN_PASSWORD=%s\n' \
    "$ANALYTICS_HOST" "$(openssl rand -base64 30 | tr -d '/+=' | cut -c1-32)" >> .env
  echo "generated GRAFANA_ADMIN_PASSWORD in .env"
fi
pw=$(grep '^GRAFANA_ADMIN_PASSWORD=' .env | tail -1 | cut -d= -f2-)

ssh "$HOST" 'sudo mkdir -p /opt/analytics'
rsync -az --delete --rsync-path="sudo rsync" --exclude gen_dashboards.py \
  deploy/analytics/ "$HOST:/opt/analytics/stack/"
printf 'GF_SECURITY_ADMIN_USER=admin\nGF_SECURITY_ADMIN_PASSWORD=%s\n' "$pw" |
  ssh "$HOST" 'sudo install -m 600 -o root -g root /dev/stdin /opt/analytics/.env'

# Grafana reads provisioning (dashboards, alert rules) only at start, so it
# is restarted on every deploy below.

# Caddy: per-host HTTP metrics on the admin endpoint (localhost:2019/metrics),
# and the analytics site. Validate before reloading.
ssh "$HOST" 'sudo python3 - <<PY
import re
p = "/opt/infra/proxy/Caddyfile"
s = open(p).read()
if "per_host" not in s:
    s = s.replace("\tadmin localhost:2019\n", "\tadmin localhost:2019\n\tmetrics {\n\t\tper_host\n\t}\n", 1)
    open(p, "w").write(s)
PY'
ssh "$HOST" "sudo tee /opt/infra/proxy/sites/analytics.caddy >/dev/null" <<CADDY
$ANALYTICS_HOST {
	encode zstd gzip
	header {
		Strict-Transport-Security "max-age=31536000; includeSubDomains"
		X-Content-Type-Options nosniff
		Referrer-Policy no-referrer
		X-Frame-Options DENY
		-Server
	}
	reverse_proxy 127.0.0.1:3000
}
CADDY
ssh "$HOST" 'sudo docker exec infra-proxy caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile >/dev/null 2>&1 || { echo "caddy config invalid" >&2; exit 1; }; sudo docker exec infra-proxy caddy reload --config /etc/caddy/Caddyfile --adapter caddyfile'

ssh "$HOST" 'cd /opt/analytics/stack && sudo docker compose pull -q && sudo docker compose up -d --remove-orphans && sudo docker compose restart grafana' 2>&1 | grep -vE '^\s*$' | tail -6

for i in $(seq 1 40); do
  code=$(curl -s -o /dev/null -w '%{http_code}' -m 10 "https://$ANALYTICS_HOST/api/health" || true)
  [[ $code == 200 ]] && { echo "ok https://$ANALYTICS_HOST"; exit 0; }
  sleep 5
done
echo "https://$ANALYTICS_HOST/api/health did not answer 200 (last $code)" >&2
exit 1
