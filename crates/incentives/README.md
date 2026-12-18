# paralens-incentives

Incentive-program intelligence for Merkl campaigns. It covers:

- **Ingestion**: Merkl campaigns and opportunities, kept in a content-addressed snapshot archive (`merkl/`).
- **Positions**: rebuilt from ERC-20 `Transfer` logs, not from classified transactions (`positions/`).
- **Economics**: derived program metrics, including efficiency, leverage and independent capital (`economics/`, `cohort/`).
- **Runs**: sealed, replayable measurement runs with typed refusals (`run/`, `store/`, `verify/`).

From `paralens-txn` it uses only the HyperSync provider, the transfer-log query and the blob store. Storage is either a file store or Postgres (`sqlx`, `migrations/`).

The product built on this crate was abandoned on 2026-12-12; the decision record is on `archive/incentives` under `docs/products/incentives/`. The crate is kept as a reusable library.
