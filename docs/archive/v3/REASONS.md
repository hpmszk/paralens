You’re right. The task is not “are motifs implemented?” It is: **what must be true before motif development starts so we do not bake in wrong assumptions and have to rewrite later.**

Hard truth: **100% correctness across all on-chain transactions is impossible from the current data model alone.** We can get to **100% correctness for a declared supported subset** if unsupported/ unverifiable cases fail closed. That means motif readiness requires a very strict prerequisite layer.

**Current Readiness**
NO, not ready to start motif detection yet.

The current code has a good transfer spine, but motif detection would still be forced to guess in too many places.

What we currently have:
- Canonical transfer edges from traces/logs.
- ERC20/ERC721/ERC1155/native lanes.
- Mint/burn sentinels.
- Per-node per-asset deltas.
- Basic actor/operator separation for single ERC-4337 UserOp.
- Conservative `Unknown` classification.
- Wrap/unwrap edge tags.

What is missing before motifs:

1. **Truth Model**
Current TVFG proves conservation only over reconstructed events/transfers. It does not prove actual balance deltas.

Blocking gap:
- Fee-on-transfer tokens.
- Rebasing tokens.
- ERC777/hooks.
- Tokens with misleading/missing `Transfer` logs.
- Internal protocol accounting without token movement.

Required:
- Add optional state/balance diff layer.
- Every transaction gets `balance_truth_status`:
  - `EventOnly`
  - `BalanceDiffVerified`
  - `BalanceDiffMismatch`
  - `Unavailable`
- Motifs that require true balance deltas must refuse to classify unless verified.

2. **Evidence Completeness**
Current edges do not carry enough evidence for motif-level causality.

Missing per transfer/edge:
- `execution_index` should be carried into TVFG edge, not just `frame_index`.
- `log_index`
- `trace_address`
- `origin_uncertain`
- `movement_source`
- raw event topic/data evidence reference
- call sighash/callee frame evidence

Required:
- TVFG edge must retain full provenance from `Transfer`/`Movement`.
- Motif output must reference exact edge IDs and evidence refs.

3. **Actor / Authority Model**
Single AA UserOp support is not enough.

Current:
- `economic_initiator = UserOperationEvent.sender`.
- This is smart account sender, not signer/owner.

Blocking gaps:
- Multi-UserOp bundles unsupported.
- Smart-wallet owner/signature/module/session key unverified.
- EIP-2771 trusted forwarders unsupported.
- Relayers/metatx unsupported.
- Multisig execution actor vs beneficiary unresolved.

Required:
- Separate:
  - `tx_signer`
  - `execution_operator`
  - `account_sender`
  - `authorization_subject`
  - `economic_beneficiary_candidates`
- Mark authority as:
  - `Proven`
  - `ProtocolDeclared`
  - `Candidate`
  - `Unknown`
  - `Unsupported`
- For motif detection, never use `tx.from` as “actor” unless authority policy allows it.

4. **Multi-Intent / Bundle Segmentation**
Motifs need boundaries. Current TVFG is one tx-wide graph.

Blocking gaps:
- Multi-UserOp bundle.
- Multicall with independent intents.
- Aggregator split routes.
- Flashloan envelope with inner swaps.
- Batch execution by bots.

Required:
- Add `FlowScope` / `IntentScope` abstraction:
  - whole transaction
  - per UserOp
  - per multicall item when decodable
  - per flashloan envelope
  - per route segment
- If scope cannot be deterministically segmented, classify as `UnsupportedSegmentation`.

5. **Identity Normalization**
Wrap/unwrap is not enough.

Blocking gaps:
- WETH identity role depends on `ChainSpec`, but CLI uses `ChainSpec::default()`.
- Other canonical wrappers absent.
- Bridges/wrapped representations are not identity.
- Vault receipt tokens are not identity.

Required:
- Populate chain spec with known wrapper codehash/address data.
- Create `SemanticAssetRelation`:
  - `IdentityWrapper`
  - `ReceiptToken`
  - `DebtToken`
  - `BridgeRepresentation`
  - `UnknownRelation`
- Motifs must know ETH/WETH is identity, but aToken/LP/debt token is not.

6. **Protocol Evidence Registry**
Generic deltas are insufficient for liquidations, lending, bridges, vaults, flashloans.

Required registry:
- Event signatures.
- Function selectors.
- Known protocol contracts/codehashes.
- Pool/vault/debt/share token relationships.
- Flashloan events/callbacks.
- Liquidation events.
- Bridge deposit/withdraw events.

Without this:
- Swap may be inferred structurally only in simple cases.
- Liquidation cannot be proven.
- Position open/close cannot be proven.
- Bridge cannot be proven.

7. **Motif Taxonomy and Proof Contracts**
Before coding detectors, define exact predicates.

Minimum motif schema:
- `kind`
- `status`
- `confidence`
- `scope_id`
- `actor_subject`
- `counterparties`
- `input_edges`
- `output_edges`
- `fee_edges`
- `residual_edges`
- `evidence_refs`
- `unknown_reasons`

Required invariant:
- No motif label without required evidence.
- Every consumed edge must be accounted for.
- Edge overlap must be explicit:
  - `Exclusive`
  - `SharedByEnvelope`
  - `Residual`
  - `Unclassified`

8. **Golden Corpus**
You need hand-labeled fixtures before motif code.

Minimum corpus:
- Direct swap.
- Router swap.
- Multi-hop swap.
- Split aggregator swap.
- WETH wrap.
- Unwrap.
- Flashloan arbitrage.
- Liquidation.
- Lending deposit/withdraw/borrow/repay.
- LP mint/burn.
- NFT sale with ERC20 payment.
- ERC4337 single UserOp.
- ERC4337 multi-UserOp bundle.
- Fee-on-transfer token.
- Rebase/accounting mismatch.
- Proxy/delegatecall-heavy transaction.

Each fixture must define:
- expected actor/authority status
- expected scopes
- expected motif(s)
- exact edge refs per motif
- expected residual/unclassified edges
- required unknown reasons

**Prerequisite Build Order**
1. Expand TVFG edge provenance.
2. Add `balance_truth_status`.
3. Add authority model beyond `tx_from`/single AA sender.
4. Add `FlowScope` segmentation primitives.
5. Wire chain spec for wrappers/EntryPoints.
6. Define motif schemas and proof contracts.
7. Build golden corpus.
8. Only then implement first motifs:
   - `IdentityWrap`
   - `LinearTransfer`
   - `BinaryExchange`
   - `SplitSwap`
   - `RoundTrip/FlashLoan`

**100% Correctness Definition**
Use this definition, or the project will drift:

> The system is 100% correct when every emitted motif is provably supported by available evidence, and every unsupported or unverifiable case is explicitly marked unknown/unsupported with machine-readable reasons.

Not:

> The system labels every transaction.

So the immediate goal is not more classification. It is **perfect refusal discipline plus complete evidence plumbing**. Motif detection should start only after that.


A rich registry helps a lot, but it does **not** replace state diff. It can get you near high-coverage **intent classification** for mainstream DeFi if you design it as an evidence registry, not a label registry.

It solves:
- “Which contract family is this?”
- “Which event/call proves this action?”
- “Which token is receipt/debt/LP/bridge representation?”
- “Which edges belong to this protocol action?”
- “When should we refuse classification?”

It does **not** fully solve:
- fee-on-transfer actual received amount
- rebasing balance truth
- silent internal accounting with no event
- true AA signer/owner behind smart wallet
- cross-chain bridge completion
- private MEV bundle intent

So the target should be: **95% classification coverage for supported high-volume public patterns, with explicit `Unknown/Unsupported` for unverifiable cases.**

**Registry Dataset To Build**
1. **Protocol Contract Registry**
For every known protocol deployment:
```text
chain_id
address
protocol
protocol_version
contract_role
deployment_block
retired_block optional
confidence
source
```

Roles:
- router
- aggregator
- pool
- vault
- lending_pool
- debt_token
- collateral_token
- LP_token
- staking_contract
- bridge_gateway
- bridge_token
- flashloan_provider
- oracle
- permit/approval helper
- AA entrypoint
- paymaster
- marketplace
- settlement_contract

2. **ABI Selector Registry**
Function selectors:
```text
selector
canonical_signature
protocol
contract_role
semantic_action
required_args
confidence
```

Actions:
- swap
- exact_input_swap
- exact_output_swap
- add_liquidity
- remove_liquidity
- deposit
- withdraw
- borrow
- repay
- liquidate
- flashloan
- bridge_deposit
- bridge_withdraw
- settle_order
- mint_position
- burn_position
- claim_rewards
- wrap
- unwrap

3. **Event Signature Registry**
Events are more important than function selectors because routers can call many protocols.

```text
topic0
event_signature
protocol
semantic_action
indexed_fields
data_fields
edge_linking_rules
```

Must include:
- Uniswap V2/V3/V4 swap/mint/burn/collect
- Curve exchange/add/remove liquidity
- Balancer swap/flashloan/pool balance change
- Aave borrow/repay/deposit/withdraw/liquidation/flashloan
- Compound supply/withdraw/borrow/repay/liquidate
- Maker vault events
- Morpho supply/borrow/repay/liquidate
- ERC4626 deposit/withdraw
- major bridge deposit/withdraw events
- NFT marketplace order filled events
- CowSwap/0x/1inch/Paraswap settlement events

4. **Asset Relationship Registry**
This is critical.

```text
chain_id
asset
underlying_assets
relationship_type
protocol
contract
start_block
end_block optional
```

Relationship types:
- wrapped_native_identity
- ERC4626_share
- LP_share
- debt_token
- collateral_token
- rebasing_token
- fee_on_transfer_token
- bridge_representation
- staked_derivative
- receipt_token
- synthetic_derivative

This lets you distinguish:
- WETH mint = identity wrap
- aUSDC mint = lending deposit
- cUSDCv3 balance = lending position
- LP mint = liquidity add
- bridge token mint = bridge representation
- debt burn = repay/liquidation

5. **Pool Registry**
For swaps you need pool structure.

```text
chain_id
pool_address
protocol
pool_type
token0
token1
tokens[]
fee_tier
factory
created_block
```

Pool types:
- constant_product
- concentrated_liquidity
- stable_swap
- weighted_pool
- hybrid
- orderbook/settlement

This lets you validate that a two-token exchange is actually a pool swap.

6. **Router/Aggregator Registry**
```text
chain_id
router_address
protocol
version
known_entry_selectors
settlement_events
route_call_patterns
```

Needed for:
- 1inch
- 0x
- Paraswap
- Uniswap Universal Router
- CowSwap settlement
- Matcha
- Kyber
- Odos
- OpenOcean
- LI.FI / Socket / Stargate routers

7. **Bridge Registry**
```text
chain_id
bridge_contract
protocol
remote_chain_id optional
canonical_token
wrapped_token
deposit_events
withdraw_events
message_events
```

Bridge classification should usually be `BridgeDepositLocal` or `BridgeWithdrawLocal`, not “complete bridge,” unless remote evidence exists.

8. **AA Registry**
Even without userOp RPC, receipt logs are enough for some AA.

```text
chain_id
entrypoint_address
version
user_operation_event_topic
sender_field
paymaster_field_if_available
known_paymaster_addresses
known_account_factory_addresses
```

You can classify:
- single UserOp sender
- bundler/operator
- paymaster when event exposes it or calldata can decode it

You cannot prove owner/signer without account-specific validation data.

**How Much Data For Near 95%?**
You cannot know from theory. You need to measure against your target transaction distribution.

But a practical target for Ethereum/mainnet-style DeFi:

**Phase 1: high-volume coverage**
- Top 100 protocols by transaction count/volume per chain.
- Top 500 router/pool/vault/bridge contracts per chain.
- Top 5,000 token contracts with metadata and risk flags.
- Top 50,000 pools for major DEXes, preferably generated from factory events.
- All canonical EntryPoint deployments.
- All WETH/native wrapper deployments.

This likely gets strong coverage for common DeFi transactions, but not 95% of all transactions because spam, transfers, bots, NFTs, CEX wallets, weird tokens, and custom contracts dominate raw count.

**Phase 2: realistic 95% for DeFi motifs**
For “95% of classifiable DeFi motif volume,” build:
- Uniswap V2/V3/V4
- Curve
- Balancer
- Sushi
- Pancake
- Aerodrome/Velodrome style forks
- 1inch
- 0x
- Paraswap
- CowSwap
- Odos
- Aave
- Compound
- Morpho
- Maker/Spark
- ERC4626 vault standards
- Lido/staking derivatives
- major bridges: Stargate, Across, Hop, Synapse, LayerZero/OFT, Wormhole, Circle CCTP
- major NFT marketplaces if NFT motifs matter

Data scale:
- **Protocols:** 100-200
- **Contract deployments:** 10k-100k depending chains
- **Pools:** 100k-1M across chains if broad
- **Selectors/events:** 1k-5k high-quality semantic entries
- **Asset relationships:** 10k-100k
- **Golden labeled txs:** at least 1,000 to start, 10,000+ for confidence

**Most Important Dataset**
If you can only build one thing first: build the **event/action registry + asset relationship registry**.

That gives the biggest correctness jump because it tells you:
- this mint is LP/vault/debt/wrap/bridge
- this burn is withdraw/repay/remove liquidity/unwrap
- this swap event belongs to a real pool
- this transfer pair is not enough evidence by itself

**Classification Policy With Registry**
Use tiers:

- `Proven`: protocol event/call + edge refs close.
- `Structural`: TVFG deltas close, but no protocol event. Use only for simple transfer or strict binary exchange.
- `Candidate`: registry hints exist but edge closure incomplete.
- `Unknown`: insufficient evidence.
- `Unsupported`: known pattern but missing required data, e.g. multi-UserOp segmentation.

For 100% correctness, only expose `Proven` and very strict `Structural` as real motifs. Everything else stays non-final.

**Bottom Line**
A rich registry can get you close to 95% practical DeFi classification coverage if it includes:

1. protocol contracts  
2. function selectors  
3. event signatures  
4. pool composition  
5. asset relationships  
6. router/aggregator semantics  
7. bridge local semantics  
8. AA EntryPoint/paymaster/account metadata  

But “95%” must be measured against a labeled corpus. Without state diff, the honest guarantee is:

> near-95% coverage for registry-supported, event-observable protocols, with explicit refusal for unverifiable balance truth.

Yes: **without a protocol registry, you cannot get best-in-class classification correctness.** You can still build a useful truth infrastructure, but it will be mostly **ledger truth + structural candidates**, not reliable intent truth.

The key distinction:

- **On-chain value truth:** “these assets moved between these addresses”
- **Structural economic truth:** “these deltas look like an exchange / mint / burn / round trip”
- **Protocol intent truth:** “this was a Uniswap swap / Aave liquidation / ERC4626 deposit / bridge deposit”

The current TVFG can support the first two partially. The registry is what lets you prove the third.

**Why Registry Is Necessary**
A transfer graph alone is underdetermined. The same shape can mean different things.

Example: `user sends USDC`, `user receives token X`.

Could be:
- DEX swap
- OTC transfer
- vault deposit receipt
- bridge deposit mint
- liquidation reward
- NFT sale payment plus token receipt
- repayment plus collateral withdrawal
- malicious wash flow
- protocol fee rebate

The transfer graph does not contain the semantic contract that says which one it is.

Mint example:

`0x0 -> user shareToken`, `user -> contract USDC`

Could be:
- ERC4626 deposit
- LP add liquidity
- lending supply
- bridge mint
- staking receipt
- wrapped asset
- synthetic mint
- scam token mint

Without knowing the contract/token relationship, any specific label is guessing.

Burn example:

`user -> 0x0 token`, `contract -> user asset`

Could be:
- vault withdraw
- LP remove liquidity
- repay debt
- unwrap
- bridge burn
- liquidation side effect

Again: same topology, different intent.

So the registry is not “ABI parser decoration.” It is **semantic evidence**.

**But You Are Also Right**
You should not fail just because protocol evidence is missing.

If protocol evidence is missing, the system should still produce truth at lower layers:

1. **Ledger truth**
   Always emit:
   - edges
   - deltas
   - mint/burn
   - frame/log evidence
   - uncertainty flags

2. **Structural truth**
   Emit conservative structural motifs only when mathematically closed:
   - `StructuralTransfer`
   - `StructuralTwoAssetExchangeCandidate`
   - `StructuralRoundTripCandidate`
   - `MintBurnFragment`
   - `UnresolvedFlow`

3. **Protocol truth**
   Emit only when registry/call/event evidence proves it:
   - `UniswapV3Swap`
   - `AaveLiquidation`
   - `ERC4626Deposit`
   - `BridgeDepositLocal`
   - `FlashLoan`

So missing protocol evidence should not mean “fail transaction.” It should mean:

> “We can prove the ledger. We can maybe prove a structural pattern. We cannot prove protocol intent.”

That is the infrastructure posture.

**Correct Mental Model**
Think of classification as layered confidence, not one label.

```text
Raw execution
  ↓
Canonical ledger truth
  ↓
Structural economic patterns
  ↓
Protocol-backed motifs
  ↓
Human intent narrative
```

Each layer can exist without the layer above it.

If registry is missing:
- do not fail ledger
- do not fail TVFG
- do not invent protocol motif
- emit structural candidate or unknown

**What “Best Classification” Requires**
For best classification, you need both:

1. **Graph closure**
   The edge/delta math must close:
   - who lost what
   - who gained what
   - which edges form the motif
   - what residual edges remain

2. **Semantic proof**
   The protocol evidence must explain the graph:
   - function selector
   - event signature
   - known pool/vault/bridge relationship
   - token relationship
   - contract role

Without graph closure, registry labels can lie.

Without registry, graph shapes are ambiguous.

Best correctness needs both.

**Example Decision Policy**
For a two-token exchange shape:

- If pool is in registry and swap event exists:
  `ProvenSwap`

- If pool unknown but exact two-party, two-asset sign-flip closes:
  `StructuralExchange`

- If router involved and route cannot be closed:
  `ExchangeCandidate`

- If multiple unrelated deltas:
  `UnknownMultiAssetFlow`

No failure. No lie.

For mint:

- WETH contract known + deposit event:
  `IdentityWrap`

- ERC4626 vault known + Deposit event:
  `VaultDeposit`

- LP token known + Mint/AddLiquidity event:
  `LiquidityAdd`

- Unknown mint with payment edge:
  `MintAgainstAssetCandidate`

- Unknown mint alone:
  `UnresolvedMint`

Again: no failure, no false precision.

**What The Registry Solves**
A rich registry solves:
- contract role
- token relationship
- event meaning
- selector meaning
- pool composition
- vault/share/debt semantics
- bridge local semantics
- router/aggregator interpretation
- flashloan/liquidation proof

It lets you upgrade:
- `Candidate` → `Proven`
- `UnknownMint` → `VaultDeposit`
- `TwoAssetExchange` → `Swap`
- `RoundTrip` → `FlashLoan`
- `BurnForAsset` → `Repay` or `Withdraw`
- `LocalEscrow` → `BridgeDepositLocal`

**What The Registry Does Not Solve**
Even a rich registry does not prove:
- actual balance deltas for fee-on-transfer tokens
- rebasing changes without state/balance diff
- off-chain intent
- AA owner/signer unless logs/calldata expose it
- cross-chain bridge completion
- private bundle strategy
- malicious contracts emitting deceptive events

So registry improves semantic coverage, but the system must keep refusal modes.

**The Architecture You Want**
You want outputs like:

```text
ledger_status: complete
balance_truth: event_only
structural_classification:
  kind: two_asset_exchange
  status: closed
  confidence: structural
protocol_classification:
  kind: unknown
  reason: missing_protocol_evidence
final_intent:
  kind: structural_exchange
  certainty: not_protocol_proven
```

Or:

```text
ledger_status: complete
balance_truth: event_only
structural_classification:
  kind: two_asset_exchange
  status: closed
protocol_classification:
  kind: uniswap_v3_swap
  evidence: [swap_event, pool_registry, token_pair]
final_intent:
  kind: swap
  certainty: proven_protocol
```

This avoids failing while still protecting correctness.

**Bottom Line**
Without protocol registry:
- You can build strong ledger truth.
- You can build conservative structural motifs.
- You cannot get best intent classification.
- You will either underclassify or misclassify.

With protocol registry:
- You can prove many real intents.
- You can approach high practical coverage.
- You still need unknown/unsupported states for unverifiable cases.

So yes, build the registry. But design the classifier so the registry **upgrades evidence**, not so missing registry data collapses the transaction.

No. **Protocol registry should come before serious motif detection**, but not before *all* motif work.

Best order:

1. **Build motif framework first**
   Not real detectors yet. Just the infrastructure:
   - motif structs
   - evidence refs
   - confidence/status model
   - edge coverage rules
   - residual edges
   - `Unknown` / `Candidate` / `Proven`
   - test harness

2. **Build core registry next**
   Minimal but high-quality:
   - known wrappers
   - EntryPoints
   - major DEX pool events
   - major routers
   - ERC4626 events
   - Aave/Compound/Morpho events
   - bridge events
   - token relationship dataset

3. **Then build motif detectors**
   Each detector uses:
   - TVFG structural closure
   - registry evidence where needed
   - refusal if evidence is insufficient

So the sequence is:

```text
TVFG prerequisites
→ motif output framework
→ protocol registry foundation
→ strict motif predicates
→ golden corpus
→ expand registry + detectors together
```

**Why Not Motifs First?**
If you build `Swap`, `Liquidation`, `Deposit`, `Bridge`, etc. before registry, you’ll encode guesses into the detector. Later, when registry arrives, you’ll rewrite the logic.

Example:
- Without registry, mint + deposit might become `Deposit`.
- Later registry shows it was LP add, bridge mint, WETH wrap, or debt accounting.
- Your early detector becomes wrong by design.

**Why Not Full Registry First?**
Because “full registry” never ends. You need the motif framework to tell you what data the registry must contain.

So build a small skeleton first:

```rust
Motif {
  kind,
  status,
  confidence,
  scope,
  edge_refs,
  evidence_refs,
  unknown_reasons,
}
```

Then registry.

Then real detectors.

**Safe Motifs Before Registry**
You can implement only very generic structural motifs before registry:

- `Unknown`
- `StructuralTransfer`
- `StructuralExchangeCandidate`
- `MintFragment`
- `BurnFragment`
- `RoundTripCandidate`
- `IdentityWrap` only for known WETH/native wrapper

But avoid final labels like:
- `Swap`
- `Liquidation`
- `VaultDeposit`
- `Borrow`
- `Repay`
- `Bridge`
- `LPAdd`
- `FlashLoan`

Those require registry evidence.

**Correct Rule**
Protocol registry does **not** come after motif detection.

It comes after the **motif framework**, and before **protocol-level motif detectors**.

Yes. Do **not** make a giant static pool registry the core dependency. Pools are too dynamic, too numerous, and too chain-specific.

Better architecture:

**Registry should store factories and protocol rules, not every pool.**

Instead of:

```text
pool_address -> token0/token1/protocol
```

Prefer:

```text
factory_address -> protocol/version/pool_created_event/init_code_hash
pool_runtime_detector -> how to verify pool
event_signature -> how to classify action
optional cache -> observed pools
```

**Why static pool registry is bad**
- New pools are created constantly.
- Forks deploy thousands of pools.
- Multi-chain coverage explodes quickly.
- Static registry becomes stale.
- Missing pool entry would wrongly downgrade good classifications.
- It creates operational pressure to “sync all pools forever.”

**Correct model**
Use a layered pool identity system:

1. **Known factory registry**
   Stable and small.

```rust
FactoryEntry {
    chain_id,
    factory_address,
    protocol,
    version,
    pool_created_event,
    init_code_hash optional,
    pool_runtime_codehash optional,
}
```

2. **Pool creation event decoding**
   From historical logs or local indexed cache when available.

```rust
PoolCreated {
    pool,
    token0,
    token1,
    fee,
    factory,
    block
}
```

3. **Runtime verification**
   If pool not cached, prove from current transaction evidence:
   - pool emits known `Swap` event
   - pool called by known router/factory family
   - pool runtime bytecode/codehash matches known template
   - pool exposes token0/token1 via calldata/known staticcall if available
   - transfer edges close against event tokens

4. **Observed pool cache**
   Not source of truth, just acceleration.

```rust
ObservedPoolCache {
    pool,
    protocol,
    tokens,
    fee,
    factory,
    first_seen_block,
    evidence_refs
}
```

Cache can be incomplete. Classification should not depend on cache completeness.

**What registry should contain**
Keep these stable datasets:

- factories
- routers
- event signatures
- function selectors
- bytecode/codehash fingerprints
- asset relationship rules
- protocol action schemas
- bridge gateway contracts
- lending/vault core contracts
- wrapper contracts
- EntryPoints

Avoid massive required static datasets for:
- every pool
- every pair
- every LP token if discoverable from factory/events
- every transient clone if bytecode/factory can prove it

**For DEX classification**
A swap can be proven by:

```text
known swap event
+ emitting contract matches known pool runtime/factory pattern
+ transfer deltas close against event assets
```

Static pool address entry is nice, but not mandatory.

**Classification tiers**
If pool is known by factory/cache:

```text
ProtocolSwap(Proven)
```

If pool emits known event and transfer closure is clean, but pool not in cache:

```text
ProtocolSwap(ProvenByRuntimeEvidence)
```

If only transfer structure closes:

```text
StructuralExchange
```

If neither closes:

```text
UnknownFlow
```

**Final correction**
So yes: do not build a “pool registry” as a required canonical table of all pools.

Build a **Pool Identity Resolver**:

```text
factory registry
+ event schemas
+ bytecode/codehash rules
+ observed cache
+ per-tx evidence
```

That gives you future-proof behavior when new pools launch.