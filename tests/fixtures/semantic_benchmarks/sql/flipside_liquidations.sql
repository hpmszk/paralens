-- Flipside: Liquidation transactions (Aave / Compound style).
-- Run in Flipside Studio; download CSV. Adjust event_type for your schema.

SELECT
  tx_hash,
  liquidator,
  collateral_asset,
  debt_asset
FROM ethereum.defi.aave_liquidations
ORDER BY block_timestamp DESC
LIMIT 1000;

-- If table name differs, try:
-- FROM ethereum.lending.liquidations
-- or protocol-specific: compound_v2_ethereum.liquidations
