# Machine-readable blockchain intelligence for agents, and pre-transaction safety for wallets (as of 2026-12-14)

Scope note: research stopped early because the shared web-search budget for this run ran out (about 26 searches and fetches were done). Items not reached are listed under each Gaps section. Figures marked "self-reported" come from the vendor itself. Figures marked "inference" are my reasoning, not sourced facts.

## 1. x402: real volume, wash share, top endpoints, and which data/security APIs earn

### Takeaway
x402 carries hundreds of millions of settlements, but only tens of millions of dollars in total value. About half of that value is self-dealing. TRM puts the agent-driven part at roughly $5–11K a month in 2026. Supply is huge (more than 5,000 services, about 83K endpoints, median price $0.005), while paid demand is concentrated in a handful of services. The best-known onchain data seller, Nansen, has about 111 unique payers in one public tracker.

### Cited Findings
- **TRM Labs (primary, published 2026-09-09, modified 2026-11-26):**
  - About 198.9M settlements and about $52.7M settled value through known x402 facilitators on Base, Solana and Polygon since May 2025.
  - $25.62M remains after removing self-payments, bulk flows from one or two payers, and sellers with fewer than 10 distinct buyers. Roughly half falls away.
  - Agent-attributed share is 0.6%–7.5% of screened commerce. The agent run-rate is about $5,000–11,000 a month, and the number of agents transacting peaked in spring 2026 and then fell.
  - USDC settled 99.6% of the value.
  - Late-2025 volume was mostly speculation (meme-token mints) plus a burst to one AI-analysis service. H1 2026 volume concentrated in a single payment contract.
  - No per-seller figures and no breakdown for data or security APIs.
  - — [TRM Labs](https://www.trmlabs.com/trm-tech-blog/whos-actually-paying-measuring-ai-agent-payments-onchain); secondary coverage: [Decrypt](https://decrypt.co/378103)
- **Artemis (via Forkast, 2026-07-10):** about 50% of x402 transactions are artificial (self-dealing or wash). The protocol reported 75.41M transactions and $24M volume over 30 days, with an average transaction of $0.32. Major Matters' tracker puts real daily volume at $28K–40K, and CoinDesk at about $28K. — [Forkast](https://forkast.news/half-of-x402s-transaction-volume-is-artificial-the-infrastructure-layer-keeps-building-anyway/)
- **Other aggregator figures:**
  - A later Artemis figure reportedly puts the gamed share at about 48% of transactions and about 81% of volume.
  - Trackers disagree: Allium about $3M a month versus Artemis under $2M.
  - These come from a search summary of aggregator pages and were not verified against Artemis directly. — [cryptorank](https://cryptorank.io/news/feed/7b00b-x402-agentic-ai-commerce-growth); [Startup Fortune](https://startupfortune.com/ai-agents-have-moved-over-200-million-payments-on-x402-but-half-may-be-fake/)
- **Facilitator incentive:** the CDP facilitator gives 1,000 free transactions a month, then charges $0.001 each. This is plausibly a driver of self-pinging. — [paragraph.com analysis, 2026-05-20, citing CDP docs](https://paragraph.com/@0x92de1d5b5928bfd5acf89cc503249d1ed9be0c9d/165m-x402-transactions-dollar28k-daily-volume-whats-actually-happening)
- **Supply side, x402station "State of x402" (data to 2026-12-13):**
  - 5,338 active services and 82,911 effective payable endpoints.
  - Price distribution: median $0.005 per call. 44,852 endpoints are priced $0.001–0.01, 30,140 at $0.01–0.1, 6,263 at $0.1–1, and 1,228 at $1–10.
  - 99.6% of endpoints settle on Base.
  - Per-service paid calls / unique payers (the tracker's `totalCalls` window is not stated):

    | Service | Paid calls | Unique payers |
    | --- | --- | --- |
    | orbisapi.com | 21,857 | 6,032 |
    | a "signal-engine" service | 11,263 | 35 |
    | **Nansen** | **7,466** | **111** |
    | x402.twit.sh | 6,927 | 81 |
    | QuickNode | 5,783 | 36 |

  - No security or token-risk vendor appears in the leaderboard it shows. — [x402station](https://www.x402station.io/state-of-x402)
- **Coinbase Bazaar:**
  - A CDP docs snapshot shows "141 services". Example top listings: Gloria AI News at $0.01 with 529 transactions, AIXBT Agent at $0.01 with 81 transactions.
  - Search ranks by relevance plus a quality score that uses recent call volume and unique payers.
  - — [CDP Bazaar docs](https://docs.cdp.coinbase.com/x402/bazaar); [CDP list-bazaar-resources](https://docs.cdp.coinbase.com/agentic-wallet/mcp/mcp-tools/list-bazaar-resources.md)
  - Coinbase also launched Agentic.Market, a directory with pricing and volume. I could not read live rankings. — [Coinbase](https://www.coinbase.com/developer-platform/discover/launches/agentic-market)
- **GoPlus on x402:**
  - The official page x402.gopluslabs.io lists `POST /api/detect-token` at **$0.20 USDC per call**, paid in USDC on Base. — [GoPlus x402 page (search snippet)](https://x402.gopluslabs.io)
  - When fetched on 2026-12-14 the page returned "certificate has expired", so the endpoint may be poorly maintained. This is my observation; I could not reach the page again.
  - Third-party wrappers resell GoPlus-derived token safety at $0.002–$0.005 a call. — [2s.io](https://2s.io/crypto/token-safety); [mcp.so token-safety-x402](https://mcp.so/servers/token-safety-x402)
  - GoPlus says it extended coverage to x402 transactions in Q4 2025, with no usage figures. — [CoinDesk Research, commissioned by GoPlus](https://www.coindesk.com/research/goplus-security-h2-2025)
- **Nansen on x402 (verified in docs):**
  - Price = credit cost × $0.01. Basic data is $0.01 (screener, balances, transactions, PnL, DEX trades, flows). Premium and Smart Money are $0.05; historical endpoints are $0.25.
  - **"Agent (Fast)" costs $1.00 and "Agent (Expert)" $4.00.**
  - Labels, premium labels, sanctions and the RA agent are NOT sold over x402 (API key required).
  - Accepted on Base (CDP), Solana (PayAI) and Monad. x402 V2 only. An MPP/Tempo rail is also offered.
  - — [Nansen x402 docs](https://docs.nansen.ai/getting-started/agentic-payments/x402-payments)
- **Other data vendors listing x402 pay-per-call** (pages surfaced, prices not extracted): CoinGecko, CoinMarketCap, Birdeye, Blockscout, Arkham. — [CoinGecko](https://docs.coingecko.com/ai-integration/x402); [CMC](https://coinmarketcap.com/api/documentation/ai-agent-hub/x402); [Birdeye](https://docs.birdeye.so/reference/x402.md); [Blockscout](https://docs.blockscout.com/devs/x402-payments); [Arkham llms guide](https://arkm.com/llms/guides/x402-pay-per-request-for-agents.md)
- **Webacy** lists "Pay-Per-Request with x402" in USDC on Base, but publishes no per-endpoint prices. Billing is in compute units. — [Webacy pricing docs](https://docs.webacy.com/pricing)
- **Developer adoption (GitHub/npm, measured 2026-12-14 via the GitHub API and npm downloads API):**
  - x402-foundation/x402: 6,869 stars. coinbase/x402 is now a fork with 189 stars.
  - npm, last 30 days: `@x402/core` 3,026,404; `x402` 2,571,325; `@x402/fetch` 1,129,159; `x402-fetch` 59,519. npm counts include CI installs and are an upper bound on real use.
  - — [GitHub x402-foundation/x402](https://github.com/x402-foundation/x402); [npm downloads API](https://api.npmjs.org/downloads/point/last-month/@x402/core)

### Inferences
- Developer activity around x402 (millions of SDK downloads a month) runs orders of magnitude ahead of paid demand. Real agent spend across all of x402 is at most about $11K a month by TRM's bounds, and about $30–40K a day of all screened commerce by Major Matters' bound. A security API cannot build a business on x402 revenue alone in 2026. x402 is a distribution and discovery channel, not a revenue channel.
- Nansen is one of the top 3–5 x402 services by paid calls, with about 7.5K calls from 111 payers. At $0.01–$0.05 a call, that is roughly $75–$400 in gross revenue for the tracked window (inference: calls × price band, mix unknown).
- GoPlus's $0.20 is about 40× the x402 median price. Cheap resellers undercut it by 40–100× using GoPlus's own (free-tier) data. Binary token-risk flags are being commoditised on x402.
- Nansen prices a synthesized "Agent" answer at 100–400× a raw data call. This is the clearest public price signal that an explained answer can command a premium over raw data. It is a price list, though, not evidence of purchases.

### Gaps
- No public per-seller revenue ranking for x402, and no breakdown for security or token-risk APIs (TRM does not give one; x402station ranks by calls only).
- Questflow's x402 volumes were not researched (search budget exhausted).
- I could not independently confirm the $0.20 GoPlus price from a live 402 response: the TLS certificate had expired and a direct probe was not permitted in this session.
- The time window for x402station's `totalCalls` is not stated.

## 2. MCP servers for blockchain data and security: tools, pricing, adoption

### Takeaway
The big data vendors (Etherscan, Alchemy, Dune, Nansen) ship hosted MCP servers that sit on their existing API plans. These expose raw data tools, not risk verdicts. Security vendors' MCP servers (GoPlus, Blockaid) exist but adoption is tiny: goplus-mcp has 7 GitHub stars and 117 npm downloads a month, and Blockaid's agent tooling is "private beta".

### Cited Findings
- **Etherscan MCP:**
  - 22 tools on the authenticated server, 17 keyless. They cover balances, transactions, transfers, token info and holders, contract source/ABI/creation, logs, address labels (PRO+), `get_funded_by`, ENS, gas, and a widget renderer.
  - Calls count against the API plan. Covers 50+ chains.
  - No risk-flagging tool. The example prompt asks the agent to "summarize what a verified contract does" from source.
  - No x402 support.
  - — [Etherscan MCP docs](https://docs.etherscan.io/build-with-ai/mcp)
- **Alchemy MCP:**
  - Hosted with OAuth; docs say 168 tools, some for account management. — [Alchemy MCP docs](https://www.alchemy.com/docs/docs/alchemy-mcp-server)
  - The alchemyplatform/alchemy-mcp-server repo has 88 stars. `@alchemy/mcp-server` had 3,093 npm downloads in the last 30 days (measured 2026-12-14). — [GitHub](https://github.com/alchemyplatform/alchemy-mcp-server)
- **Dune MCP:** launched 2026-03-03. 12 tools on one endpoint (find tables, write and run DuneSQL, fetch results, charts, `getUsage`). Uses existing Dune API credits. No adoption numbers. — [Dune blog](https://dune.com/blog/dune-mcp)
- **Nansen MCP:** hosted at mcp.nansen.ai for Claude and Cursor. Corbits/ABK Labs serve Nansen's API and MCP via x402. — [Nansen/Corbits post](https://nansen.ai/post/how-corbits-uses-nansen’s-api-and-mcp-to-power-the-next-wave-of-intelligent-agents); [agents.nansen.ai](https://agents.nansen.ai/)
- **GoPlus MCP:**
  - Tools: token security (EVM), address security, phishing site detection, NFT security. Requires a GoPlus API key and secret. — [goplus-mcp README](https://unpkg.com/goplus-mcp@1.0.1/README.md)
  - The GoPlusSecurity/goplus-mcp repo has 7 stars and was last pushed 2025-05-29. npm `goplus-mcp` had 117 downloads in the last 30 days (both measured 2026-12-14). — [GitHub](https://github.com/GoPlusSecurity/goplus-mcp)
- **Blockaid agent tooling:** a pre-built LangChain tool, a "lightweight MCP server" for transaction simulation and threat data, OpenAI function calling, and guides for Eliza and Virtuals G.A.M.E. The tooling is "rolling out in private beta". The post (published 2025-01-02, updated 2026-12-03) describes neither the response format nor pricing. — [Blockaid blog](https://blockaid.io/blog/how-to-build-smarter-safer-onchain-ai-agents-with-blockaid)
- **Security MCP ecosystem on GitHub (search 2026-12-14):**
  - The largest curated list, demcp/awesome-web3-mcp-servers, has 617 stars.
  - Security-specific repos are tiny: Veridise/audithub-mcp 22 stars; RugProof 13; several GoPlus-wrapper and honeypot-check MCP repos with 0 stars.
  - — [GitHub search](https://github.com/search?q=blockchain+security+mcp&type=repositories)

### Inferences
- In MCP, "contract intelligence" is currently either raw data (Etherscan, Alchemy, Dune) that the LLM must interpret itself, or binary flags (GoPlus). An evidence-backed explanation object that sits between the two has no visible incumbent among MCP servers. Measured MCP adoption for security tools is so low that this is weak evidence of demand, not of an open field.
- The Etherscan example prompt ("summarize what a verified contract does") shows the explain-this-contract use case is expected. It only works for verified source; unverified bytecode is not served.

### Gaps
- Not researched (budget): Arkham MCP, CertiK, Chainalysis MCP, Webacy MCP (none found in the searches run), Hexagate MCP; Smithery/Glama install counts; the official MCP registry.
- Nansen MCP adoption numbers were not found.

## 3. Agent frameworks and trading agents: do they integrate contract or token security checks?

### Takeaway
Where agents do security checks, the vendors are Blockaid (MetaMask Agent Wallet, Bankr) and GoPlus (ElizaOS plugin, third-party Bankr tools), bought through B2B integrations, not per-call. Coinbase AgentKit has no official security action provider. I found no evidence of agents paying for security checks over x402.

### Cited Findings
- **MetaMask Agent Wallet:** early access in June 2026, official launch 2026-08-06. Every transaction passes Blockaid threat scanning, simulation and MEV protection. Users set spending limits and protocol permissions for their agents. — [Crypto Briefing](https://cryptobriefing.com/metamask-launches-ai-agent-wallet-for-automated-onchain-trading/); [Crypto APIs blog](https://cryptoapis.io/blog/590-ai-agent-wallets-are-here-what-metamasks-launch-means-for-blockchain-developers); [The Block](https://theblock.co/post/403865/metamask-debuts-agent-wallet-giving-ai-bots-self-custody-access-ethereum)
- **Bankr:**
  - Integrated Blockaid's real-time transaction and token validation, blocking malicious tokens, scam contracts and impersonations. Covers Base, Solana, Ethereum and Polygon, across X, Farcaster, Telegram, Base App and Bankr's terminal. Published 2025-11-11, updated 2026-11-02. No metrics, and no description of what the user sees. — [Blockaid blog](https://blockaid.io/blog/blockaid-expands-protection-to-the-bankr-experience)
  - A separate third-party "BankrGuard" token checker combines GoPlus (honeypot and permissions), RugCheck and Helius. It is not Bankr's own documentation. — [DexScreener listing](https://dexscreener.com/base/0xef74041503f96c0a2ef1930e0dedb971d55ee24f410426bf46f2263e0cfd5681)
- **ElizaOS:** GoPlus ships a security plugin providing token security detection to Eliza agents (Jan 2025). — [GoPlus blog](https://blog.gopluslabs.io/2025/01/04/financing/GoPlus%20Security%20Plugin%20Empowering%20Eliza%20AI%20Agents%20with%20Security%20Intelligence/); [ElizaOS partner brief](https://elizaos.github.io/knowledge/docs/partners/goplus/brief.md)
  - The elizaOS/eliza repo has 19,980 stars (2026-12-14). — [GitHub](https://github.com/elizaOS/eliza)
- **Coinbase AgentKit:** no official GoPlus or Blockaid action provider was found. Security must be added through a custom ActionProvider. — [AgentKit README](https://raw.githubusercontent.com/coinbase/agentkit/main/README.md)
  - coinbase/agentkit has 1,372 stars, and `@coinbase/agentkit` had 17,336 npm downloads in the last 30 days (2026-12-14). — [GitHub](https://github.com/coinbase/agentkit)
- **GoPlus AgentGuard (self-reported, Q4 2025):** more than 200 agents "protected", 1,500+ skills scanned (about 12% flagged), 47 malicious transactions blocked. "Protected" is undefined. — [CoinDesk Research, commissioned by GoPlus](https://www.coindesk.com/research/goplus-security-h2-2025)
- **Long tail of indie "pre-trade guard" tools for agents** (dev.to posts, Hermes plugin "true402 swap guard"; mostly Solana honeypot and rug screens) shows builder interest. These are individual developers, not adoption evidence. — [Hermes true402 swap guard](https://hermes-agent.nousresearch.com/docs/plugins/true402-swap-guard); [dev.to](https://dev.to/roklabs/add-pre-trade-security-to-your-crypto-agent-in-5-lines-3lam)

### Inferences
- The proven path to agent security revenue is the same as for wallets: embed in the agent's wallet or execution layer (MetaMask Agent Wallet, Bankr) under a B2B contract. A pay-per-call purchase by each agent is not that path. The distribution winners are the wallet and agent-platform operators.
- These integrations stress block or allow before execution. None of the sources describe an explanation shown to the agent or user.

### Gaps
- Not checked (search budget exhausted): Virtuals, Olas, Giza, Wayfinder, Hey Anon, Brian, Questflow. Also not checked: whether Coinbase's Agentic Wallet runs any scanning.
- No dollar figures for what Bankr or MetaMask pay Blockaid.

## 4. Pre-transaction security market for wallets and apps

### Takeaway
The market is B2B-embedded and dominated by Blockaid. Its customers include MetaMask (default-on since early 2024), Coinbase Wallet, Uniswap, OpenSea, Ledger, Rainbow, Jupiter and OKX, and it claims 500M+ transactions screened a month. Funding is $83M or more; pricing is not public. Standalone consumer extensions consolidated: Wallet Guard went to Consensys (Jul 2024), Hexagate to Chainalysis (Dec 2024, about $60M reported), and Pocket Universe reportedly to Kerberus (Aug 2025, single source). GoPlus is the high-volume, low-price API, with about 22M token-security calls a day (self-reported) but small reported revenue.

### Cited Findings
- **Blockaid funding:**
  - $33M at launch in 2023 ($6M seed plus $27M Series A led by Ribbit). — [The Block](https://www.theblock.co/amp/post/258907/blockaid-web3-security-funding-israel)
  - $50M Series B led by Ribbit with GV, Variant and Cyberstarts, for $83M total. — [The Block](https://www.theblock.co/amp/post/341601/blockaid-closes-50-million-series-b-machine-learning-security)
  - A $40M round in Nov 2026 is reported only by multiples.vc, citing Axios Pro. **Unconfirmed.** — [multiples.vc](https://multiples.vc/private-comps/blockaid)
- **Blockaid scale and products:** screens more than 500M transactions a month (self-reported). In May 2026 it launched Risk Exposure, a real-time screening API for institutions. — [Blockaid press release, 2026-05-13](https://www.aap.com.au/aapreleases/cision20260513ae58813/)
- **Blockaid customers:**
  - Coinbase, MetaMask and Uniswap are on Blockaid's site. Other profiles list OpenSea, Ledger, Rainbow, Jupiter and OKX. Pricing is not disclosed. — [blockaid.io](https://blockaid.io/); [apis.io profile](https://apis.io/providers/blockaid/)
  - MetaMask turned Blockaid alerts on by default: Ethereum extension in Jan 2024, then Linea, BNB, Polygon, Arbitrum, Optimism and Avalanche in Feb 2024. MetaMask had about 30M MAU at the time. — [The Block, 2024-02-20](https://www.theblock.co/amp/post/278156/metamask-blockaid-security-alerts)
  - Coinbase Wallet uses three Blockaid APIs and scanned 114M transactions and dApp connections in about five months, blocking about 800K malicious dApp connections. It claims more than $75M saved (vendor or customer reported). — [The Block, 2024-03-13](https://theblock.co/post/282230/coinbase-wallet-blockaid-75-million-usd)
- **GoPlus, H2 2025 (CoinDesk Research report commissioned by GoPlus, so effectively self-reported, published 2026-02-10):**
  - Token Security API averaged 22.2M calls a day, down 24.3% vs H1. The decline came from free-tier users; paid B2B volume was described as "stable".
  - More than 80 wallets, data platforms, trading tools and exchanges subscribed to the B2B platform since Q3 2025.
  - GoPlus App: $3.1M lifetime revenue, but only $18.3K in H2 2025, down 86% vs H1. "Ecosystem profit" of $3.44M is undefined.
  - The browser extension averaged 311K daily active addresses.
  - No API pricing disclosed.
  - — [CoinDesk Research](https://www.coindesk.com/research/goplus-security-h2-2025)
- **Consolidation:**
  - Consensys acquired Wallet Guard in July 2024 (terms undisclosed); the team joined MetaMask's Product Safety team. — [Consensys](https://consensys.io/blog/consensys-acquires-wallet-guard-to-enhance-metamask-security); [The Block](https://www.theblock.co/news/deals/2024-07-03-consensys-acquires-wallet-guard-to-help-protect-metamask-users-against-hacks-and-scams-303347)
  - Chainalysis acquired Hexagate (announced 2024-12-18). The price is reported at about $60M, an industry estimate. Hexagate clients include Coinbase and Consensys. — [Cointelegraph](https://cointelegraph.com/news/chainalysis-acquires-web3-security-firm-hexagate); [Decrypt](https://decrypt.co/297729/chainalysis-scoops-up-blockchain-security-firm-hexagate-amid-surge-in-crypto-hacks)
  - Pocket Universe was acquired by Kerberus in Aug 2025 according to CB Insights. **Single source.** — [CB Insights](https://www.cbinsights.com/compare/pocket-universe-vs-wallet-guard)
- **Webacy:** usage-based compute units, developer plans in its portal, enterprise custom pricing, and x402 pay-per-request. Products: wallet screening, risk screening, transaction analysis, simulation, fund-flow tracing. — [Webacy pricing](https://docs.webacy.com/pricing)

### Inferences
- **Market structure:** the money is in B2B contracts with wallets, exchanges and dApps (Blockaid, Hexagate inside Chainalysis), where security is bundled and on by default. Consumer extensions were acquired into wallets rather than growing as standalone businesses (Wallet Guard into MetaMask, Pocket Universe into Kerberus).
- GoPlus's numbers (tens of millions of calls a day, tiny app revenue, revenue falling) suggest raw token-risk calls are a near-free commodity, with monetisation via enterprise and token incentives.
- A new entrant selling "is this contract safe" to wallets competes against default-on Blockaid at the largest wallets. The open space is more likely explanation depth (unknown or unverified contracts, evidence), or segments Blockaid doesn't serve, than verdicts.

### Gaps
- Blockaid's prices, revenue, and the 2026 round; MetaMask's own security-alert stack after Wallet Guard; Coinbase wallet scanning beyond 2024; Web3 Antivirus; Kerberus funding.
- Pricing for Tenderly and Alchemy transaction simulation was not retrieved (search budget exhausted).

## 5. Losses that motivate the market (2025–2026)

### Takeaway
Signature and drainer phishing losses fell sharply in 2025: $83.85M, down 83% from about $494M in 2024 (Scam Sniffer). The attacks shifted to many small attacks (average loss $790) plus occasional whale cases. Address poisoning produced the largest single loss, $50M in Dec 2025 per PeckShield. I found no confirmed full-year 2026 totals.

### Cited Findings
- **Scam Sniffer 2025 (article 2026-01-03):**
  - $83.85M lost, down 83% from about $494M in 2024. About 106K victims, down 68%.
  - Q3 peak of $31M. Monthly range from $2.04M (Dec) to $12.17M (Aug).
  - Largest single theft $6.5M (Permit, Sept). Permit was 38% of losses in incidents over $1M. 11 incidents over $1M, down from 30 in 2024.
  - EIP-7702 malicious-delegation cases after Pectra: two August cases totalled $2.54M.
  - Average loss $790.
  - Scope is signature phishing only (excludes hacks and exploits), so the totals are a lower bound.
  - — [Cointelegraph](https://cointelegraph.com/news/crypto-phishing-losses-fell-83-percent-2025-wallet-drainers); [Cryptonews](https://cryptonews.com/news/wallet-drainer-phishing-losses-fall-to-84m-in-2025-down-83/)
- **Address poisoning:** the $50M theft in December 2025 was reported by PeckShield. Coverage links the growth to cheaper fees after Fusaka. — [Cointelegraph](https://cointelegraph.com/news/crypto-phishing-losses-fell-83-percent-2025-wallet-drainers); [search summary of Scam Sniffer coverage](https://drops.scamsniffer.io/scam-sniffer-2025-crypto-phishing-losses-fall-83-to-84-million/)
- **January 2026:** signature phishing up 200%, with losses above $6M (headline only). — [Decrypt](https://decrypt.co/357450/signature-phishing-up-200-as-january-losses-pass-6m?amp=1)
- **Conflicting figure:** SQ Magazine cites $713M stolen and 158K compromises, partly attributed to Chainalysis. It doesn't match Scam Sniffer and is treated as unreliable. — [SQ Magazine](https://sqmagazine.co.uk/phishing-and-wallet-drainer-incidents-statistics.md)

### Inferences
- The drainer-phishing loss pool in which pre-signing warnings act directly is now about $84M a year. That is small relative to the security vendors' valuations. The argument for pre-transaction tools rests more on default-on wallet protection, compliance and institutional screening (Blockaid's 2026 Risk Exposure launch) than on consumer phishing loss alone.
- Phishing losses falling 83% while default-on scanning spread through 2024–2025 (MetaMask, Coinbase Wallet) is consistent with, but does not prove, that embedded scanning works. Scam Sniffer attributes the trend to market activity.

### Gaps
- No full-year 2026 Scam Sniffer total, no 2026 monthly series, and no annual address-poisoning loss total. Fake-token and approval-phishing totals for 2026 are also missing. Chainalysis 2026 crime report figures were not retrieved.

## 6. Do agents or wallets need "explain this unknown contract with evidence", or is a binary score enough?

### Takeaway
The evidence is thin and indirect. Shipped products (Blockaid in MetaMask and Bankr, GoPlus flags) optimise for block/allow and do not advertise explanations. The demand signals for explanation are a price signal (Nansen's synthesized "Agent" answers at $1–4 versus $0.01 data calls) and use-case framing (Etherscan's MCP example "summarize what a verified contract does"). I found no developer survey or usage data settling the question.

### Cited Findings
- Blockaid's agent page describes simulation that "predict[s] outcomes and identif[ies] risks" without specifying verdict versus reasons. The Bankr and MetaMask integration posts describe blocking only. — [Blockaid agent blog](https://blockaid.io/blog/how-to-build-smarter-safer-onchain-ai-agents-with-blockaid); [Blockaid–Bankr](https://blockaid.io/blog/blockaid-expands-protection-to-the-bankr-experience); [The Block on MetaMask](https://www.theblock.co/amp/post/278156/metamask-blockaid-security-alerts)
- The GoPlus MCP exposes token, address, phishing-site and NFT checks: categorical flags, not narratives. — [goplus-mcp README](https://unpkg.com/goplus-mcp@1.0.1/README.md)
- Etherscan's MCP offers `get_contract_source`/`get_contract_abi`/`get_contract_creation`, with an example prompt to summarise what a verified contract does and who deployed it. The explanation is done by the LLM over verified source; no tool covers unverified bytecode or risk. — [Etherscan MCP docs](https://docs.etherscan.io/build-with-ai/mcp)
- Nansen sells synthesized "Agent (Fast)" at $1.00 and "Agent (Expert)" at $4.00 per call over x402, against $0.01–$0.25 for data endpoints. — [Nansen x402 docs](https://docs.nansen.ai/getting-started/agentic-payments/x402-payments)
- Resellers sell GoPlus-derived binary token-safety at $0.002–$0.005 per call, against GoPlus's own $0.20. — [2s.io](https://2s.io/crypto/token-safety); [GoPlus x402](https://x402.gopluslabs.io)
- MetaMask Agent Wallet pairs Blockaid scanning with simulation and user-set protocol permissions. Agents are constrained by policy (allowed protocols), which is a different control model from per-contract judgement. — [Crypto Briefing](https://cryptobriefing.com/metamask-launches-ai-agent-wallet-for-automated-onchain-trading/)

### Inferences
- For the **gate** decision (sign or don't), market practice says a verdict suffices. Wallets and agent platforms want a fast, low-false-positive block, and that slot is held by Blockaid at the large wallets.
- **Explanation with evidence** has an opening where the verdict is insufficient or unavailable:
  1. Unverified or new contracts, where Etherscan-style "LLM reads source" fails.
  2. Agents choosing or justifying a counterparty and protocol before policy allow-listing (the MetaMask permission model needs someone to decide what to allow).
  3. Analysts, compliance and incident triage, where reasons are required.
  4. Disputing or auditing a vendor verdict.

  These are inferences; no source measured demand for them.
- The price signals suggest commodity flags are trending toward $0.002–0.005 a call, while synthesized answers can be listed at $1+. A real buyer base at the high price is not demonstrated: Nansen has about 111 x402 payers across all endpoints.

### Gaps
- No developer discussions, surveys or wallet UX studies on alert fatigue or explanation versus verdict were retrieved (the search budget ran out before that query ran).
- No response schemas for Blockaid or Webacy were retrieved, so I can't say whether they return reason codes. GoPlus field-level flags are known from general knowledge but were not re-verified here.
