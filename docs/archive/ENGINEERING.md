# Paralens Engineering Guidelines

Internal standard for all current and future modules.
Applies to: reconstruction, causal graphs, primitives, strategy layer, PnL computation, and any analytical layer built on top.

---

## 1. Foundational Principles

### 1.1 Determinism Is Non-Negotiable

Every function that transforms on-chain data must produce identical output given identical input, across runs, machines, and time. No randomness, no clock-dependent logic, no floating-point arithmetic in value paths. Sorting must use explicit total orders with documented tie-breaking — never rely on insertion order or hash-map iteration.

Deterministic identity (e.g. `movement_id`) must derive from **content and provenance**, not from positional indices that shift under reordering. Any new identifier scheme must follow this principle.

### 1.2 EVM Semantics Are the Source of Truth

All reconstruction and analytical logic must respect EVM execution semantics exactly:

- Reverted transactions produce **zero** state changes. No movements, no flow, no primitives.
- Gas is metadata, never a movement or a primitive.
- Execution order follows EVM frame semantics: value transfer occurs at frame entry, logs emit during execution, DFS order governs trace interpretation.
- `delegatecall` changes `msg.sender` and execution context — any layer that reasons about "who executed what" must account for this.

When EVM semantics conflict with analytical convenience, EVM semantics win. Document the discrepancy if a heuristic is used instead, and mark the output with a quality signal.

### 1.3 Correctness Before Performance

Optimize only after correctness is proven by tests against known transactions. A correct slow path is always preferred over a fast path that silently misattributes value. Performance work must never weaken invariants.

---

## 2. Architecture & Module Boundaries

### 2.1 Layered Pipeline — Strict Direction

Data flows in one direction through well-defined layers:

```
Ingestion → Boundary → Attribution → Movements → Transfers → [Future: Primitives → Strategy → PnL]
```

**Rules:**

- A layer may only depend on layers below it or at the same level.
- No layer may reach back into a layer above it.
- Cross-layer communication happens through types defined at the boundary between them, never through shared mutable state.
- The orchestration layer (`process_raw_transaction`, `PipelineRunner`) is the only code permitted to compose across layers. Individual layers must not call into unrelated siblings.

### 2.2 Module Responsibility — One Job, Well-Defined

Each module owns exactly one concern:


| Module        | Owns                                                 | Does NOT Own                                      |
| ------------- | ---------------------------------------------------- | ------------------------------------------------- |
| `boundary`    | Raw data normalization, provider-agnostic structs    | Interpretation of what data means                 |
| `attribution` | Call-tree → frame assignment, log reconciliation     | Movement extraction, value aggregation            |
| `movements`   | Structural movement extraction, execution ordering   | Semantic meaning of movements (that's primitives) |
| `transfers`   | Canonical transfer projection, self-transfer removal | Grouping, netting, or strategy interpretation     |
| `pipeline`    | Orchestration, cache coordination, truth routing     | Any transformation logic                          |
| `cache`       | Storage and retrieval contract                       | Cache invalidation policy decisions               |


Future modules must follow the same principle. If a module's responsibility cannot be stated in one sentence, it is too broad.

### 2.3 Future Layers — Placement Rules

**Causal graph:** Sits above movements. Consumes `Vec<Movement>` and `AttributedTransaction` (when available). Produces a DAG of causal relationships. Must not modify or reinterpret movement data — only annotate and link.

**Primitives:** Sits above causal graph. Groups movements and causal edges into named on-chain operations (swap, bridge, liquidation, etc.). A primitive is a *pattern over movements*, not a new data source. Primitive detection must be pure functions over movements + optional causal context.

**Strategy layer:** Sits above primitives. Composes primitives into higher-order intent (e.g. "opened a leveraged long via flash loan"). Must never bypass primitives to read raw movements directly.

**PnL computation:** Sits above strategy. Consumes primitives and/or strategy output plus price feeds. Gas cost (`GasAccounting.total_cost()`) is factored in here, not in movements or transfers. PnL is the only layer where external price data enters the system.

### 2.4 No God Modules

If a future module needs to coordinate across multiple layers (e.g. "reconstruct, detect primitives, compute PnL"), create a thin orchestration function — not a monolithic module that inlines all logic. Follow the pattern established by `process_raw_transaction`.

---

## 3. Type Design

### 3.1 Enums for Classification, Structs for Data

Use enums to model finite, well-known categories (`AssetId`, `MovementOrigin`, `CallType`, `ExecutionOutcome`, `DataQuality`). Use structs for composite data records (`Movement`, `Transfer`, `ExecutionFrame`).

Never use raw strings for classification. If a new category is needed, add a variant to the enum. String-typed fields are reserved for opaque provider data (e.g. `error: Option<String>` on traces) where the domain is unbounded.

### 3.2 Explicit Quality Signals

Every analytical output must carry or be derivable with a quality signal. The existing `DataQuality` enum (`Canonical`, `Degraded`, `ValidationRequired`, `Unavailable`) sets the pattern. New layers must propagate quality — if an input is `Degraded`, any output derived from it is at best `Degraded`.

Quality must never be silently lost. If a layer cannot determine quality, it must be `ValidationRequired`, not `Canonical`.

### 3.3 Provenance Is Mandatory

Every derived value must be traceable to its source. Movements carry `origin`, `log_index`, `trace_raw_index`, `origin_trace`, and `origin_uncertain`. Future types must maintain equivalent provenance chains so that any analytical output can be audited back to raw on-chain data.

This is not optional metadata — it is a correctness requirement for any system operating on real money flow.

### 3.4 Stable Identity

Identifiers (`movement_id`, `transfer_id`, future `primitive_id`, `flow_id`) must be deterministic content hashes. They must remain stable when:

- The surrounding collection is reordered
- New upstream movements are inserted (unless the identified entity itself changed)
- The code is refactored

Use the established pattern: Keccak256 over a canonical wire encoding of the entity's defining fields. Positional indices (e.g. `execution_index`) are metadata, not identity.

### 3.5 Immutability After Construction

Types returned from layer functions should be treated as immutable. The only exception is the reconciliation pattern where attribution is constructed, then mutated in a bounded reconciliation step, then frozen. This is acceptable when:

- The mutation is clearly scoped (single function, documented purpose)
- The type is not yet returned to the caller
- Post-mutation validation runs before the value escapes

New layers should prefer constructing final values in one pass. If staged mutation is required, document the lifecycle.

---

## 4. Error Handling

### 4.1 Error Hierarchy

Each module defines its own `thiserror` enum. The top-level orchestration error (`ReconstructionError`) wraps sub-errors with `#[from]`. New top-level layers (e.g. `PrimitiveError`, `PnlError`) must follow the same structure.

**Rules:**

- Module errors must be exhaustive — no catch-all `Other(String)` unless wrapping truly opaque third-party errors.
- Use `#[error(transparent)]` for wrapping, `#[error("descriptive message: {0}")]` for domain variants.
- Never panic in library code. Return `Result` or silently skip (with documented rationale, e.g. "zero-value movements are filtered, not errored").

### 4.2 Skip vs Error

Some conditions are "not an error, just not relevant" (e.g. zero-amount movements, self-transfers, logs with no matching topic). These are filtered silently — they are expected data, not exceptional conditions.

Other conditions indicate data corruption or unexpected provider behavior (e.g. missing tx hash, mismatched log counts). These must be errors.

The boundary between skip and error must be explicit and documented. When in doubt, error — silent skips are harder to debug.

### 4.3 No Panics in Data Paths

`unwrap()` and `expect()` are forbidden on data derived from external sources (RPC responses, provider data, user input). Use `ok_or()`, `unwrap_or()`, or propagate with `?`. The only acceptable `unwrap()` is on values proven by construction (e.g. a slice known to be the right length from a preceding check).

---

## 5. Trait Design & Abstraction Boundaries

### 5.1 Traits for External Boundaries Only

Traits (`ChainProvider`, `TraceRpc`, `TraceCache`) exist at the system boundary where implementations vary (different RPC providers, different cache backends). Internal logic does not use traits — it uses concrete types and functions.

New traits must justify their existence by naming at least two real implementations (including test mocks). Do not introduce traits for "future extensibility" — add them when the second implementation arrives.

### 5.2 Async Traits for I/O, Sync Functions for Computation

All I/O-bound operations (RPC, cache, network) use `async_trait`. All pure computation (movement reconstruction, canonicalization, hashing, primitive detection, PnL math) must be synchronous. This separation makes computation testable without async runtimes and prevents accidental I/O in hot paths.

### 5.3 Arc for Runtime Composition

When the orchestration layer needs to compose over trait objects, use `Arc<dyn Trait>`. This is the established pattern in `PipelineRunner`. Do not use `Box<dyn Trait>` for shared async resources — `Arc` is required for `Send + Sync` across task boundaries.

---

## 6. Testing Standards

### 6.1 Synthetic-First Testing

Every transformation function must be testable with synthetic inputs constructed in-process, without requiring network access or provider credentials. The `raw_tx(...)` helper pattern used in timeline tests is the model.

### 6.2 Live Integration Tests Are `#[ignore]`

Tests that require real RPC endpoints or provider keys must be `#[ignore]` and `#[tokio::test]` with `flavor = "multi_thread"`. They must read credentials from environment variables, never from hardcoded values.

### 6.3 Invariant Coverage

For each module, identify and test structural invariants:

- **Movements:** `execution_index` is dense `0..N-1`. No zero-amount movements after canonicalization. No self-transfers after canonicalization. Reverted transactions produce empty output.
- **Transfers:** Same invariants as movements, plus `transfer_id` stability under reordering.
- **Attribution:** Frame count matches or exceeds trace count. Log reconciliation preserves log count. Validation catches structural mismatches.
- **Future layers:** Define invariants before writing implementation. Invariant tests are not optional — they are the primary correctness mechanism.

### 6.4 No Test-Only Code in Library

Test helpers, synthetic constructors, and mock implementations live in `tests/` or `#[cfg(test)]` blocks within the module. The library's public API must not expose test-only functionality.

Exception: `movement_id_synthetic` is acceptable because it serves a legitimate non-test use (debugging/analytics tools), and is clearly documented as non-production.

---

## 7. Data Flow Contracts

### 7.1 Boundary Normalization

All provider-specific data must be normalized into boundary types (`RawTransaction`, `RawLog`, `RawTrace`) before any logic touches it. No downstream code should reference provider SDK types. This ensures provider changes are isolated to `boundary.rs` and `ingestion/`.

### 7.2 Canonical Ordering

Every collection returned by a layer function must be in a defined, documented order. "Undefined order" is not acceptable for any collection that crosses a module boundary.

- Logs: `log_index` ascending (receipt order)
- Traces: depth-first (`trace_address` lexicographic)
- Movements: `execution_index` ascending (causal order)
- Transfers: same as movements, with tie-breaking documented in `canonicalize_transfers`

Future layers must define and document their ordering guarantees.

### 7.3 Filtering Rules

- Zero-amount movements/transfers are removed during canonicalization, not during extraction.
- Self-transfers (`from == to`) are removed during canonicalization.
- Failed transactions produce empty movement/transfer vectors at the extraction entry point.

These rules must not be duplicated across layers. Each filter is applied exactly once, at the documented stage.

---

## 8. Naming & Code Organization

### 8.1 Module Naming

Modules are named for what they represent, not what they do: `movements` (not `extract_movements`), `attribution` (not `attribute_calls`), `pipeline` (not `run_pipeline`).

Function names describe the transformation: `reconstruct_movements`, `canonicalize_transfers`, `attribute_from_call_tree_with_context`, `classify_truth_requirement`.

### 8.2 Visibility

- `pub` for the crate's external API (re-exported through `lib.rs`)
- `pub(crate)` for cross-module internals (e.g. topic constants, wire encoding)
- `pub(super)` or private for module-internal helpers

Default to the most restrictive visibility. Promote only when a consumer outside the module demonstrably needs access.

### 8.3 Constants

Topic hashes and protocol-level constants are `pub(crate) const` byte arrays with doc comments naming the event signature. They live in the module that uses them. Do not centralize constants into a shared `constants.rs` — co-locate them with their consumers.

### 8.4 Documentation

Module-level `//!` doc comments are required for every module. They must state:

1. What layer this module belongs to
2. What it produces
3. Key invariants or known limitations

Function-level docs are required for all public functions. Internal functions need docs only when the logic is non-obvious.

---

## 9. Concurrency & Async Discipline

### 9.1 Task Spawning

Only the orchestration layer (`pipeline`, top-level callers) may spawn tasks. Library functions must not implicitly spawn background work. If parallelism is needed, the caller provides it (e.g. `tokio::spawn` at the call site, or `join!` over multiple `process_transaction` calls).

### 9.2 Shared State

`Arc<dyn TraceCache>` and similar shared resources are passed as constructor arguments, not as globals. No `lazy_static`, no `once_cell` for mutable shared state. Immutable configuration (e.g. topic constants) may use `const`.

### 9.3 Backpressure

When processing transaction batches, the caller is responsible for concurrency limits. Library functions must not internally throttle or queue — they process one unit of work and return.

---

## 10. Extending the System

### 10.1 Adding a New Layer

1. Create a new module directory under `src/reconstruction/` (or a new top-level module if it is not reconstruction-specific).
2. Define a `mod.rs` with module-level docs stating layer position and inputs/outputs.
3. Define types in `types.rs`, errors in `error.rs`.
4. Expose the public API through `mod.rs` `pub use` statements.
5. Wire orchestration in the parent module (e.g. `reconstruction/mod.rs` or a new top-level orchestrator).
6. Add synthetic unit tests in `tests/` or `#[cfg(test)]` modules.
7. Define and document invariants before writing implementation.

### 10.2 Adding a New Provider

1. Implement the relevant trait (`ChainProvider`, `TraceRpc`).
2. Add a `ProviderId` variant.
3. Normalize all provider-specific data into boundary types within the implementation.
4. Add an `#[ignore]` integration test.

### 10.3 Modifying Existing Types

Adding a field to `Movement`, `Transfer`, or `AttributedTransaction`:

1. Add the field with a sensible default or `Option<T>`.
2. If the field affects identity, update the hash function. This is a breaking change — document it.
3. Update all construction sites (the compiler will enforce this for non-optional fields).
4. Update canonicalization sort keys if the field participates in ordering.
5. Update invariant tests.

Removing a field or changing semantics requires a schema version bump in `PipelineRunner` and cache invalidation.

---

## 11. Anti-Patterns — Explicitly Forbidden

- **Floating-point in value paths.** All amounts are `U256`. Price feeds entering at PnL layer may use fixed-point or rational representations, never IEEE 754 floats.
- **String-typed enums.** If the domain is finite and known, use an enum.
- **Silent data loss.** If a log, trace, or movement is dropped, it must be because of a documented filter rule, not an unhandled `None`.
- **Cross-layer imports.** A module must not import from a module that depends on it.
- **Mutable shared state.** No global mutable state. No `RefCell` in shared contexts. No `Mutex` unless behind an async-aware wrapper (`tokio::sync::Mutex`).
- **Implicit ordering assumptions.** If code depends on data being sorted, assert or document it. Do not assume upstream sorting is stable across refactors.
- **Debug artifacts in production paths.** `dbg!()` calls must not remain in committed code on production paths.
- **Catch-all error variants.** `Other(String)` or `Unknown(anyhow::Error)` are last resorts, not defaults.

---

## 12. Review Checklist — Before Merging Any New Layer

- Module-level doc comment present and accurate
- Error type defined with `thiserror`, integrated into parent error hierarchy
- All public types derive `Debug`, `Clone`, `PartialEq`, `Eq` where meaningful
- Quality signals propagated (not silently upgraded)
- Provenance fields present on all derived types
- Deterministic output — no ordering instability, no randomness
- Invariants documented and tested
- No `unwrap()` on external data
- No `dbg!()` in non-test code
- Visibility minimized (`pub(crate)` preferred over `pub` for internals)
- Async only for I/O — computation functions are synchronous
- Existing tests still pass
- New integration test added if new provider or RPC call introduced

