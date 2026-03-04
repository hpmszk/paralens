# Full guide: benchmark CSVs, SQL, and regression tests

This guide explains why the regression tests pass with “no data”, how to fill the CSVs with real tx hashes using Dune and Flipside (free), and how to run the runner and tests.

---

## 1. Why `cargo test --test benchmark_regression` passes with “no data”

- **Each test** loads a CSV (e.g. `flashloan_sample.csv`) and the **replay fixture** `tests/fixtures/replay/txs.json`.
- It only runs the engine and asserts for tx hashes that appear in **both** the CSV **and** the replay file.
- **If the CSV has no data rows** (only the header `tx_hash,chain,protocol_hint,notes`): the test loads zero hashes and **exits immediately** — no assertions, so it **passes**.
- **`simple_swap_sample.csv`** has one row: the hash of the single tx in `txs.json`. So that test actually runs the engine on that one tx and asserts; the others have no matching hashes, so they effectively skip.

So: “6 passed” with empty CSVs is expected. To get real coverage you either (A) add tx hashes to the CSVs and run the **runner** with the network, or (B) add tx data to the replay fixture and keep hashes in the CSVs for **offline** regression.

---

## 2. Two ways to use this

| Goal | What to do |
|------|------------|
| **Classify real mainnet txs** (no replay file needed) | Put hashes in CSVs, then run **`tx_benchmark_runner`** with `ENVIO_API_TOKEN`. It fetches each tx and prints inferred strategy. |
| **Offline regression tests** (CI, no network) | Put hashes in CSVs and put the **raw tx data** for those hashes in `tests/fixtures/replay/txs.json`. Then `cargo test --test benchmark_regression` will run the engine on that fixture and assert. |

The runner is for “get hashes → see what the engine says”. The regression test is for “these txs must keep matching our expected strategy”.

---

## 3. CSV format (reminder)

Every benchmark CSV must have a **header** and at least the `tx_hash` column:

```text
tx_hash,chain,protocol_hint,notes
0xabc...def,ethereum,aave-v2,
0x123...456,ethereum,,manual pick
```

- **tx_hash**: required; 0x + 64 hex chars (Ethereum tx hash).
- **chain**, **protocol_hint**, **notes**: optional; for your own notes, not used by the engine.

Save files under:

`paralens/tests/fixtures/semantic_benchmarks/`

e.g. `flashloan_sample.csv`, `arbitrage_sample.csv`, etc.

---

## 4. Getting tx hashes from Dune (free)

### 4.1 Account and query

1. Go to [dune.com](https://dune.com) and sign up (free).
2. Click **Create** → **Query**.
3. You’ll see a SQL editor and a list of datasets/tables on the left.

### 4.2 Run a flash loan query

1. Open in your repo:
   - `tests/fixtures/semantic_benchmarks/sql/dune_flashloan_candidates.sql`
2. Copy the **entire** SQL (e.g. the `SELECT ... FROM aave_v2_ethereum.FlashLoan ... LIMIT 500`).
3. Paste into Dune’s SQL editor.
4. If Dune says the table doesn’t exist, try:
   - **Schema**: switch to “Dune SQL” / “V2” if available.
   - Or search the left-hand schema for “flash” / “aave” and use the table name you see (e.g. `aave_v3_ethereum.FlashLoan`), and adjust the query accordingly.
5. Click **Run**. You should get a result table with at least a **tx_hash** column.

### 4.3 Get the hashes into your CSV

- **Option A – Copy from UI**  
  Select the `tx_hash` column (or the whole table), copy, paste into a spreadsheet, then save as CSV with a header row:  
  `tx_hash,chain,protocol_hint,notes`  
  and one hash per row under `tx_hash`. Save as e.g. `flashloan_sample.csv` in `tests/fixtures/semantic_benchmarks/`.

- **Option B – Dune API (still free tier)**  
  If you have a Dune API key, you can run the query via API and get JSON/CSV. Use the query ID of the saved query and the “execute”/“results” endpoint; write a small script to output a CSV with the same header as above.

### 4.4 Other categories on Dune

- **Arbitrage / multi-hop**: use `sql/dune_arbitrage_candidates.sql` (or `dune_multihop_swap_candidates.sql`) against `dex.trades`; run, then copy the `tx_hash` column into `arbitrage_sample.csv` or `multihop_swap_sample.csv`.
- **Simple swaps**: use `sql/dune_simple_swap_candidates.sql`; copy `tx_hash` into `simple_swap_sample.csv`.

Same idea: run query → take `tx_hash` column → turn into a CSV with header `tx_hash,chain,protocol_hint,notes`.

---

## 5. Getting tx hashes from Flipside (free)

### 5.1 Account and Studio

1. Go to [flipsidecrypto.xyz](https://flipsidecrypto.xyz) and sign up (free).
2. Open **Flipside Studio** (or “SQL” / “Query” in the app).

### 5.2 Run a query and download CSV

1. In your repo, open e.g. `tests/fixtures/semantic_benchmarks/sql/flipside_flashloan_candidates.sql`.
2. Copy the SQL (e.g. `SELECT tx_hash, borrower, asset, amount FROM ethereum.defi.aave_flashloans ...`).
3. Paste into Flipside’s SQL editor.  
   If the table name is wrong (e.g. `ethereum.defi.aave_flashloans` not found), check Flipside’s docs or schema browser for the correct dataset (e.g. “Ethereum”, “DeFi”, “Aave”).
4. Run the query.
5. Use **Download CSV** (free tier allows this). You get a file with at least `tx_hash`.

### 5.3 Turn the download into a benchmark CSV

1. Open the CSV in a spreadsheet or editor.
2. Ensure the first row is the header. If you only need hashes for the benchmark, you can keep only the **tx_hash** column and add the other columns from our schema:
   - Header: `tx_hash,chain,protocol_hint,notes`
   - Each row: your hash, then empty or `ethereum`, empty, empty.
3. Save as e.g. `flashloan_sample.csv` in `tests/fixtures/semantic_benchmarks/`.

Repeat for liquidations (`flipside_liquidations.sql` → `liquidation_sample.csv`), LP (`flipside_lp_add_remove.sql` → `lp_add_remove_sample.csv`), and simple swaps (`flipside_simple_swap_candidates.sql` → `simple_swap_sample.csv`) as needed.

---

## 6. Running the benchmark runner (real txs, with network)

This fetches each tx from the chain (via HyperSync) and runs the semantic engine. No replay file needed.

### 6.1 Get an API token

1. Go to [envio.dev](https://envio.dev) (or the HyperSync/Envio signup link you use).
2. Create a free account and get an **API token** (often called `ENVIO_API_TOKEN` or similar).

### 6.2 Set env and run

From the repo root (`paralens/`):

```bash
export ENVIO_API_TOKEN="your_token_here"
cargo run --bin tx_benchmark_runner -- --input tests/fixtures/semantic_benchmarks/flashloan_sample.csv
```

- **Input**: path to any benchmark CSV that has a `tx_hash` column and the hashes you added.
- **Output**: by default, human-readable lines per tx (outcome, strategy, funding, etc.).

CSV report:

```bash
cargo run --bin tx_benchmark_runner -- --input tests/fixtures/semantic_benchmarks/flashloan_sample.csv --report csv
```

Redirect to a file if you want:

```bash
cargo run --bin tx_benchmark_runner -- --input tests/fixtures/semantic_benchmarks/flashloan_sample.csv --report csv > results.csv
```

So: **fill a CSV with hashes from Dune/Flipside → run the runner with that CSV → inspect strategy/funding per tx.**

---

## 7. Running regression tests (with or without your data)

- **With only the current repo content** (one tx in `txs.json`, one row in `simple_swap_sample.csv`):

  ```bash
  cargo test --test benchmark_regression
  ```

  You get 6 tests; only the simple_swap one actually runs the engine; the rest skip because their CSVs have no rows (or no matching hashes in `txs.json`).

- **After you add hashes to CSVs but no new replay data**  
  The regression tests still only run the engine for hashes that exist in **both** the CSV and `txs.json`. So if you only add hashes to e.g. `flashloan_sample.csv` and do **not** add those txs to `txs.json`, the flashloan test will still “pass” (it will have nothing to check). So for **coverage** you need either:
  - to run the **runner** on those CSVs (section 6), or
  - to add the raw tx payloads for those hashes into `txs.json` (see below), then run the test again.

- **After you add tx data to the replay fixture**  
  If you have a way to fetch raw tx + logs + traces (e.g. your existing replay/fetch tooling) and append to `tests/fixtures/replay/txs.json` in the same schema as the existing entry, then put the same hashes in the right CSVs. After that, `cargo test --test benchmark_regression` will run the engine on those txs and assert the expected strategy per category.

---

## 8. Quick reference: from zero to “100 flash loan hashes”

1. **Dune**: Sign up → New query → Paste `sql/dune_flashloan_candidates.sql` (fix table name if needed) → Run → Copy `tx_hash` column.
2. **CSV**: Create `flashloan_sample.csv` with header `tx_hash,chain,protocol_hint,notes` and one pasted hash per row (optionally set `chain` to `ethereum`). Save under `tests/fixtures/semantic_benchmarks/`.
3. **Runner**:  
   `export ENVIO_API_TOKEN=...`  
   `cargo run --bin tx_benchmark_runner -- --input tests/fixtures/semantic_benchmarks/flashloan_sample.csv`  
   You’ll see inferred strategy and funding per tx.
4. **Regression**: Tests will only assert on txs that are also in `txs.json`. To use regression on these hashes, you’d need to add their full tx data to `txs.json` (e.g. via your fetch/replay pipeline).

Same flow for arbitrage (Dune `dex.trades`), liquidations / LP / simple swaps (Flipside or Dune), using the corresponding `sql/*.sql` files and CSV names from the README.

---

## 9. Summary

| Step | Where | What |
|------|--------|------|
| Get hashes | Dune or Flipside | Run the SQL in `sql/`, get `tx_hash` column. |
| Put hashes in repo | `tests/fixtures/semantic_benchmarks/*.csv` | Header: `tx_hash,chain,protocol_hint,notes`; one hash per row. |
| Classify real txs | Your machine | `ENVIO_API_TOKEN=... cargo run --bin tx_benchmark_runner -- --input <path-to-csv>` |
| Offline regression | Your machine | Add raw tx data to `txs.json` for the same hashes; then `cargo test --test benchmark_regression`. |

The tests passing with “no data” just means: no hashes in the CSV (or no matching hashes in the replay file), so there’s nothing to assert. Once you add hashes and (for regression) replay data, the same commands give you real coverage and results.
