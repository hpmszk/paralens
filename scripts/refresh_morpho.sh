#!/usr/bin/env bash
# refresh_morpho.sh — the "kitchen" cron for the sub-second Morpho API.
#
# Pre-cooks everything the API serves:
#   1. fetch_wallet      — classify Morpho Blue activity (incremental: the
#      classified cache means only NEW transactions cost anything)
#   2. morpho_registry   — refresh market labels (CreateMarket scan + cached
#      token symbols; merge-only, cheap on re-runs)
#   3. morpho            — aggregate into protocol_intel.json with markets,
#      baselines/deviations, findings + the markdown brief (atomic tmp+rename;
#      the server hot-reloads it by mtime, no restart)
#   4. warm              — precompute a TxReport for every classified tx so
#      POST /analyze is a file read, never a 5s live analysis
#
# Suggested crontab (every 15 min):
#   */15 * * * * /path/to/paralens/scripts/refresh_morpho.sh >> /tmp/refresh_morpho.log 2>&1
#
# Env (all optional except the RPC vars fetch_wallet already needs):
#   REPORT_DIR           report bundle dir            (default: tmp/morpho-blue)
#   PROTOCOL_INTEL_PATH  published report JSON        (default: $REPORT_DIR/protocol_intel.json)
#   API_URL              running paralens server      (default: http://127.0.0.1:8080)
#   API_KEY              x-api-key for /analyze       (default: unset)
#   TX_REPORT_CACHE_DIR  server's tx-report cache dir — when set, warming skips
#                        hashes already cached (default: unset, warm all)

set -euo pipefail
cd "$(dirname "$0")/.."

MORPHO_BLUE=0xBBBBBBBBBB9cC5e90e3b3Af64bdAF62C37EEFFCb
REPORT_DIR="${REPORT_DIR:-tmp/morpho-blue}"
PROTOCOL_INTEL_PATH="${PROTOCOL_INTEL_PATH:-$REPORT_DIR/protocol_intel.json}"
API_URL="${API_URL:-http://127.0.0.1:8080}"

echo "[$(date -u +%FT%TZ)] refresh_morpho: start"

# 1. Classify (incremental — cached results are reused, only new txs are work).
cargo run --release --bin fetch_wallet -- \
  --report "$REPORT_DIR" --classified-cache "$MORPHO_BLUE"

# 2. Refresh market labels (merges into the existing registry; the CreateMarket
#    scan is a log-only HyperSync query — seconds — and already-resolved token
#    symbols are cached in the JSON, so re-runs only look up new tokens).
cargo run --release --bin morpho_registry -- \
  --out "$REPORT_DIR/market_registry.json"

# 3. Aggregate + publish atomically (server picks it up on next request).
#    --markets/--baseline/--brief make the full wedge: labeled market rollups,
#    baseline-relative deviations, decision-language findings, markdown brief.
#    --profiles writes the per-wallet drill-down artifacts; --reconcile-dir
#    stamps verdicts when scripts/reconcile_top.sh has produced them.
cargo run --release --bin morpho -- \
  --from-report "$REPORT_DIR" --markets \
  --baseline "${BASELINE_DIR:-tmp/morpho-baseline}" \
  --brief "${BRIEF_PATH:-tmp/morpho-brief.md}" \
  --profiles "${PROFILES_DIR:-$REPORT_DIR/wallet_profiles}" \
  --reconcile-dir "${RECONCILE_DIR:-$REPORT_DIR/reconcile}" \
  --out "$PROTOCOL_INTEL_PATH"

# 4. Warm the TxReport cache so every classified tx is a sub-second /analyze hit.
CSV="$REPORT_DIR/wallet_report.csv"
if [[ -f "$CSV" ]] && curl -sf -o /dev/null "$API_URL/health"; then
  warmed=0
  # Column 3 of wallet_report.csv is tx_hash; skip the header row.
  for hash in $(tail -n +2 "$CSV" | cut -d, -f3 | grep -E '^0x[0-9a-fA-F]{64}$' | tr 'A-F' 'a-f'); do
    if [[ -n "${TX_REPORT_CACHE_DIR:-}" && -f "$TX_REPORT_CACHE_DIR/1/$hash.json" ]]; then
      continue
    fi
    curl -sf -o /dev/null -X POST "$API_URL/analyze" \
      -H 'content-type: application/json' \
      ${API_KEY:+-H "x-api-key: $API_KEY"} \
      -d "{\"tx_hash\":\"$hash\"}" || echo "warn: warm failed for $hash"
    warmed=$((warmed + 1))
  done
  echo "warmed $warmed tx reports"
else
  echo "skipping warm step (no CSV or server not reachable at $API_URL)"
fi

echo "[$(date -u +%FT%TZ)] refresh_morpho: done"
