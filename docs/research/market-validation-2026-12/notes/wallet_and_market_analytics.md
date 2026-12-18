# Wallet/entity intelligence and market/trading analytics: competitor landscape (as of 2026-12-14)

Method note: research done 2026-12-14 with web search and fetches of official pricing/docs pages where reachable. The session's shared web-search budget ran out part way through, so several platforms (TradingView, Coinalyze, DeBank detail, Breadcrumbs, Glassnode/CryptoQuant funding, Messari pricing) have thin or no primary-source coverage; these are listed under Gaps rather than filled from memory. "Documented" = stated in the vendor's own docs/pricing page; "reported" = trade press; "aggregator" = third-party price trackers (CostBench, ComparEdge, etc.), which often conflict.

## 1. What each platform does: capabilities, data depth, API and pricing, customers, funding

### Takeaway
The wallet/entity layer (Nansen, Arkham, Bubblemaps, Zerion, DeBank) is built on **address labels + decoded transfers/swaps + PnL**, sold cheaply to retail ($49–69/mo) and metered by credits for API use, and all of them are now moving toward **AI agents, execution (trading) and x402 pay-per-call**. The market/metrics layer (Glassnode, CryptoQuant, Santiment, CoinGlass, Token Terminal, Artemis, Kaiko/Amberdata, Messari) sells **time-series metrics** (exchange flows, holder cohorts, derivatives OI/funding/liquidations, protocol revenue) and is **consolidating** in 2026 (Kaiko bought Amberdata; Token Terminal bought Artemis's crypto data business; Messari cut staff and pivoted to AI). None of the sources found documents trace-level / internal-call reconstruction or bytecode-level explanation of contracts as a product feature.

### Cited Findings

**Nansen (wallet labels, smart money, PnL, now AI trading)**
- Documented API endpoint families: Smart Money (netflow, holdings, DEX trades, PnL leaderboard, perp trades), PnL (address PnL, token/perp PnL leaderboards), Profiler (balances, transactions, related wallets, **first funder**, counterparties, historical balances), Perps (positions, trades, perp screener, Smart Money perp trades), Labels (common 10 credits, premium 50 credits), Agent (fast 100 / expert 400 credits) — [Nansen Credits & Pricing Guide](https://docs.nansen.ai/about/credits-and-pricing-guide)
- Documented pricing: Pro $49/mo annual or $69/mo monthly, includes 2,000 credits topped up monthly; Free = 100 one-time credits then daily top-up to 10; credits $0.001 each ($10 minimum), volume bonus up to 50% at $10k; **x402 pay-per-call in USDC on Base, Solana or Monad at credit cost x $0.01** (labels, DeFi holdings, Smart Alerts require an API key, not x402) — [Nansen Credits & Pricing Guide](https://docs.nansen.ai/about/credits-and-pricing-guide). Note: other pages/aggregators cite 1,000 starter credits; the docs page fetched says 2,000 — [Nansen Academy Plans & Pricing](https://academy.nansen.ai/en/articles/1287744-plans-and-pricing)
- Historic pricing was much higher: Standard $149/mo and VIP $1,490/mo (VIP included CSV downloads) per older reviews — [nftsfornormies substack](https://nftsfornormies.substack.com/p/reviewing-nft-tools-my-review-of); [G2 Nansen pricing](https://g2.com/products/nansen/pricing). Aggregator says changes reflect plan renames/restructures, not a clear increase — [CostBench Nansen price history](https://costbench.com/software/onchain-analytics/nansen/price-history/)
- Pay-per-use API model announced April 21, 2026 (reported) — [KuCoin news flash](https://www.kucoin.com/news/flash/nansen-launches-pay-per-use-model-with-base-or-solana-usdc-settlement); API backtesting data and faster credit top-ups added (reported) — [KuCoin news flash](https://www.kucoin.com/news/flash/nansen-api-adds-backtesting-data-and-faster-credit-top-ups)
- **Pivot to execution:** Jan 21, 2026 Nansen launched AI trading in web/mobile apps on Solana and Base; conversational agent gives "data-backed suggestions" but needs explicit approval per trade; self-custodial Nansen Wallet on Privy; swaps via Jupiter (Solana), OKX DEX (Base), LI.FI (cross-chain). CEO Alex Svanevik called it "the most significant product launch in Nansen's history". Claims **500M+ labelled wallet addresses** — [The Block](https://www.theblock.co/post/386116/nansen-rolls-out-integrated-ai-trading-solana-base). Precursor "Nansen AI" chatbot reported Sept 25, 2025 — [Axios](https://www.axios.com/2025/09/25/nansen-ai-crypto-trading-chatbot)
- One source reports a 0.10% trading fee for Pro users (aggregator, unverified against Nansen) — [Nansen pricing search summary / gate.com review](https://www.gate.com/crypto-wiki/article/nansen-review)
- Layoffs: ~30% of staff cut May 30, 2023; CEO cited too-high cost base from bull-market hiring, narrowing to core products — [Decrypt](https://decrypt.co/142890/blockchain-analytics-firm-nansen-cuts-workforce-by-30); [CoinDesk](https://dev.coindesk.com/business/2023/05/30/nansen-slashes-30-of-headcount-in-bid-to-cut-costs)

**Arkham Intelligence (entity attribution + exchange)**
- Documented model: entities (real-world actors owning many addresses), labels, and tags (behaviour/type descriptors, e.g. "High Transacting"); **Verified labels (blue badge, ~98%+ confidence) vs Entity Predictions (pink badge, ~80%+), the latter to be treated as "probabilistic attribution"** — [Arkham llms-full.txt](https://arkm.com/llms-full.txt)
- Documented API scope: transfers, swaps, bridge tracking pairing source/destination legs, counterparties, flows, portfolio/historical balances, alerts, Polymarket PnL, **HyperCore perp positions/trades/markets (~13 endpoints)**, WebSocket transfer streams, MCP server, paid risk-score add-on (0–100 across sanctions/hacker/scam categories), and an endpoint `/intelligence/contract/{chain}/{address}` ("Get intelligence about a contract", 1 credit; response fields not described in the portion read) — [Arkham llms-full.txt](https://arkm.com/llms-full.txt)
- Documented claims: "20+ chains", "3B+ tags", "94% of on-chain volume attributed", "$1T+ in labeled asset flows tracked" (vendor claims, not independently verified) — [Arkham llms-full.txt](https://arkm.com/llms-full.txt)
- Documented pricing: custom usage-based subscriptions **starting at $100/mo**; trials 100k credits (individual) / 1M (org); overage at tier rate with no default ceiling; **x402 pay-per-request at $0.20 per credit**; label lookups 10k (trial), 1M (individual), 10M per seat (org); 100 req/s standard, 1 req/s heavy endpoints — [Arkham llms-full.txt](https://arkm.com/llms-full.txt). Institutions onboarding to Arkham Exchange qualify for API access (secondary) — [AWS Marketplace listing / search summary](https://aws.amazon.com/marketplace/pp/prodview-dwjpcmkqtnnty)
- No internal-transaction / trace endpoints visible in the docs read; closest are `/tx/{hash}` and `/transfers/tx/{hash}` — [Arkham llms-full.txt](https://arkm.com/llms-full.txt)
- Revenue: commentary (not audited) says cash flow comes from subscriptions and API sales to hedge funds, compliance teams and governments — [RootData](https://www.rootdata.com/projects/detail/arkham?k=NTQzNg%3D%3D)

**Bubblemaps (holder-cluster visualisation)**
- Documented: maps top 250 holders (top 1,000 for BMT holders); links = on-chain transfers between holders; "Magic Nodes" add non-holder intermediaries (shared funders/deposit addresses); "Time Nodes" split CEXs by time window; Time Travel rewinds distribution; **contracts and CEX/DEX addresses hidden by default** so the map shows "connections between genuine holders, not contracts"; nodes typed EOA/Contract/CEX/DEX; community labels reviewed before publish; chains: Solana, Arbitrum, Polygon, Base, Avalanche, Tron, Sonic, BNB, Ethereum — [Bubblemaps wiki](https://wiki.bubblemaps.io/llms-full.txt)
- Monetisation: V2 free; BMT token holders get PnL, cross-chain analytics, AI cluster models; Intel Desk = token-voted crowdsourced investigations; API via email, no public price — [Bubblemaps wiki](https://wiki.bubblemaps.io/llms-full.txt); [Binance Academy](https://www.binance.com/en/academy/articles/what-is-bubblemaps-bmt)
- Own caveats: score reflects only detected clusters ("Anything we don't detect won't affect the score"); maps refreshed within 6h; supernodes create noise — [Bubblemaps wiki](https://wiki.bubblemaps.io/llms-full.txt)

**Zerion / DeBank (portfolio + decoded history APIs)**
- Zerion API (documented): portfolios, DeFi positions (lending/staking/LP), NFTs, **transactions decoded into trades, transfers, approvals**, wallet- and token-level PnL, webhooks; EVM + Solana; **x402 / MPP pay-per-request without API key**; MCP server and CLI "skill" for Claude Code/Cursor/Codex. Prices not on the docs page — [Zerion developers pricing](https://developers.zerion.io/pricing.md). A fintech page lists a tier up to 1M requests/month at 25 RPS plus custom enterprise — [Zerion fintech](https://zerion.io/api/fintech)
- DeBank: Cloud API priced by compute units with bulk discounts; custom-priced Cloud API plan listed May 30, 2026; separate $15/mo consumer subscription (aggregator) — [ComparEdge DeBank](https://comparedge.com/tools/debank/pricing); [ComparEdge changelog](https://comparedge.com/tools/debank/changelog)
- Zerion's own (marketing) claim that DeBank unit costs are hard to predict — [Zerion blog](https://zerion.io/blog/debank-vs-zerion-a-comprehensive-comparison/)

**Dune (SQL warehouse over decoded chain data)**
- Documented: viewing dashboards free; running queries/API requires paid plan; credits reset monthly, no rollover, overage at plan rate; private queries on Plus/Enterprise; SOC 2 Type II; 7-day trial with Plus features and 2,500 credits; data export billed by MB — [Dune pricing](https://dune.com/pricing); [Dune pricing FAQ](https://docs.dune.com/learning/how-tos/pricing-faqs.md)
- Exact 2026 tier prices conflict across aggregators (Analyst $65–75; Plus $349→$399 in July 2026; Premium variously $849/$999/$1,990) — [CostBench price history](https://www.costbench.com/software/onchain-analytics/dune-analytics/price-history/); [ComparEdge](https://comparedge.com/tools/dune-analytics/pricing). Single unconfirmed report that Dune shut its Sim real-time API on Aug 1, 2026 — [startupik](https://startupik.com/defi-data-api-cost-startup/)
- Funding ~ $79.4M total, Series B ~$69.4M (2022 valuation) per secondary source; revenue not public — [StockAnalysis](https://stockanalysis.com/private/dune-analytics/)

**Glassnode (on-chain + market metrics)**
- Documented: Advanced $49/mo annual (300+ daily metrics, 4y history, "API Light" 14 days/50 calls/day, personal use); **Professional from $584/mo annual** (1,500+ metrics, up to 10-min resolution, 15y history, credit tiers 50 → unlimited, commercial licence, point-in-time immutable metrics); Glassnode Vector from $749/mo (with Swissblock); data shares via Snowflake/BigQuery/Parquet; "Expert Services" with forward-deployed engineers for quant/asset managers; MCP, CLI, Excel add-in — [Glassnode pricing](https://studio.glassnode.com/pricing)
- Sept 2026: options, CME OI/volume and OHLC moved from Advanced to Professional-only (aggregator) — [Spark comparison](https://www.spark.money/tools/crypto-api-pricing-comparison)

**CryptoQuant (exchange flows, on-chain + market)**
- Documented: Basic free (10k credits, market data API, daily, 3y); Advanced $29/mo annual ($39 monthly per FAQ); Professional $99/mo annual ($109 monthly) adds **on-chain API (daily)**; Premium $799/mo annual-only, unlimited credits, block-level; Enterprise custom; alerts 1/5/20/100 by tier; "Ask AI" quotas — [CryptoQuant pricing](https://cryptoquant.com/pricing)

**Santiment (on-chain + social/sentiment)**
- Documented: Sanbase Pro $49/mo, Max $249/mo; 20% discount for SAN holders; Max is minimum for real-time API "with no restrictions or time-lag"; business tier = demo only — [Santiment pricing](https://app.santiment.net/pricing). Differentiator is social/sentiment data (aggregator) — [Spark comparison](https://www.spark.money/tools/crypto-api-pricing-comparison)

**CoinGlass (derivatives: OI, funding, liquidations)**
- Documented API: Hobbyist $29/mo, Startup $79, Standard $299 (first commercial-use tier), Professional $699, Enterprise custom; 80+→160+ endpoints; 30→1,200 req/min; liquidation orders and funding, tick-level L2/L3 order book, futures/spot/options, Hyperliquid listed as an exchange; short intraday history on low tiers (e.g. 1-min data 6 days on Hobbyist) — [CoinGlass pricing](https://www.coinglass.com/pricing). Reviewer: anything commercial forces Standard $299; no free tier — [dev.to review](https://dev.to/great-time-flies/coinglass-api-review-2026-is-it-worth-it-for-crypto-quant-traders-2bcf)

**Token Terminal (+ Artemis crypto data, acquired Dec 2026)**
- Documented: Free; Pro $350/mo; API custom (250k req/day); **Datashare custom: raw blockchain data, BigQuery/Snowflake shares, SLA**. Named logos: Amundi, Grayscale, Bitwise, 21Shares, ARK Invest, BIS, Morgan Stanley, Standard Chartered, Jefferies, FalconX, Robinhood, Binance, Coinbase Ventures, Paradigm, Pantera, Dragonfly, FactSet, CF Benchmarks, Google, and Nansen — [Token Terminal pricing](https://tokenterminal.com/pricing)
- Dec 4, 2026: Token Terminal agreed to acquire Artemis's crypto data business (undisclosed); Artemis customers migrate; Artemis refocuses on AI research across equities/tokens/private markets after half its team left in August — [Cointelegraph](https://cointelegraph.com/news/token-terminal-acquire-artemis-crypto-data-business). Artemis previously listed Pro at $300/user/mo (search snippet of pricing page) — [Artemis pricing](https://www.artemisanalytics.com/pricing)

**Kaiko + Amberdata (institutional market data)**
- Kaiko acquired Amberdata (its fifth acquisition, mid-2026, undisclosed); combined 260+ institutional clients; 200+ exchanges, 20+ blockchains, 20k+ assets; CeFi and DeFi L1/L2 data incl. lending protocols; "Risk Indicators" with contract-level derivatives data (OI, funding, Greeks); Amberdata added on-chain data and derivatives analytics — [Kaiko press release](https://www.kaiko.com/news/kaiko-acquires-amberdata-in-landmark-digital-asset-data-consolidation); [Cointelegraph](https://cointelegraph.com/news/kaiko-acquires-amberdata-blockchain-data-consolidation)
- Funding: one report of $53M round led by S&P (Sept 2026); CB Insights lists ~$82.5M over four rounds — sources do not reconcile — [SiliconANGLE](https://siliconangle.com/?p=846796); [CB Insights](https://www.cbinsights.com/company/kaiko/financials)

**Sentora (formerly IntoTheBlock)**
- May 2025: IntoTheBlock merged with Trident Digital to form Sentora, an institutional DeFi platform (analytics + risk + curated protocol access); $25M Series A led by New Form Capital, with Ripple participating — [The Block](https://www.theblock.co/post/353220/intotheblock-trident-merger-institutional-defi-platform-sentora-25-million-usd-series-a); [Sentora](https://sentora.com/research/articles/announcing-sentora-a-new-institutional-defi-platform-born-from-the-merger-of-intotheblock-and-trident-digital)

**Messari**
- Jan 2025: ~15% layoffs — [The Block](https://www.theblock.co/news/business/2025-01-10-messari-lays-off-roughly-15-of-staff-amid-industry-wide-cuts-ceo-turner-confirms-334094). March 16, 2026: CEO Eric Turner stepped down, CTO Diran Li took over, further layoffs, "AI-first" pivot; Messari AI integrated with x402 payments (reported) — [The Block](https://www.theblock.co/news/business/2026-03-16-messari-ceo-steps-down-layoffs-393840); [Cointelegraph](https://cointelegraph.com/news/messari-ceo-eric-turner-steps-down-amid-pivot-ai-staff-cuts)
- Observation (2026-12-14): `messari.io/pricing` returns HTTP 301 to `app.blockworks.com/pricing` — [messari.io/pricing](https://messari.io/pricing). Implies some Messari–Blockworks combination; not confirmed by any article found.

### Inferences
- Retail price anchor for wallet intelligence has collapsed to ~$49–69/mo (Nansen, Glassnode Advanced, Santiment Pro); serious money is in commercial licences, data shares and enterprise ($584+/mo Glassnode Pro, $799 CryptoQuant Premium, custom Token Terminal Datashare, Kaiko institutional).
- x402 pay-per-call (Nansen, Arkham, Zerion, Messari) is now table stakes for agent-facing data; it is not a differentiator for ParaLens's existing x402 plan.
- The industry trend is consolidation and AI/execution pivots, signalling that pure analytics subscriptions are under margin pressure.

### Gaps
- TradingView, Coinalyze, Breadcrumbs (breadcrumbs.app), DeBank feature depth, Glassnode/CryptoQuant/Santiment funding and customer counts, Nansen and Arkham funding: not researched with primary sources before the search budget ran out. (From prior knowledge only, unverified here: Nansen raised a ~$75M Series B led by Accel in Dec 2021; Arkham is backed by Founders Fund/Draper and runs a derivatives/spot exchange. Treat as unconfirmed.)
- Arkham `/intelligence/contract` response schema not read; whether it returns deployer/proxy/capabilities is unknown.
- Messari current pricing and whether Blockworks acquired it: unconfirmed (only a redirect observed).
- No reliable revenue figures for any of these companies were found.

## 2. Do any understand more than price: protocol dependencies, capital provenance, leverage loops, market-structure resilience?

### Takeaway
Partial, fragmented coverage exists for each idea, but no source found shows a product that models **protocol-to-protocol dependency graphs, recycled-vs-new capital, or leverage loops from execution traces**. The closest primitives are Nansen's "first funder"/related wallets, Arkham's bridge-leg pairing and counterparty flows, Bubblemaps' shared-funder Magic Nodes, Glassnode's entity-adjusted/point-in-time metrics, CoinGlass/Kaiko derivatives leverage data, and Sentora/Kaiko DeFi lending/risk data.

### Cited Findings
- Capital provenance primitives: Nansen "first funder", "related wallets", counterparties — [Nansen pricing guide](https://docs.nansen.ai/about/credits-and-pricing-guide); Arkham bridge tracking that pairs source/destination legs of cross-chain moves, flows and counterparties — [Arkham llms-full.txt](https://arkm.com/llms-full.txt); Bubblemaps Magic Nodes reveal shared senders/deposit addresses linking holders — [Bubblemaps wiki](https://wiki.bubblemaps.io/llms-full.txt)
- Leverage: CEX derivatives leverage proxies (OI, funding, liquidations, order books) — [CoinGlass pricing](https://www.coinglass.com/pricing); Kaiko Risk Indicators (OI, funding rates, options Greeks) and lending-protocol data — [Kaiko press release](https://www.kaiko.com/news/kaiko-acquires-amberdata-in-landmark-digital-asset-data-consolidation); on-chain perps positions (Hyperliquid/HyperCore) in Nansen and Arkham APIs — [Nansen](https://docs.nansen.ai/about/credits-and-pricing-guide); [Arkham](https://arkm.com/llms-full.txt)
- Institutional DeFi risk: Sentora combines analytics with risk tooling and curated DeFi access — [The Block](https://www.theblock.co/post/353220/intotheblock-trident-merger-institutional-defi-platform-sentora-25-million-usd-series-a)
- Market metrics with auditability: Glassnode "Point-in-Time" metrics described as immutable (Professional tier) — [Glassnode pricing](https://studio.glassnode.com/pricing)
- Protocol fundamentals (revenue, fees, users) rather than dependencies: Token Terminal metrics across 100+ chains for banks/asset managers — [Cointelegraph](https://cointelegraph.com/news/token-terminal-acquire-artemis-crypto-data-business)

### Inferences
- "Recycled vs new capital" and "who funded the liquidity" are answerable today only by manual tracing in Arkham/Nansen/Bubblemaps; none productise it as a metric in the sources found. This is a candidate gap, but it is not proven unserved (do not claim competitors cannot do it).
- Leverage-loop detection (e.g. deposit→borrow→redeposit across lending protocols, or looped LST positions) requires decoding internal calls across protocols; the wallet tools expose positions (Zerion, DeBank, Nansen DeFi holdings) but none of the docs read describe loop detection or cross-protocol exposure graphs. Dedicated DeFi risk firms (Gauntlet, Chaos Labs, LlamaRisk, Block Analitica, not researched here) are the more likely incumbents for that.

### Gaps
- Did not research DefiLlama, Gauntlet, Chaos Labs, LlamaRisk, Block Analitica, Allium, Flipside, Chainalysis/TRM/Elliptic (compliance graph) — these likely cover protocol dependency/exposure and attribution better than the retail tools; another researcher may cover them.
- Glassnode's entity-adjusted methodology and whether it exists on Ethereum/Base (vs Bitcoin) not verified.

## 3. Does anyone explain unverified contracts or contract behaviour? How are unknown contracts labelled?

### Takeaway
Among the wallet/market platforms, contracts are treated as **labels or noise to filter out**, not as things to explain. Bubblemaps hides contracts by default; Nansen/Arkham sell labels; Zerion/Dune decode known ABIs. The only documented contract-level feature found in this set is Arkham's undocumented-schema `/intelligence/contract` endpoint. Bytecode explanation of unverified contracts lives in a different category (decompilers like Dedaub, academic LLM decompilers), not in wallet/market analytics.

### Cited Findings
- Bubblemaps hides contracts and CEX/DEX addresses by default and excludes them from its decentralisation score; node types EOA/Contract/CEX/DEX — [Bubblemaps wiki](https://wiki.bubblemaps.io/llms-full.txt)
- Arkham: `/intelligence/contract/{chain}/{address}` "Get intelligence about a contract" (1 credit); transfer filter `contract:true`; no contract-specific tags or deployer logic seen; demo code falls back to "Unknown" for unlabelled addresses — [Arkham llms-full.txt](https://arkm.com/llms-full.txt)
- Zerion decodes transactions into trades/transfers/approvals (protocol-level interpretation of known contracts) — [Zerion developers](https://developers.zerion.io/pricing.md)
- Dedaub Decompiler offers AI reconstruction of contracts without verified source from decompiled bytecode, free for individuals; AI reconstruction cost meant usage was previously capped daily — [Dedaub product](https://dedaub.com/product/decompiler/); [Dedaub blog](https://dedaub.com/blog/decompile-bytecode-ai-reconstruction/)
- SCDBench (arXiv, May 2026) states >99% of Ethereum contracts are unverified and benchmarks LLM decompilers on 600 contracts — [arXiv 2605.29059](https://arxiv.org/html/2605.29059v1); DiSCo LLM decompiler (2025) — [arXiv 2506.19624](https://arxiv.org/abs/2506.19624v1)

### Inferences
- ParaLens's bytecode-first "what is this contract, what can it do, what did it do, with evidence" is not offered by any wallet/market analytics vendor reviewed. Its closest substitutes are decompilers (Dedaub) for analysts and label APIs (Arkham/Nansen) for "who is this". A possible positioning: supply contract-capability facts *to* these vendors (Nansen, Arkham, Token Terminal all buy/sell data; Token Terminal lists Nansen as a customer).
- Because label vendors present unknown contracts as unlabelled/"Unknown" or hide them, the share of activity routed through unlabelled contracts (clones, proxies, new deployments) is a plausible blind spot, but no source quantifies it.

### Gaps
- Could not confirm whether Nansen or Arkham show deployer, proxy implementation, or capability flags (mint/pause/blocklist/upgrade) anywhere in their UI. Etherscan, Blockaid, GoPlus, De.Fi, Tenderly, Phalcon/BlockSec (which do token/contract risk flags and traces) were not researched and are likely closer competitors on this axis.

## 4. Documented weaknesses: complaints, label accuracy, coverage gaps, pricing, layoffs/pivots

### Takeaway
The documented weaknesses are: privacy backlash and accuracy disputes (Arkham), price complaints and repeated plan churn (Nansen, Dune, Glassnode), probabilistic attribution that the vendors themselves caveat, short history/limits on cheap API tiers, and widespread layoffs/pivots (Nansen 2023, Messari 2025–26, Artemis 2026) signalling weak analytics-only economics.

### Cited Findings
- Arkham's 2023 Intel Exchange was branded "dox-to-earn"/"snitch-to-earn"; CEO said incentivising doxxing was "the whole point" (for scammers/hackers, not small private wallets) — [The Block](https://www.theblock.co/post/238929/arkham-ceo-faces-pushback-over-new-platform-as-debate-over-anonymity-rages); [Cointelegraph](https://cointelegraph.com/news/arkham-on-chain-intel-exchange-labeled-snitch-to-earn-by-crypto-twitter); referral links exposed customer emails at launch — [Cryptonews](https://cryptonews.com/news/crypto-startup-arkham-faces-backlash-for-doxxing-users-privacy-breach.htm)
- Arkham accuracy dispute: experts called its claim to have "deanonymized" Zcash shielded transactions inaccurate — [Yahoo Finance](https://finance.yahoo.com/news/arkham-attacks-zcash-community-public-181414927.html)
- Arkham itself labels predictions as ~80%+ "probabilistic attribution" vs ~98% verified — [Arkham llms-full.txt](https://arkm.com/llms-full.txt); Bubblemaps: undetected clusters do not affect its score — [Bubblemaps wiki](https://wiki.bubblemaps.io/llms-full.txt)
- Nansen: Product Hunt reviewer called Pro "very expensive" for retail; old VIP CSV export at $1,490/mo — [Product Hunt](https://www.producthunt.com/products/nansen/reviews); [substack](https://nftsfornormies.substack.com/p/reviewing-nft-tools-my-review-of); third-party caution that mislabelled/stale labels can skew automated strategies — [rfp.wiki](https://www.rfp.wiki/vendors/nansen). No Reddit threads surfaced in search.
- Tier gating: Glassnode Advanced API Light = 14 days history, 50 calls/day — [Glassnode pricing](https://studio.glassnode.com/pricing); CoinGlass commercial use requires $299+ — [CoinGlass pricing](https://www.coinglass.com/pricing); Dune free is view-only — [Dune pricing FAQ](https://docs.dune.com/learning/how-tos/pricing-faqs.md)
- Layoffs/pivots: Nansen −30% (2023) — [Decrypt](https://decrypt.co/142890/blockchain-analytics-firm-nansen-cuts-workforce-by-30); Messari −15% (Jan 2025) then CEO exit + layoffs + AI pivot (Mar 2026) — [The Block 2025](https://www.theblock.co/news/business/2025-01-10-messari-lays-off-roughly-15-of-staff-amid-industry-wide-cuts-ceo-turner-confirms-334094); [The Block 2026](https://www.theblock.co/news/business/2026-03-16-messari-ceo-steps-down-layoffs-393840); Artemis: half the team left, crypto data sold — [Cointelegraph](https://cointelegraph.com/news/token-terminal-acquire-artemis-crypto-data-business); Nansen shifted from analytics to execution — [The Block](https://www.theblock.co/post/386116/nansen-rolls-out-integrated-ai-trading-solana-base)

### Inferences
- Label accuracy is the core trust problem of entity platforms; vendors manage it with confidence badges, not evidence. A product whose every claim cites bytecode/trace evidence directly addresses that weakness (consistent with ParaLens ADR 0002), and avoids the doxxing backlash because it does not name people.
- Pivots to trading (Nansen) and tokens (ARKM, BMT, SAN) suggest subscription analytics alone is hard to sustain at retail prices.

### Gaps
- Systematic Reddit/X/Trustpilot complaint mining was not possible (search budget, Reddit not surfaced). Arkham's 2025–2026 exchange status and any layoffs not verified.

## 5. Which features do customers actually pay for?

### Takeaway
Tier structures show money is paid for: (1) **commercial/redistribution licences and data shares** (Snowflake/BigQuery), (2) **higher-resolution, longer-history, point-in-time data**, (3) **API volume** (credits/RPS), (4) **premium labels** (Nansen charges 5x for premium vs common labels), and (5) **derivatives data for traders**. Institutional logos cluster at Token Terminal and Kaiko (fundamentals and market data), not at retail wallet trackers.

### Cited Findings
- Premium labels cost 50 credits vs 10 for common labels; Agent queries 100–400 credits — [Nansen pricing guide](https://docs.nansen.ai/about/credits-and-pricing-guide)
- Glassnode's Professional jump ($49 → $584+/mo) buys commercial licence, 10-min resolution, 15y history, point-in-time metrics, and data shares/expert services — [Glassnode pricing](https://studio.glassnode.com/pricing)
- CryptoQuant gates on-chain API behind Professional and block-level/unlimited behind $799 Premium — [CryptoQuant pricing](https://cryptoquant.com/pricing)
- Santiment gates real-time, no-lag API behind Max ($249) — [Santiment pricing](https://app.santiment.net/pricing)
- Token Terminal's top tiers are API and Datashare (raw blockchain data, BigQuery/Snowflake, SLA), with bank/asset-manager/ETF-issuer logos — [Token Terminal pricing](https://tokenterminal.com/pricing)
- Kaiko+Amberdata: 260+ institutional clients (banks, asset managers, hedge funds, exchanges) — [Kaiko press release](https://www.kaiko.com/news/kaiko-acquires-amberdata-in-landmark-digital-asset-data-consolidation)
- Arkham API customers reported as hedge funds, compliance teams and governments (commentary) — [RootData](https://www.rootdata.com/projects/detail/arkham?k=NTQzNg%3D%3D)
- Dune monetises execution (queries, API exports by MB, private queries), not viewing — [Dune pricing](https://dune.com/pricing)

### Inferences
- If ParaLens sells, the evidence favours selling *data feeds/licences* (contract capability facts, family feeds) to data vendors, funds and compliance teams over a retail dashboard competing at $49/mo with Nansen.
- "Explanation" as a paid feature is unproven in this market: no vendor reviewed prices contract explanation as a line item.

### Gaps
- No published case studies with ROI or revenue by tier were found for any vendor; customer counts other than Kaiko's are not public.
