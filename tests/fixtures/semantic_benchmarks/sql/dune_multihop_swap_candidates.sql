-- Dune: Multi-hop swap candidates (same as arbitrage by structure; label by usage).
-- Same query pattern as arbitrage; use for multihop_swap_sample.csv.
-- Engine distinguishes multi-hop vs arbitrage by profitability / round-trip.

SELECT
  tx_hash,
  COUNT(*) AS swap_count
FROM dex.trades
WHERE blockchain = 'ethereum'
GROUP BY tx_hash
HAVING COUNT(*) > 1
ORDER BY swap_count DESC
LIMIT 1000;
