#!/usr/bin/env bash
# reconcile_top.sh — stamp on-chain reconcile verdicts for the leaderboard.
#
# Pulls the top-N wallets out of protocol_intel.json, replays each one's txs
# (cache-backed — warm .paralens_data makes this CPU-bound), and writes one
# DriftReport verdict per wallet. `morpho --reconcile-dir` then stamps
# verified/drift onto the leaderboard and profiles on the next aggregation.
#
# Wallets above MAX_TXS are skipped (a partial replay would stamp a false
# verdict) and stay honestly "unverified".
#
# Usage:  scripts/reconcile_top.sh [N]
# Env:    REPORT_DIR   (default tmp/morpho-blue)
#         INTEL_PATH   (default $REPORT_DIR/protocol_intel.json)
#         OUT_DIR      (default $REPORT_DIR/reconcile)
#         MAX_TXS      (default 400)
#         + the reconcile bin's RPC env: ETH_RPC_URL, TRACE_RPC_URL/QUICKNODE_RPC_URL

set -uo pipefail
cd "$(dirname "$0")/.."

N="${1:-10}"
REPORT_DIR="${REPORT_DIR:-tmp/morpho-blue}"
INTEL_PATH="${INTEL_PATH:-$REPORT_DIR/protocol_intel.json}"
OUT_DIR="${OUT_DIR:-$REPORT_DIR/reconcile}"
MAX_TXS="${MAX_TXS:-400}"

command -v jq >/dev/null || { echo "jq is required" >&2; exit 1; }
[[ -f "$INTEL_PATH" ]] || { echo "missing $INTEL_PATH — run morpho first" >&2; exit 1; }

mkdir -p "$OUT_DIR"
wallets=$(jq -r ".users.top_wallets[:$N][].wallet" "$INTEL_PATH")

echo "[$(date -u +%FT%TZ)] reconcile_top: $N wallet(s), max_txs=$MAX_TXS, out=$OUT_DIR"
ok=0 skipped=0 failed=0
for w in $wallets; do
  echo "── reconcile $w"
  if cargo run --release --bin reconcile -- \
    --wallet "$w" --from-report "$REPORT_DIR" \
    --max-txs "$MAX_TXS" --out "$OUT_DIR/$w.json" >/dev/null; then
    ok=$((ok + 1))
  else
    # Distinguish the deliberate oversize skip from real failures by marker.
    if [[ -f "$OUT_DIR/$w.json" ]]; then failed=$((failed + 1)); else skipped=$((skipped + 1)); fi
    echo "   (no verdict — wallet skipped or reconcile failed; stays unverified)"
  fi
done
echo "[$(date -u +%FT%TZ)] reconcile_top: done — $ok verdict(s), $skipped skipped/failed-without-verdict, $failed failed-after-verdict"
