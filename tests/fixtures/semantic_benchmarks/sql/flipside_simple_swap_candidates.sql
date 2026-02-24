-- Flipside: Simple (single) swap candidates.
-- One swap per tx; schema depends on Flipside DEX tables.

SELECT
  tx_hash,
  block_timestamp,
  token_in,
  token_out
FROM ethereum.defi.dex_swaps
WHERE block_timestamp >= DATEADD('day', -30, CURRENT_TIMESTAMP())
GROUP BY tx_hash, block_timestamp, token_in, token_out
HAVING COUNT(*) = 1
ORDER BY block_timestamp DESC
LIMIT 1000;
