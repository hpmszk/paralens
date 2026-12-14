# Blockchain data and indexing infrastructure (late 2026): providers, coverage, cost, consolidation, and whether owning a data layer is a moat

Research date: 2026-12-14. About 30 searches and fetches. Prices are list prices as shown on vendor pages or in search snippets. Several conflict, and the conflicts are noted. Estimates are labelled **[ESTIMATE]**.

## 1. Coverage: who provides traces, state diffs, historical state, decoded data, contract code history, real-time streams, and cross-chain schemas

### Takeaway
Raw blocks, transactions and logs are available almost everywhere, and much of it is free (BigQuery, AWS S3 Parquet, Envio's free tier). Traces are the first real divider: they are usually an add-on or an enterprise feature. Historical storage at block N and state diffs effectively still need an archive node or a trace_* RPC, through Alchemy, QuickNode, Chainstack or your own Reth/Erigon. Decoding is ABI-based everywhere. Vendors decode verified or submitted ABIs; unverified contracts come back undecoded.

### Cited Findings
**Envio HyperSync / HyperIndex**
- HyperSync's core data is raw logs, transactions and blocks across 82+ chains. **Traces are an add-on, priced on request**, for Ethereum, Base and Gnosis, with more chains on request. They cover internal ETH transfers, calls that emit no event, and reverted calls. Solana HyperSync is new — [Envio HyperSync pricing](https://envio.dev/pricing/hypersync)
- HyperSync and HyperRPC need an API token, and requests without one get HTTP 401 (docs mention a November 2025 start) — [Envio docs: API tokens](https://docs.envio.dev/docs/HyperSync/api-tokens.md)

**Google BigQuery**
- `bigquery-public-data.crypto_ethereum` has a `traces` table of internal transactions from contract execution. It is "updated daily and streamed in real-time" — [Google Cloud blog / docs](https://cloud.google.com/blog/products/data-analytics/ethereum-bigquery-public-dataset-smart-contract-analytics)
- Google's newer "Blockchain Analytics" product (`goog_blockchain_ethereum_mainnet_us`) has full history of blocks, transactions, logs and call traces for EVM chains. **Storage is not billed; users pay only BigQuery query cost** — [Google Cloud Blockchain Analytics overview](https://docs.cloud.google.com/blockchain-analytics/docs/overview?authuser=2)
- The known-issues page says Ethereum has extra tables and schema differences compared with Avalanche, Fantom, Optimism and Tron. I found **no confirmation that Base is covered** — [Known issues](https://docs.cloud.google.com/blockchain-analytics/docs/known-issues)

**AWS Public Blockchain Data**
- `s3://aws-public-blockchain/v1.0/eth/` holds compressed Parquet partitioned by date: blocks and transactions, from 2015. No AWS account is needed (`--no-sign-request`). It can be queried with Athena or Redshift — [Registry of Open Data](https://registry.opendata.aws/aws-public-blockchain/)
- The bucket has grown to include Base, Arbitrum, BNB, TON and XRPL. Some chains are maintained by third parties such as **SonarX**. Community reports say updates have sometimes lagged — [AWS re:Post / registry](https://repost.aws/articles/AR3ABC81yvTPW2ktfHiHPWIA/new-dataset-added-to-the-aws-public-blockchain-data-ton-the-open-network)

**Paradigm cryo** (open-source extractor)
- Datasets include `traces`/`call_traces`, `state_diffs` (balance, code, nonce and storage diffs), and `vm_traces`/opcode traces. It reads from a node over JSON-RPC: `trace_block` for traces and `trace_replayBlockTransactions` for state diffs and VM traces. So cryo is only as good as the RPC behind it. Last push recorded by one index: January 2025 — [cryo README](https://raw.githubusercontent.com/paradigmxyz/cryo/main/README.md); [ecosyste.ms](https://awesome.ecosyste.ms/projects/github.com%2Fparadigmxyz%2Fcryo)

**Alchemy**
- In a 2025-era price cut, Alchemy cut compute-unit (CU) costs for four `debug_trace*` methods (BlockByHash, BlockByNumber, Transaction, Call), citing "up to 3x" efficiency gains. I found no current per-method CU figures for `trace_*` — [Alchemy blog](https://www.alchemy.com/blog/debug-trace-now-3x-cheaper)

**QuickNode Streams**
- Streams is a push pipeline of blocks, receipts and traces with JavaScript filters. Billing moved from GB-delivered (gzip) to **API credits per block processed**, with network and dataset multipliers. Accounts that existed before 2026-02-01 stay on GB billing — [QuickNode Streams billing](https://www.quicknode.com/docs/streams/billing); [cost estimation](https://www.quicknode.com/docs/streams/cost-estimation)

**The Graph**
- Token API beta launched March 2025 after SimpleHash shut down. It covers balances, transfers and prices on Ethereum, Arbitrum, BSC, Polygon, Optimism and Base — [The Graph blog](https://thegraph.com/blog/token-api-the-graph/)
- Substreams and Firehose are sold through "The Graph Market", with a free plan. Billing was revamped in July 2025 — [StreamingFast July 2025 update](https://forum.thegraph.com/t/streamingfast-july-2025-update/6687); [The Graph Market docs](https://thegraph.com/docs/en/substreams/providers/the-graph-market/)

**Goldsky**
- Sells subgraphs plus "Turbo pipelines" (the Mirror successor, which streams chain data into your own DB) on "150+ chains". Named chains include Base, Ethereum, Solana, HyperEVM, Robinhood, Arc and Tempo — [Goldsky pricing](https://goldsky.com/pricing)

**Dune Datashare**
- Dune Datashare offers 1.5M+ tables across 100+ chains in Snowflake (Marketplace, 30-day trial), BigQuery and Databricks Delta Sharing. Standard freshness is **24 hours for most tables**; enterprise gets hourly. A named customer is RWA.xyz — [Dune Datashare docs](https://docs.dune.com/datashare/datashare); [FAQ](https://docs.dune.com/datashare/datashare-faqs); [Databricks blog](https://dune.com/blog/expanding-dune-datashare-with-databricks)

**Allium**
- Allium's `decoded.contracts` table holds ABI and metadata, including proxy implementation addresses. Decoded events and traces rely on **publicly available ABIs**, and Allium says coverage "will not be 100%". Users can submit ABIs, which are decoded within 24 hours — [Allium docs: decoded contracts](https://docs.allium.so/historical-data/supported-blockchains/evm/core-schemas/decoded/contracts)

**Moralis**
- Moralis decodes only verified ABIs. For unverified contracts, `decoded_call` and `decoded_event` are null — [Moralis docs](https://docs.moralis.io/web3-data-api/transaction-labelling)

**SQD (Subsquid)**
- SQD's network claims 2,500+ nodes, 2.1 PB of indexed data and about 5M queries a day (company figures) — [SQD blog](https://sqd.dev/blog/rezolve-ai-acquires-subsquid-sqd/)

**Bitquery**
- Bitquery sells real-time WebSocket/GraphQL streams (~1 s) and Kafka topics (Protobuf/JSON, guaranteed delivery, offset replay; enterprise only) across 40+ chains — [Bitquery Kafka](https://bitquery.io/products/kafka-streams); [Bitquery streaming](https://bitquery.io/products/streaming)

### Inferences
- **State diffs and historical storage at block N** (e.g. `eth_getStorageAt` at an old block, or `trace_replayBlockTransactions` stateDiff) appear only through archive-capable RPC (Alchemy, QuickNode, Chainstack, Infura) or your own archive node. In this search, no bulk dataset (BigQuery, AWS, HyperSync, Dune) advertised state diffs as a first-class table. I did not verify this exhaustively, so treat it as likely rather than proven.
- **Contract code history** (code at deployment, proxy implementation over time) is not a headline product anywhere I found. Allium exposes proxy implementation addresses in `decoded.contracts`. Everyone else leaves it to the user.
- **Cross-chain normalized schemas** are the core pitch of Allium (130+ chains), Dune (100+), Goldsky (150+), SonarX (130+) and Token Terminal (100+). Breadth across chains is where incumbents compete. ParaLens covers two chains.
- For ParaLens's stack, BigQuery and AWS give free or cheap Ethereum history. HyperSync gives fast logs and transactions, with traces as a paid add-on on Ethereum and Base. Historical state is the one thing that needs archive RPC or Reth.

### Gaps
- Infura, Chainstack Streams, Blockdaemon and Nodies trace coverage was not checked in detail.
- I could not confirm whether BigQuery Blockchain Analytics covers Base.
- No source gave per-provider trace completeness or latency (e.g. HyperSync tip latency, Dune Datashare's exact lag beyond 24h / hourly).
- I did not find whether Allium or Dune ship state-diff tables.

## 2. Published pricing and who pays (developers vs institutions); revenue, funding, ARR

### Takeaway
Developer-facing pricing has collapsed to cents per thousand requests: $0.11–0.16 per 10K HyperSync requests, $0.15 per 10K Token API calls, about $0.5 per million Alchemy CUs. Money concentrates in **institutional data feeds** (Allium: 150+ enterprise customers including Visa and Stripe, 10x revenue growth claimed; Coin Metrics: Goldman, Fidelity, BNY, BlackRock) and in warehouse delivery (Snowflake, Databricks).

### Cited Findings
**Envio HyperSync**
- Free tier: 14-day tokens, five per organisation lifetime. **Starter $70/mo** (100 rpm, burst to 250 at **$0.16 per 10K** extra requests). **Pro $480/mo** (1,000 rpm, burst to 2,500 at **$0.11 per 10K**). Enterprise is custom.
- Starter plus overage covers about 11M requests a month for at most about $175. Every plan covers every chain with no volume cap.
- Logos shown: Binance, Curve, Sky, Gnosis, Aerodrome, Velodrome, Sablier, Gauntlet and others — [Envio HyperSync pricing](https://envio.dev/pricing/hypersync)

**Alchemy**
- Pay-as-you-go is **$0.52 per 1M CUs** (pricing page, and a third-party capture dated 2026-11-02). An FAQ variant shows $0.45 falling to $0.40 after 300M CUs, so sources conflict.
- About 25 CUs per average request; `eth_call` costs about 26 CUs.
- Funding: last priced round was a Feb 2022 Series C-1 of $200M at a $10.2B valuation; total raised about $545.5M. No public revenue — [Alchemy PAYG FAQ](https://www.alchemy.com/docs/reference/pay-as-you-go-pricing-faq); [TechCrunch 2022](https://techcrunch.com/2022/02/08/alchemy-which-aims-to-be-the-de-facto-platform-for-developers-to-build-on-web3-raises-another-200m-and-is-now-valued-at-10-2b); [Sacra](https://sacra.com/c/alchemy)

**QuickNode**
- Top tiers list $0.50 per 1M extra API credits. Streams consume the same credits.
- Last priced round: Jan 2023 Series B, $60M at an $800M valuation. QuickNode claimed revenue grew 300%+ year on year at the time — [QuickNode pricing.md](https://www.quicknode.com/pricing.md); [TechCrunch](https://techcrunch.com/2023/01/24/quicknode-raises-60m-at-800m-valuation-to-become-the-aws-or-azure-of-blockchain)

**Chainstack**
- Dedicated Ethereum archive node (Reth) **$2,774/mo**; dedicated full node $1,643/mo. Both need the Pro plan at $199/mo. List prices as of 2026-11-30 — [Chainstack hardware and cost](https://chainstack.com/ethereum-node-hardware-requirements-and-cost/)

**The Graph Token API**
- **$0.15 per 10K requests** for token endpoints; $0.50 per 10K for DEX endpoints. Tiers: Free, Scale, Pro, Enterprise — [Token API endpoint pricing](https://thegraph.com/docs/en/token-api/endpoint-pricing/)

**Goldsky**
- Subgraph worker $0.065/hr (about $47/mo per always-on subgraph). Turbo pipeline worker $0.115/hr (about $84/mo).
- Entities: 100K free, then $5.03 per 100K a month. Events written: 1M free, then $1.20 per 100K ($0.12 per 100K above 100M). $100 one-time credit.
- Funding: last public round was a $20M seed in Sep 2022 (Felicis, Dragonfly); no later round found — [Goldsky pricing](https://goldsky.com/pricing); [The Block](https://www.theblock.co/post/169190/crypto-data-infrastructure-platform-goldsky-raises-20-million-seed-round)

**Dune**
- Plans: Free, Analyst, Plus, Enterprise. Credits pay for queries, exports, API calls and AI actions. The pricing page fetch showed no dollar amounts.
- Datashare production access goes through enterprise sales.
- In May 2026 Dune **cut 25% of staff** to go "all-in on AI and institutions coming onchain" (Dune MCP). The CEO says it is "well capitalized" — [Dune pricing](https://dune.com/pricing); [Decrypt, 2026-05-15](https://decrypt.co/367949?amp=1)

**Bitquery**
- Self-serve from **$49/mo**, Pro $99, Scale $299 (Bitquery's own pages; third-party pages show older tiers). Kafka is enterprise-only at a fixed committed price — [Bitquery pricing](https://www.bitquery.io/pricing); [Bitquery vs Allium](https://bitquery.io/alternatives/bitquery-vs-allium)

**Allium**
- **$40M Series B, June 2026** (Amplify; Kleiner Perkins and Theory participating). Total raised about $60–61.5M (sources differ).
- Company claims: **150+ enterprise customers** across financial institutions, fintechs and government agencies, and **revenue up more than 10x**. Named customers: Visa, Stripe, Uniswap Foundation, Phantom; BCG uses it for research. Its data was cited in Citi's 2025 stablecoin report and by the Federal Reserve — [Allium blog](https://allium.so/blog/allium-raises-40m-series-b-led-by-amplify-partners-with-participation-from-kleiner-perkins-and-theory-ventures/); [The Block](https://www.theblock.co/news/deals/2026-06-23-blockchain-data-startup-allium-raises-40m-series-b-as-institutional-interest-in-onchain-analytics-grows-fortune-405776)

**Coin Metrics, Kaiko, Token Terminal, Artemis**
- Coin Metrics lists Goldman Sachs, Fidelity, BNY and BlackRock as clients. One aggregator says **Talos acquired Coin Metrics in July 2025 at about a $100M valuation** (single source, unverified).
- Kaiko bought **Amberdata** in June 2026, its fifth acquisition.
- Token Terminal serves banks, asset managers and hedge funds across 100+ chains — [Cointelegraph](https://cointelegraph.com/news/token-terminal-acquire-artemis-crypto-data-business); [Yahoo/BeInCrypto](https://finance.yahoo.com/markets/crypto/articles/beincrypto-institutional-research-15-market-212440982.html)

**Google BigQuery**
- Blockchain Analytics charges no storage fee; you pay only query cost — [Google Cloud](https://docs.cloud.google.com/blockchain-analytics/docs/overview?authuser=2)

### Inferences
- Two markets exist.
  - **Developer infra** (RPC, indexers, streams) prices per request or CU and is crowded with near-identical offerings. Prices are low and falling: Alchemy's own trace price cut, The Graph entering token APIs, free BigQuery storage.
  - **Institutional data** (Allium, Coin Metrics, Kaiko, Token Terminal, SonarX) sells normalized cross-chain tables, labels and metrics on enterprise contracts, and is where recent funding (Allium) and M&A (Kaiko, Talos, SonarX) concentrate.
- For ParaLens's input costs: one Ethereum day (1.57M transactions) plus Base pulled through HyperSync fits comfortably in the $70–480/mo band, plus a trace add-on at unknown price. Building on rented raw data costs less than one engineer-week a month. The data itself is not where ParaLens's money goes.

### Gaps
- Infura, Chainstack non-dedicated tiers, Blockdaemon and Nodies pricing were not fetched.
- I found no ARR for Alchemy, QuickNode, Dune, Goldsky, Envio, Bitquery or Allium (only the 10x growth claim).
- Dune's per-credit prices and Datashare prices are not public on the page fetched.
- Envio's trace add-on price is "on request".
- Kaiko on-chain pricing is not public.

## 3. Self-hosting costs: Ethereum and Base archive nodes, and trace storage per chain-year

### Takeaway
A Reth or Erigon Ethereum archive is now about 2.3–2.8 TB. Base archive on Reth is 4.1 TB+ and needs 128 GB RAM. Hardware is cheap (Hetzner AX102 about €259/mo), managed is not (Chainstack archive about $2,774/mo), and AWS sits in between at $440–600/mo plus egress. Disk is the binding constraint. Base grows much faster than Ethereum in traces per unit time.

### Cited Findings
**Reth requirements**
- **Ethereum**, measured 2025-06-23 at block 22.7M: archive 2.8 TB+ TLC NVMe, 16 GB+ RAM; full node 1.2 TB+; 24 Mbps+.
- **Base**, measured 2025-06-23 at block 31.9M: **archive 4.1 TB+, RAM 128 GB+, 6+ cores** (5+ needed for parallel state root, or blocks exceed 2 s and the node falls behind); full node 2 TB+.
- Hosted suggestions: Latitude.sh f4.metal.small or c3.large.x86, OVH Advance-1 — [reth.rs system requirements](https://reth.rs/run/system-requirements)

**Other client sizes**
- Reth storage V2: **2.31 TB** at block 24,396,823 (V1: 2.99 TB) — cited via [Chainstack](https://chainstack.com/ethereum-node-hardware-requirements-and-cost/) and search snippets of ethereum.org.
- Erigon: 2.25 TB measured 2026-09-17, plus about 441 GB receipts cache, so **about 2.7 TB**. Recommended 8–16 cores and 32–64 GB RAM.
- Geth path-based archive: about 2 TB+, but keeping trie history adds about 6.5 TB. Hash-based archive can exceed 20 TB.
- Nethermind: 14 TB+. Besu: 12 TB+.
- All from [Chainstack, list prices 2026-11-30](https://chainstack.com/ethereum-node-hardware-requirements-and-cost/)
- Erigon 3 README: 1.6 TB archive / 1.1 TB full (May 2025). Erigon 3 defaults to a full node; archive must be set explicitly. Source is a cached README; the March 2024 gitbook still says 3–3.5 TB — [Erigon README (jsdelivr)](https://cdn.jsdelivr.net/gh/erigontech/erigon@main/README.md)
- Base sizing formula: 2 × chain size + snapshot + 20%. Base **stopped publishing reth V1 snapshots on 2026-10-05**; only V2 remains — [Base docs: snapshots](https://docs.base.org/base-chain/node-operators/snapshots.md)

**Monthly cost** (Chainstack, list prices 2026-11-30, excluding tax)

| Option | Config | Monthly |
|---|---|---|
| Hetzner AX102 | 7950X3D, 128 GB, 3.84 TB NVMe | **€259** (+€129 setup) |
| Hetzner EX63 | 2 TB | €149 (too small) |
| AWS m6i.2xlarge + 2 TB gp3 | | $440 ($540 with 16K IOPS) |
| AWS m6i.2xlarge + 4 TB gp3 | | $600 |
| Azure D8s_v5 + 2 TiB | | $539 |
| AWS egress | | adds about $125–270 (2024-based estimate) |

— [Chainstack](https://chainstack.com/ethereum-node-hardware-requirements-and-cost/)
- Latitude.sh m4.metal.large (2 × 3.8 TB NVMe) from about $1,482/mo; pages of uncertain date conflict — [Latitude pricing](https://latitude.sh/pricing). OVH 2 × 3.84 TB NVMe add-on €145.60/mo — [OVH Baremetal Pod PDF](https://www.ovhcloud.com/sites/default/files/external_files/baremetal_pod.en_.pdf)

**Trace storage per chain-year [ESTIMATE]**
- Volumes from ParaLens's own runs: Ethereum 14.4M traces/day ≈ **5.3B traces/year**. Base 7.4M traces/hour ≈ 178M/day ≈ **65B traces/year** (about 12x Ethereum). Base transactions: 395K/hour ≈ 9.5M/day ≈ 3.5B/year.
- At an assumed 50–150 bytes per trace row compressed in Parquet (no source; ParaLens should measure its own files), Ethereum traces come to about 0.27–0.8 TB per chain-year and Base about 3.2–9.7 TB per chain-year.
- Base, not Ethereum, dominates storage, and it would push a laptop or single-box setup to multi-TB within months if full call traces are kept.

### Inferences
- **[ESTIMATE]** Self-hosting Ethereum archive plus Base archive on two Hetzner-class boxes would cost about €520/mo in hardware: Base needs 128 GB RAM, which the AX102 has, and more than 4 TB of disk, which the AX102 at 3.84 TB raw does not. A second disk or a larger SKU is needed.
- The real cost is ops time: resyncs, client upgrades, Base's V1 to V2 snapshot migration. The roughly 10x markup of Chainstack's managed archive ($2,774) over raw Hetzner (€259) is the market price of that ops burden.
- ADR 0004 ("no hardware before Gate 1") is consistent with this. Rented history (BigQuery, AWS, HyperSync) covers blocks, transactions, logs and traces cheaply. Only historical-state reads need archive RPC, and at ParaLens's volume Alchemy or QuickNode pay-as-you-go is cheaper than a box.

### Gaps
- No primary 2026 Base archive size (reth.rs figure is from June 2025, and chain.base.org/snapshots was not fetched).
- No Hetzner page was fetched directly; figures come via Chainstack.
- No published bytes-per-trace for Parquet. Dune, Allium and Google don't disclose storage per chain-year.

## 4. Consolidation, shutdowns and pivots (2023–2026), and why

### Takeaway
2025–2026 saw a wave of exits from crypto analytics and data. The repeated stated reason is not "data is hard" but "data alone doesn't make money". Survivors moved toward institutions (Allium, SonarX, Token Terminal, Kaiko) or AI (Dune MCP, GoldRush MCP, Flipside's edisyl).

### Cited Findings
**Flipside**
- Closed its Studio and dashboard builder on 2025-07-01. On 2026-05-19 it **sold its blockchain data business to SonarX**: customer contracts and renewal rights transferred, no IP, terms undisclosed.
- The business covered 40+ chains, about 700M resolved wallet identities and 7T curated rows.
- CEO Dave Balter: "the hard problem was never the data. It was meaning." Flipside went all-in on its enterprise AI product edisyl.
- SonarX (130+ chains, serves financial institutions) says the deal roughly doubled its customer base — [GlobalFintechSeries](https://globalfintechseries.com/blockchain/flipside-sells-blockchain-data-business-to-sonarx-commits-fully-to-edisyl-enterprise-ai-platform/); [Dune blog on Flipside dashboards](https://dune.com/blog/dune-a-new-home-for-your-dashboards)
- A Boston Globe item dated 2026-11-12 reports **edisyl was sold to Deloitte** (single source) — [Boston Globe](https://www.bostonglobe.com/2026/11/12/business/flipside-edisyl-crypto-ai-sold-deloitte/)

**Dune**
- Cut 25% of staff in May 2026 and refocused on AI and institutions — [Decrypt](https://decrypt.co/367949?amp=1)

**Subsquid (SQD)**
- **Acquired by Rezolve Ai** (NASDAQ: RZLV) on 2025-10-09 to feed its "Brain Suite" commerce AI. The token is to be rebranded; the team stays — [Rezolve PR](https://rezolve.com/press-releases/rezolve-ai-acquires-subsquid-building-the-data-and-payments-backbone-for-the-ai-economy/); [SQD blog](https://sqd.dev/blog/rezolve-ai-acquires-subsquid-sqd/)

**Covalent / GoldRush**
- Covalent rebranded its APIs as **GoldRush** in June 2024 alongside a $5M raise. Through 2025 it pushed AI: Google Cloud Marketplace listing, AI Agent SDK, and an MCP server it calls the "first" for blockchain data — [GoldRush blog](https://goldrush.dev/blog/embracing-a-new-era-introducing-goldrush-from-covalent/); [Covalent Q2 2025](https://www.covalenthq.com/blog/covalent-q2-2025-built-for-speed-structured-to-scale)

**Transpose**
- Acquired by **Chainalysis** in May 2023 (real-time data and indexing folded into compliance) — [The Block](https://www.theblock.co/post/232535/chainalysis-acquires-real-time-crypto-data-company-transpose)

**Blocknative**
- Wound down its API and Gas Network (service through June 19, 2026). **Deloitte absorbed the team** — [The Block](https://www.theblock.co/news/deals/2026-05-19-deloitte-absorbs-blocknative-team-as-crypto-infra-firm-winds-down-apis-and-gas-network-401912)

**Token Terminal / Artemis**
- Token Terminal is acquiring Artemis's crypto data business (around 2026-12-04). Artemis stays independent and uses Token Terminal as its onchain data provider — [Cointelegraph](https://cointelegraph.com/news/token-terminal-acquire-artemis-crypto-data-business)

**Kaiko and Coin Metrics**
- Kaiko acquired Amberdata (June 2026, its fifth acquisition). Talos reportedly acquired Coin Metrics (July 2025; single aggregator source) — [Yahoo/BeInCrypto](https://finance.yahoo.com/markets/crypto/articles/beincrypto-institutional-research-15-market-212440982.html)

**Parsec and DappRadar**
- Both shut down. Parsec, an onchain analytics tool, closed in early 2026 after 5 years. DappRadar cited "financial unsustainability" — [Crowdfund Insider](https://www.crowdfundinsider.com/2026/02/262986-on-chain-analytics-platform-parsec-shuts-down-after-5-years-of-operations/); [Cointelegraph](https://cointelegraph.com/news/dappradar-shut-down-financial-unsustainability)

**SimpleHash**
- Its shutdown prompted The Graph's Token API — [The Graph blog](https://thegraph.com/blog/token-api-the-graph/)

### Inferences
- The pattern:
  - Generic analytics and "own the pipeline" businesses get sold for their **customer contracts**, not their IP (Flipside to SonarX was explicitly without IP), or closed outright (Parsec, DappRadar, Blocknative).
  - Buyers are institutional-data consolidators (SonarX, Token Terminal, Kaiko, Talos, Chainalysis) or AI and consulting firms (Rezolve, Deloitte).
  - This suggests the pipeline itself had little standalone value.
- The Flipside CEO's "meaning, not data" line is directly relevant evidence for ParaLens's thesis. It is a seller's rationalization, but it agrees with where the money went.

### Gaps
- **Footprint Analytics:** no shutdown or acquisition found (CB Insights lists it as alive as of Dec 2025).
- **Chainbase:** no results found; status unknown.
- I found no revenue figures behind any of these exits.

## 5. Does anyone already sell "explained/classified contracts" or decoded unknown contracts?

### Takeaway
Partially. Decompilation of unverified bytecode exists (Dedaub, with AI-reconstructed Solidity). LLM explanation of *verified* source exists (Etherscan Code Reader). Entity and address labels are a mature product (Allium 750M+ addresses, Flipside's 700M identities, Moralis). I found **no vendor selling evidence-backed, per-contract behavioural classification of unverified contracts as a data product or API**. Decoding pipelines everywhere stop at "no ABI means null".

### Cited Findings
- **Etherscan Code Reader** (June 2023) uses OpenAI on **verified source code only**, needs the user's own OpenAI key, and is "informational purposes only" — [CoinDesk](https://www.coindesk.com/tech/2023/06/19/ethereum-scanner-etherscan-adds-openai-based-tool-to-analyze-smart-contract-source-code); [Etherscan Code Reader](https://info.etherscan.com/code-reader)
- **Dedaub decompiler** turns onchain bytecode into Solidity-like code with an "AI-Reconstructed" view, "used daily by thousands of engineers and researchers to inspect unverified contracts". It is a tool for humans, not a classified dataset — [Dedaub](https://dedaub.com/product/decompiler/)
- **Academic work:** a 2025 arXiv paper on LLM decompilation reports 0.82 mean semantic similarity to the original source, and notes a "widespread lack of broad source code verification" on explorers — [arXiv 2506.19624](https://arxiv.org/html/2506.19624v1)
- **Allium**
  - Decoded tables rely on public or submitted ABIs; coverage "will not be 100%".
  - Premium labels cover **750M+ addresses**, aggregated from explorers and public sources. Heuristically inferred labels carry lower confidence, and regulated users are told to filter to high confidence.
  - [Allium decoded contracts](https://docs.allium.so/historical-data/supported-blockchains/evm/core-schemas/decoded/contracts); [Allium labels](https://webflow.allium.so/data-verticals/labels); [Allium identity](https://docs.allium.so/historical-data/identity)
- **Moralis:** unverified contracts get null decoded calls and events — [Moralis docs](https://docs.moralis.io/web3-data-api/transaction-labelling)
- **Flipside's data business** included about 700M resolved wallet identities and a patent on crypto asset scoring, now owned by SonarX — [GlobalFintechSeries](https://globalfintechseries.com/blockchain/flipside-sells-blockchain-data-business-to-sonarx-commits-fully-to-edisyl-enterprise-ai-platform/)

### Inferences
- The incumbents' blind spot is structural. Their decoding is ABI-driven, so unverified, proxy-heavy and freshly deployed code (exactly what ParaLens's first live run found: "mostly proxies") is the undecoded long tail.
- Labels in the market are mostly *address or entity* labels ("who"). ParaLens's ADR 0002 forbids naming people and focuses on *what the code is and does*, which is a different axis from Allium's or Chainalysis's main products.
- Competition risk: Allium (with $40M fresh and a decoded-contracts table), Dedaub (with the decompiler), or Etherscan could add bytecode-level classification. Blockaid, Blowfish, Forta and Hypernative-style security vendors were **not researched here** and likely do bytecode or behaviour risk scoring for wallets. They are the closest functional competitors and should be checked by another workstream.

### Gaps
- Security and risk API vendors (Blockaid, Blowfish, Hypernative, Forta, Webacy, GoPlus, De.Fi scanner) were not covered.
- Dune's labels and "spellbook" contract-classification coverage was not fetched.
- I did not check whether Bitquery offers any unverified-contract classification.

## 6. Conclusion material: is raw data a commodity, and what would make a data layer defensible?

### Takeaway
Raw EVM data (blocks, transactions, logs, and increasingly traces) is a commodity in late 2026. It is free or nearly free from Google and AWS, costs $70–480/mo from HyperSync, and sells for cents per 10K requests from several vendors. Owning a full data layer is **duplication**, not a moat, for a two-chain startup. Defensibility, if any, comes from the derived layer:
- a labelled evaluation set
- evidence-bearing classifications of the unverified, proxy-heavy long tail that ABI decoders skip
- reproducibility and provenance (sealed, replayable outputs)
- distribution to buyers who pay: institutions, compliance and security, and AI agents via MCP and x402

### Cited Findings
- **Price signals:**
  - Envio $0.11–0.16 per 10K requests on any chain — [Envio](https://envio.dev/pricing/hypersync)
  - The Graph $0.15 per 10K token calls — [The Graph](https://thegraph.com/docs/en/token-api/endpoint-pricing/)
  - BigQuery Blockchain Analytics: no storage charge — [Google](https://docs.cloud.google.com/blockchain-analytics/docs/overview?authuser=2)
  - AWS public Parquet, no account needed — [AWS](https://registry.opendata.aws/aws-public-blockchain/)
  - Alchemy cut trace pricing about 3x — [Alchemy](https://www.alchemy.com/blog/debug-trace-now-3x-cheaper)
- **"The hard problem was never the data. It was meaning."** — Flipside CEO on exiting blockchain data — [GlobalFintechSeries](https://globalfintechseries.com/blockchain/flipside-sells-blockchain-data-business-to-sonarx-commits-fully-to-edisyl-enterprise-ai-platform/)
- A Messari / Blockworks Research report on the "onchain AI data stack" argues value concentrates where there is verified supply, quality enforcement and provenance, while raw bandwidth and scraping are thin-margin, race-to-the-bottom inputs. Note: **funded by Data Foundation**, so it is an interested party — [Messari](https://messari.io/report/the-onchain-ai-data-stack); [Blockworks Research](https://app.blockworksresearch.com/research/the-onchain-ai-data-stack)
- Where money flowed in 2026: Allium's institutional, normalized, labelled data ($40M Series B; claimed 150+ enterprise customers and 10x revenue). Consolidators buying customer books (SonarX, Token Terminal, Kaiko) — [The Block](https://www.theblock.co/news/deals/2026-06-23-blockchain-data-startup-allium-raises-40m-series-b-as-institutional-interest-in-onchain-analytics-grows-fortune-405776); [Cointelegraph](https://cointelegraph.com/news/token-terminal-acquire-artemis-crypto-data-business)
- Even large incumbents are restructuring toward AI and institutions: Dune's 25% cut, GoldRush MCP, SQD sold to an AI company — [Decrypt](https://decrypt.co/367949?amp=1); [Covalent](https://www.covalenthq.com/blog/covalent-q2-2025-built-for-speed-structured-to-scale); [Rezolve](https://rezolve.com/press-releases/rezolve-ai-acquires-subsquid-building-the-data-and-payments-backbone-for-the-ai-economy/)

### Inferences
- **Moat or duplication:** for ParaLens, a self-built extraction layer (HyperSync, RPC and BigQuery into Parquet and ClickHouse) is justified **only as a thin, reproducible cache** that supports evidence and replay. It does not differentiate as a product.
  - It would compete with Allium (130+ chains, $60M+ raised), Dune (100+ chains), Goldsky (150+), SonarX (130+) and free Google and AWS datasets.
  - Building toward archive-node ownership before Gate 1 (ADR 0004) would add ops cost (Hetzner about €259/mo per box, or managed about $2,774/mo) without unique data. At ParaLens's volumes, archive RPC on demand is cheaper.
- **What could be defensible (ranked by how hard it is to copy):**
  1. **A human-labelled evaluation corpus of contract behaviour**, with notes on how each label is known. Nobody publishes one; it compounds; it underpins accuracy claims.
  2. **Bytecode-level classification of the unverified and proxy long tail.** Incumbents' ABI-driven decoders return null here: Allium says coverage "will not be 100%", Moralis returns null.
  3. **Evidence and provenance.** Every claim tied to bytecode offsets and transaction hashes, with content-addressed, replayable outputs. This matches the Messari "provenance" thesis and institutional and compliance needs.
  4. **Distribution into agent workflows** (MCP and x402), where Dune and GoldRush are also heading. This is a crowded race, so the advantage only holds if 1–3 are true.
- **Where a data layer would become an advantage:** only if ParaLens needs data that vendors don't sell in bulk. Candidates are:
  - per-transaction state diffs
  - code at block N and proxy implementation history
  - opcode-level traces for behavioural evidence

  Those come from `trace_replayBlockTransactions` or `debug_trace*` and an archive node. Even then, a single Reth node (about 2.3–2.8 TB for Ethereum, 4.1 TB+ for Base) is commodity hardware; the derived index is the asset, not the node.
- **Risk:** Allium already has `decoded.contracts` with proxy implementations, 750M labels and fresh capital. If it adds bytecode classification, ParaLens's edge shrinks to evaluation quality and evidence format.

### Gaps
- No hard margin data for any indexing provider. The "commodity" claim rests on price signals and exits, not reported gross margins.
- I found no survey of what institutions pay for contract-level (versus address-level) intelligence.
- Security and risk vendors (Blockaid, Hypernative, etc.) need separate research to judge whether "explained contracts" is already sold inside wallet-security APIs.
