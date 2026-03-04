-- Dune: Single-swap transactions (simple swap candidates).
-- One DEX trade per tx; restrict to major tokens/pools to reduce noise.
-- Export only tx_hash; LIMIT for free tier.

SELECT
  tx_hash,
  block_time,
  token_in_symbol,
  token_out_symbol
FROM dex.trades
WHERE blockchain = 'ethereum'
GROUP BY tx_hash, block_time, token_in_symbol, token_out_symbol
HAVING COUNT(*) = 1
ORDER BY block_time DESC
LIMIT 1000;

-- Simpler variant: one row per tx (pick latest block_time per tx_hash)
-- SELECT tx_hash
-- FROM (
--   SELECT tx_hash, ROW_NUMBER() OVER (PARTITION BY tx_hash ORDER BY block_time DESC) AS rn
--   FROM dex.trades
--   WHERE blockchain = 'ethereum'
-- ) sub
-- WHERE rn = 1
-- LIMIT 1000;
