-- Dune: Flash loan candidate transactions (Ethereum).
-- Use for mining tx hashes only; do not use Dune labels in the engine.
-- Table names may vary by workspace; check Dune schema for aave_v2 / aave_v3.
-- Export only tx_hash (and minimal columns); LIMIT to stay within free tier.

-- Aave V2 Ethereum flash loans (if available in your Dune workspace)
SELECT
  tx_hash,
  block_time,
  borrower AS borrower_address,
  amount
FROM aave_v2_ethereum.FlashLoan
ORDER BY block_time DESC
LIMIT 500;

-- Alternative: Aave V3 (uncomment if V2 not available)
-- SELECT tx_hash, block_time, borrower, amount
-- FROM aave_v3_ethereum.FlashLoan
-- ORDER BY block_time DESC
-- LIMIT 500;
