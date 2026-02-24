-- Flipside: LP add/remove (mint/burn) candidate transactions.
-- Filter for Uniswap V2/V3 or equivalent LP mint/burn events.
-- Column names depend on Flipside’s DEX schema; adjust event_type if needed.

SELECT
  tx_hash,
  block_timestamp,
  pool_address,
  liquidity_provider
FROM ethereum.defi.uniswap_v2_mints
WHERE block_timestamp >= DATEADD('day', -30, CURRENT_TIMESTAMP())
ORDER BY block_timestamp DESC
LIMIT 1000;

-- For LP removals (burns), use equivalent burns table if available:
-- FROM ethereum.defi.uniswap_v2_burns
