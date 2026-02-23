# Address registry (Layer 6)

## Schema

Use **one canonical registry** with category so analytics can separate entity type from actor capability.

### Canonical CSV: `registry.csv`

| Column    | Description |
|-----------|-------------|
| `address` | Checksummed Ethereum address (0x-prefixed, 42 chars). |
| `name_tag`| Human label (e.g. "Binance 7", "Arbitrum: Bridge"). Optional. |
| `category`| One of the `AddressCategory` enum values (see below). Required. |

- No balance or txn count: those are chain state, not registry.
- One row per address; first row wins if duplicate.
- Category is the source of truth for actor resolution and strategy inference.

### AddressCategory (controlled vocabulary)

- **Centralized:** `Exchange`, `Custodian`, `Treasury`, `Governance`
- **Automated:** `MEVBot`, `KnownBot`
- **Protocol infrastructure (not actors):** `DexPool`, `LendingProtocol`, `BridgeContract`, `StakingContract`, `TokenContract`
- **Infra:** `Multisig`, `SmartWallet`, `Infrastructure`
- **Fallback:** `Unknown`

### Inferring category from legacy "Name Tag" only

When loading the old export (Address, Name Tag, Balance, …) without a category column, the loader can infer `category` from `name_tag` with deterministic rules (e.g. "Binance" → Exchange, ": Bridge" → BridgeContract, "Liquidity Pool" → DexPool). See `infer_category_from_name_tag` in code. Prefer populating `registry.csv` with explicit categories for production.

## File layout

- `registry.csv` — canonical: address, name_tag, category (use this for Layer 6).
- `export-accounts-*.csv` — legacy export (Address, Name Tag, Balance, …); no category column.
- `by_category/` — optional category-wise CSVs (one file per category) for reports/tooling; see below.

## Building the registry from a legacy export

From the repo root:

```bash
# Produce registry.csv from the legacy export (infers category from name tag)
cargo run --bin build_registry

# Same, and also write by_category/Exchange.csv, by_category/BridgeContract.csv, etc.
cargo run --bin build_registry -- --by-category

# Custom export path
cargo run --bin build_registry -- path/to/export-accounts-XXXXX.csv --by-category
```

Inference rules (same as Layer 6) are in `infer_category_from_name_tag` (e.g. "Binance" → Exchange, ": Bridge" → BridgeContract, "Liquidity Pool" → DexPool). Prefer populating `registry.csv` with explicit categories for production; the tool is for bootstrapping from messy export data.

## Building the registry from label-cloud (EVM mainnet)

From the repo root, with `label-cloud.js` (JSON array of `{ address, chainId, label, nameTag }`) at repo root:

```bash
node scripts/build_registry_from_label_cloud.js
```

This writes `registry.csv` and `by_category/*.csv` from mainnet (`chainId === 1`) only. A small **seed list** (e.g. Wrapped Ether, Beacon Deposit Contract) is merged last so those addresses always have the correct category even if missing from label-cloud.

## Category-wise separation

For reports or tooling you can either filter `registry.csv` by `category` or use the `--by-category` output: `by_category/Exchange.csv`, `by_category/BridgeContract.csv`, etc. The runtime loads the single `registry.csv` and indexes by address; per-category files are for export/audit only.

## Layer 6 status

- **Pipeline:** Layer 6 is implemented: 6A (economic strategy, label-free) then 6B (actor attribution from registry). `wallet_query` loads `registry.csv` by default (or `ADDRESS_REGISTRY` if set).
- **Registry coverage:** Label-cloud covers many mainnet addresses; unknown addresses show as `Unknown`. Add entries to `SEED_ENTRIES` in `scripts/build_registry_from_label_cloud.js` for canonical contracts (e.g. WETH) that are not in label-cloud. Pools and tokens not in any source will remain `Unknown` until added.
- **Semantic strategy:** Strategy (e.g. SpotTrade, Wrap, Arbitrage) is inferred from flow + primitives only. Complex flows (multiple exchanges, mint + swap, etc.) may yield `(none)` until more strategy patterns are added in `infer_strategy_from_economic`.
