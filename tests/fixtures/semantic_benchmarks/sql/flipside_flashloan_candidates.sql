-- Flipside: Flash loan candidate transactions (Ethereum).
-- Run in Flipside Studio; download CSV (unlimited on free tier).
-- Schema names may vary; check Flipside docs for current defi tables.

SELECT
  tx_hash,
  borrower,
  asset,
  amount
FROM ethereum.defi.aave_flashloans
ORDER BY block_timestamp DESC
LIMIT 500;
