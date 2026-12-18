#!/usr/bin/env bash
# Publish integrations/mcp/server.json to the official MCP Registry under the
# ai.paralens/* namespace, proven by the TXT record in deploy/dns/paralens.ai.json.
# The Ed25519 key stays in ~/.config/paralens/mcp-registry.key.hex (mode 600).
set -euo pipefail
cd "$(dirname "$0")/.."
KEY=${MCP_REGISTRY_KEY:-$HOME/.config/paralens/mcp-registry.key.hex}
name=$(python3 -c 'import json;print(json.load(open("integrations/mcp/server.json"))["name"])')

# The listing says "paid per call via x402": publish only when that is true.
if ! curl -s https://api.paralens.ai/readyz | grep -q '"payments":true'; then
  echo "payments are off in production; run scripts/payments.sh on first" >&2
  exit 1
fi
cd integrations/mcp
mcp-publisher validate
mcp-publisher login dns --domain paralens.ai --private-key-file "$KEY" | tail -1
mcp-publisher publish
for _ in $(seq 1 12); do
  if curl -s "https://registry.modelcontextprotocol.io/v0.1/servers?search=$name" | grep -q "\"name\":\"$name\""; then
    echo "listed: $name"
    exit 0
  fi
  sleep 10
done
echo "published, but the registry search does not show $name yet" >&2
exit 1
