#!/usr/bin/env bash
# Turn x402 payments on (or off) in production. Safe to re-run.
#
#   scripts/payments.sh on     copy the payment settings from .env to the VM,
#                              check the facilitator accepts the CDP key, then
#                              restart with payments required
#   scripts/payments.sh off    serve unpaid again
#   scripts/payments.sh status what the live API advertises
#
# Needs in .env: PARALENS_X402_PAY_TO (the address that receives USDC; this
# server never holds a key for it). Facilitator: PayAI by default (no account
# for the first 1,000 settlements); set PARALENS_X402_FACILITATOR_URL to use
# another, or CDP_API_KEY_ID + CDP_API_KEY_SECRET for Coinbase's. Optional:
# PARALENS_X402_NETWORKS (default eip155:8453, Base mainnet). Values travel
# over ssh stdin and are never printed.
PAYAI_FACILITATOR=https://facilitator.payai.network
set -euo pipefail
cd "$(dirname "$0")/.."
HOST=${PARALENS_HOST:-vmae}
API=${API_URL:-https://api.paralens.ai}
KEYS=(PARALENS_X402_PAY_TO PARALENS_X402_FACILITATOR_URL PAYAI_API_KEY_ID PAYAI_API_KEY_SECRET CDP_API_KEY_ID CDP_API_KEY_SECRET PARALENS_X402_NETWORKS)

get() { grep -E "^$1=" .env 2>/dev/null | tail -1 | cut -d= -f2- | sed -e 's/^"//' -e 's/"$//'; }

# Edit /opt/paralens/.env on the VM: KEY=VALUE lines on stdin are set, KEY= removes.
remote_env() {
  ssh "$HOST" 'sudo python3 -c "
import sys
p = \"/opt/paralens/.env\"
cur = [l.rstrip(\"\n\") for l in open(p)]
for line in sys.stdin.read().splitlines():
    k, _, v = line.partition(\"=\")
    cur = [l for l in cur if not l.startswith(k + \"=\")]
    if v:
        cur.append(k + \"=\" + v)
open(p, \"w\").write(\"\n\".join(cur) + \"\n\")
"'
}

restart() {
  local tag
  tag=$(ssh "$HOST" "sudo docker inspect -f '{{.Config.Image}}' paralens-api-1" | cut -d: -f2)
  ssh "$HOST" "cd /opt/paralens && sudo PARALENS_TAG=$tag docker compose up -d --force-recreate" 2>&1 | grep -vE 'Network|Container' || true
  for _ in $(seq 1 30); do
    curl -sf -m 5 "$API/healthz" >/dev/null && return 0
    sleep 2
  done
  echo "API did not come back healthy" >&2
  return 1
}

status() {
  curl -s "$API/readyz" | python3 -c 'import sys,json; d=json.load(sys.stdin); print("payments:", d.get("payments"))'
  local code
  code=$(curl -s -o /dev/null -w '%{http_code}' "$API/v1/contracts/1/0x000000000022D473030F116dDEE9F6B43aC78BA3")
  echo "unpaid contract call: HTTP $code"
  if [[ $code == 402 ]]; then
    curl -s -D - -o /dev/null "$API/v1/contracts/1/0x000000000022D473030F116dDEE9F6B43aC78BA3" |
      grep -i '^payment-required:' | cut -d' ' -f2 | tr -d '\r' | base64 -d 2>/dev/null |
      python3 -c 'import sys,json; d=json.load(sys.stdin); a=d["accepts"][0]; print("accepts:", a["network"], "amount", a["amount"], "payTo", a["payTo"][:6]+"…"+a["payTo"][-4:], "| bazaar:", "bazaar" in d.get("extensions",{}))'
  fi
}

case ${1:-status} in
  on)
    [[ -n $(get PARALENS_X402_PAY_TO) ]] || { echo "set PARALENS_X402_PAY_TO in .env first" >&2; exit 1; }
    if [[ -n $(get CDP_API_KEY_ID) && -n $(get PAYAI_API_KEY_ID) ]]; then
      echo "set CDP or PayAI keys, not both" >&2; exit 1
    fi
    if [[ -z $(get CDP_API_KEY_ID) && -z $(get PARALENS_X402_FACILITATOR_URL) ]]; then
      facilitator_default=$PAYAI_FACILITATOR
    else
      facilitator_default=""
    fi
    {
      for k in "${KEYS[@]}"; do v=$(get "$k" || true); [[ -n $v ]] && printf '%s=%s\n' "$k" "$v"; done
      [[ -n $(get PARALENS_X402_NETWORKS) ]] || echo "PARALENS_X402_NETWORKS=eip155:8453"
      [[ -n $(get PARALENS_X402_FACILITATOR_URL) ]] || { [[ -n $facilitator_default ]] && echo "PARALENS_X402_FACILITATOR_URL=$facilitator_default"; }
      echo "PARALENS_X402_FACILITATOR_AUTH="
    } | remote_env
    # Check with the new settings before the live server uses them.
    tag=$(ssh "$HOST" "sudo docker inspect -f '{{.Config.Image}}' paralens-api-1")
    rc=0
    out=$(ssh "$HOST" "sudo docker run --rm --env-file /opt/paralens/.env $tag x402 check" 2>&1) || rc=$?
    printf '%s\n' "$out" | grep -vE '"level"|^\s*$' | tail -4 || true
    if [[ $rc != 0 ]]; then
      printf 'PARALENS_X402_PAY_TO=\n' | remote_env
      echo "facilitator check failed; payments stay off" >&2
      exit 1
    fi
    printf 'PARALENS_ALLOW_UNPAID=\n' | remote_env
    restart
    status
    ;;
  off)
    printf 'PARALENS_ALLOW_UNPAID=true\nPARALENS_X402_PAY_TO=\n' | remote_env
    restart
    status
    ;;
  status) status ;;
  *) echo "usage: $0 on|off|status" >&2; exit 2 ;;
esac
