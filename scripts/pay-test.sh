#!/usr/bin/env bash
# Make one real $0.01 call to the live API with your own wallet, to prove that
# outside payments work. You run this yourself: it asks before it signs.
#
#   scripts/pay-test.sh
#
# It uses PAYER_PRIVATE_KEY, or else the first account of the recovery phrase in
# WALLET_REC_PHASE, from the environment or .env. The key stays in this process:
# it is never printed, saved or sent. The wallet needs $0.01 of USDC on Base and
# no ETH. The client signs USDC on Base only, for at most $0.02.
set -euo pipefail
cd "$(dirname "$0")/.."
from_env() { sed -n "s/^[[:space:]]*$1=//p" .env 2>/dev/null | head -1 | sed -e "s/^[\"']//" -e "s/[\"'][[:space:]]*$//"; }
export PAYER_PRIVATE_KEY=${PAYER_PRIVATE_KEY:-$(from_env PAYER_PRIVATE_KEY)}
export WALLET_REC_PHASE=${WALLET_REC_PHASE:-$(from_env WALLET_REC_PHASE)}
[[ -d integrations/js/node_modules/viem ]] || (cd integrations/js && npm ci --silent)
exec node integrations/js/scripts/pay-once.js
