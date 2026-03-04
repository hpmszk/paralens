-- Dune: Multi-swap transactions (arbitrage candidates).
-- Tx with >1 DEX trade in same tx; engine will infer if profitable / flash-funded / atomic.
-- Export only tx_hash (and swap_count); LIMIT for free tier.

SELECT
  tx_hash,
  COUNT(*) AS swap_count
FROM dex.trades
WHERE blockchain = 'ethereum'
GROUP BY tx_hash
HAVING COUNT(*) > 1
ORDER BY swap_count DESC
LIMIT 1000;
