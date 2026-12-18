# ParaLens has found a gap, not yet a market

ParaLens is not building something commercially pointless, but nobody has yet been shown to pay for what it builds in the form it now takes. The evidence supports a real but narrow gap: no vendor publicly sells evidence-backed, accuracy-measured answers about what freshly deployed and unverified contracts are, what they can do and what they did. ABI-driven data pipelines return null for unverified code ([Moralis](https://docs.moralis.io/web3-data-api/transaction-labelling); [Allium](https://docs.allium.so/historical-data/supported-blockchains/evm/core-schemas/decoded/contracts)). Several of the costliest recent failures sit in exactly that blind spot: Bybit's signers delegatecalled into an unverified contract deployed three days earlier ([Cyfrin](https://www.cyfrin.io/blog/safe-wallet-hack-bybit-exploit)); drainers mint single-use CREATE2 contracts to dodge blocklists ([Scam Sniffer](https://drops.scamsniffer.io/wallet-drainers-starts-using-create2-bypass-wallet-security-alert/)); and nobody published a complete list of the Balancer V2 forks hit by shared vulnerable code ([Bankless](https://www.bankless.com/read/unpacking-the-balancer-v2-exploit-fallout.md)). The money, though, buys **decisions at a moment**, not explanations: attribution for prosecutors, block or allow at signing, pause on exploit, list or don't list. Each individual capability ParaLens has is available free or cheaply somewhere. Three facts dominate the commercial picture. The largest budgets (compliance and law enforcement, where TRM is approaching **$100M ARR** and ICE awarded a **$94.7M** sole-source contract) pay for *naming entities*, which ParaLens's own ADR 0002 rules out. Security buyers pay funded incumbents for verdicts, and those incumbents buy capability rather than build it. And the "economic intelligence and prediction" direction has the weakest evidence of all. The best-supported opportunity is **asset onboarding and post-listing change monitoring** for exchange listing teams, custodians and lending or curator listing processes, with a **contract-classification data feed** to security and data vendors second. Willingness to pay is unproven for both. ParaLens has **zero human labels**, so it cannot yet claim the accuracy that is its main differentiator. Most of what it sees each day is clones and helper contracts, so labels and a short, falsifiable round of customer tests should come before any more infrastructure.

---

## 1. Executive summary: a defensible niche exists only if it is sold inside someone's decision

The founders asked whether ParaLens is technically advanced but commercially unnecessary. **For about half of what has been built, the honest answer is yes.** The immutable fact store, ClickHouse warehouse, tip follower, x402/MCP serving layer and the all-deployments family feed are well engineered. They duplicate commodity infrastructure, and none of them is something a buyer has been observed paying a newcomer for. Raw EVM data now costs **$70–480 a month** from HyperSync ([Envio](https://envio.dev/pricing/hypersync)), BigQuery's blockchain datasets charge nothing for storage ([Google Cloud](https://docs.cloud.google.com/blockchain-analytics/docs/overview?authuser=2)), and the companies that tried to sell data alone were wound down or sold for their customer contracts. Flipside sold its data business to SonarX *without its IP*, and its CEO said "the hard problem was never the data. It was meaning" ([GlobalFintechSeries](https://globalfintechseries.com/blockchain/flipside-sells-blockchain-data-business-to-sonarx-commits-fully-to-edisyl-enterprise-ai-platform/)).

**The other half, the bytecode classifier and its evidence discipline, addresses something real.** Etherscan says about 1% of Ethereum contracts are verified ([Etherscan KB](https://kb.etherscan.com/what-is-similar-match-bytecode)), and an academic benchmark puts unverified contracts above 99% ([SCDBench](https://arxiv.org/html/2605.29059v1)). Every decoder, label vendor and LLM "explain this contract" tool stops at that boundary: Etherscan's Code Reader and MCP explain *verified* source only ([Etherscan MCP](https://docs.etherscan.io/build-with-ai/mcp)). Adversaries deliberately work in fresh, unverified code. The incumbents have shown they value contract-behaviour signals by buying them: Chainalysis bought Hexagate (reported ~$60M, unconfirmed), and TRM partnered with Hypernative for pre-transaction enforcement ([Cointelegraph](https://cointelegraph.com/news/chainalysis-acquires-web3-security-firm-hexagate); [TRM](https://www.trmlabs.com/resources/blog/trm-labs-and-hypernative-partner-to-deliver-pre-transaction-enforcement-and-on-chain-security-for-web3)).

**What is missing is evidence that anyone pays for explanations.** Across nine research workstreams, contract-level understanding is paid for only as an embedded feature: wallet transaction scanning (Blockaid), bytecode-level protocol monitoring (Hypernative), token-risk flags (GoPlus) and audits. GoPlus is the one standalone contract-flag API with public numbers. It served about **22M calls a day**, but paid API revenue is roughly **$0.5M cumulative** (RootData estimate), because "most large integrations use the free tier" ([CoinDesk Research](https://www.coindesk.com/research/goplus-security-h1-2026); [RootData](https://www.rootdata.com/Projects/detail/GoPlus%20Security?k=MzgxNw%3D%3D)).

The recommended direction is to become the **reference source for what deployed code is, what it can do, who controls it and when that changes**. The first product would be an evidence file plus change alerts for teams that must justify a decision to admit an asset or counterparty: exchange and custodian listing, lending and curator collateral onboarding, and, later, stablecoin issuers' freeze targeting. These are the places where a regulator, auditor or risk committee demands reasons, not just a score. Listing reviews already check exactly the powers ParaLens extracts: mint, pause, blacklist or freeze, and upgrade. The diligence literature even recommends pinning the bytecode hash because "an upgradeable proxy can replace the contract the venue reviewed" ([Coincub](https://coincub.com/blog/token-listing-due-diligence/)).

ParaLens should **stop** extending the data layer, behavioural detection, cross-chain reconstruction and anything predictive. It should **build labels**, and it should run customer tests with explicit kill criteria before writing more pipeline code. If those tests fail, the honest fallback is to license the classifier and evaluation set to a security or data vendor, or to sell the team to one. That is the outcome small, technically deep crypto-data teams most often reached in 2024–2026 ([The Block on Blocknative](https://www.theblock.co/news/deals/2026-05-19-deloitte-absorbs-blocknative-team-as-crypto-infra-firm-winds-down-apis-and-gas-network-401912); [Lukka/Coinfirm](https://www.newswire.ca/news-releases/lukka-acquires-coinfirm-bringing-audited-data-to-blockchain-analytics-compliance-and-investigations-817925461.html)).

---

## 2. Our technical evolution and current capabilities: strong engineering, unproven accuracy, mostly clones

ParaLens has pivoted three times, and each pivot followed a missing buyer rather than a technical failure. It started as transaction classification from execution structure (internal calls, DELEGATECALL, state changes). It then moved to incentive intelligence for Merkl-style campaigns, which it abandoned because there was no independent market. Next came smart-contract understanding from bytecode, with compliance and real-time use considered along the way. The same pattern runs through the market's failures, analysed in Section 15: technically respected products (Blocknative, Forta, MythX, Code4rena) that lacked a buyer with a recurring, non-discretionary budget.

What exists today (founders' repo, Phase 0, laptop, no archive node) is a credible technical base. It consists of an immutable Parquet fact store fed by HyperSync with traces, and decoders for transfers, approvals and proxy upgrades. It also includes `classify.rules` 0.5.0, which applies exact structural rules over dispatcher selectors and interface matching. Those rules detect EIP-1167 and compact clones, EIP-1967, Safe and EIP-7702 delegation, and follow clones to their implementations. The classifier knows 23 families and 10 capability flags (has_owner, role_access, mint, pause, blocklist, upgrade, flash_loan, permit, self_destruct, deploys_contracts), and it cites bytecode evidence for every finding while never naming people or intent. Around it sit an uncalibrated behavioural drainer check, a daily family feed grouping new deployments by skeleton, a ClickHouse warehouse, a single explanation object served over REST, MCP and x402, and a no-regression evaluation gate. **The gate has zero human labels behind it, so no accuracy claim can be made.**

The first live run (2026-12-12) sets the realistic scale of the opportunity:

| Measure | Ethereum (1 UTC day) | Base (1 hour) |
|---|---|---|
| Transactions / traces | 1.57M / 14.4M | 395K / 7.4M |
| New contracts | 47,909 | 10,506 |
| Source on Sourcify (random 1,000 sample) | ~2.4% | ~42% |
| Unpublished sample size | 976 | 581 |
| Real answer | 183 (154 "data store" blobs, 14 deposit forwarders, 5 escrows) | 474 (321 Zodiac Roles modules, 76 data stores, 60 ERC-20s, 16 ERC-4337 accounts) |
| XEN-style self-made helper clones | 672 | — |
| Bare proxies | 40 | 53 |
| Capabilities only | 22 | — |
| Unexplained | 59 (6%) | 48 (8%) |

*Source: ParaLens first live run, founders' measurements.*

Three readings of this table matter commercially.

**First, most volume is noise to any buyer.** Of the Ethereum unpublished sample, 69% are XEN-style helper clones and another 16% are data blobs. One EIP-7702-delegated account alone deployed 6,597 inert 24,576-byte blobs using 16.3% of the day's gas. The contracts a listing team, wallet or curator would care about are a thin slice of each day's deployments. ParaLens has not yet measured how many of those contracts ever hold value or receive approvals, and that is the population that matters.

**Second, the independent RPC confirmations (297/297 new-family findings, 63/63 has_owner, and earlier 306 confirmed against 2 contradicted) show the structural claims are sound.** They are not labelled precision and recall. They confirm that the code has the shape claimed, not that the answer is the one a buyer needs.

**Third, the two contradictions are the most commercially interesting output of the run.** Both were ERC-20-shaped contracts that do not behave like tokens. One was a homoglyph "USDT" lookalike; the other was one of seven identical contracts that emitted 68,173 fake transfers in a day. That is the signature of address poisoning, whose published detection hint is "fake token transfer events from a contract inconsistent with the token contract" ([CMU CyLab](https://cylab.cmu.edu/news/2026/01/07-blockchain-address-poisoning.html)). The insight that "what the code claims to be differs from what it does" is ParaLens's most distinctive combination. Poisoning protection, however, is already shipped by Trust Wallet across 32 EVM chains and counted at scale by Blockaid ([The Block](https://www.theblock.co/amp/post/392749/trust-wallet-launches-automatic-address-poisoning-protection-prevent-common-attack)), so this is a demonstration, not a market.

The behavioural drainer check flagged five contracts, and none were drainers. All five were legitimate pull-authority contracts: Permit2, Base SpendPermissionManager, EthenaMinting, an adapter and a custodial deposit sweeper. Behaviour-only detection confuses legitimate permission managers with theft, and that is a precision problem incumbents with years of labelled verdicts have already worked through. The Sourcify share should be re-measured. Sourcify grew from 11M to **38.5M verified contracts by mid-2026** without stating why ([Sourcify](https://docs.sourcify.dev/blog/recap-2026-h1/)), and ParaLens's 2.4% figure sits between Etherscan's undated ~1% and its own sampling, so the sources do not fully agree. Bitquery could not be evaluated because billing was unavailable.

---

## 3. Complete market map: five money pools, and contract understanding is a feature inside three of them

Blockchain intelligence spend falls into five evidenced pools, plus two marginal ones. Each pool buys a different unit of knowledge and is delivered in a different form:

| Pool | Unit bought | Representative vendors | Scale evidence | Delivery |
|---|---|---|---|---|
| Government and law enforcement | Attribution, tracing, case support | Chainalysis, TRM | ICE–TRM $94.66M sole source ([Cointelegraph](https://cointelegraph.com/news/chainalysis-sues-us-over-ices-sole-source-contract-with-trm-labs)); IRS-CI up to $34.4M to Chainalysis ([HigherGov](https://www.highergov.com/contract/2023H226C00018/)) | Investigator seats + services |
| Exchange, bank and fintech compliance | Address/entity risk, KYT | Chainalysis, TRM, Elliptic, Merkle Science, Scorechain | KYT median ~$69.5K/yr, n=13 ([Vendr](https://www.vendr.com/marketplace/chainalysis)); Elliptic $30M revenue, 700+ customers ([Cointelegraph](https://cointelegraph.com/news/nasdaq-ventures-deutsche-bank-back-elliptic-in-120m-funding-round)) | Screening API |
| Security: wallets, protocols, custodians | Block/allow verdicts, exploit detection, audits | Blockaid, Hypernative, Hexagate (Chainalysis), GoPlus, CertiK, Dedaub, audit firms | Blockaid $83M raised ([The Block](https://www.theblock.co/post/341601/blockaid-closes-50-million-series-b-machine-learning-security)); Hypernative 350+ orgs claimed ([Hypernative](https://hypernative.io/insights/blog/a-new-look-for-hypernative-built-for-the-age-of-institutional-onchain-finance)); audits $10K–$150K+ ([Sherlock](https://sherlock.xyz/post/smart-contract-audit-pricing-a-market-reference-for-2026)) | Embedded pre-sign API, alerts + auto-action, engagements |
| Institutional market and on-chain data | Normalised tables, metrics, market data | Allium, Kaiko+Amberdata, Coin Metrics, Token Terminal, Dune, Glassnode | Allium 150+ enterprises, $40M Series B ([The Block](https://www.theblock.co/news/deals/2026-06-23-blockchain-data-startup-allium-raises-40m-series-b-as-institutional-interest-in-onchain-analytics-grows-fortune-405776)); Kaiko+Amberdata ~260 institutions ([Kaiko](https://www.kaiko.com/news/kaiko-acquires-amberdata-in-landmark-digital-asset-data-consolidation)) | Datashares, APIs |
| DeFi risk management | Parameter setting, curation | Chaos Labs (exited Aave), LlamaRisk, Gauntlet, Steakhouse, RedStone/Credora | Aave paid $1.6–3M/yr per provider; Chaos said it was loss-making even at $5M ([CoinDesk](https://www.coindesk.com/tech/2026/04/06/aave-loses-key-risk-manager-chaos-labs-amid-contributor-exodus-and-disputes)) | Retainers, curator fees |
| Retail wallet/trader analytics (marginal) | Labels, PnL, smart money | Nansen, Arkham, Bubblemaps, Glassnode | Retail anchored at $49–69/mo ([Nansen](https://docs.nansen.ai/about/credits-and-pricing-guide)) | Subscriptions, credits |
| Agent pay-per-call (marginal) | Per-call data | Nansen, CoinGecko, GoPlus, Arkham via x402 | Agent spend about $5–11K/month across all of x402 ([TRM](https://www.trmlabs.com/trm-tech-blog/whos-actually-paying-measuring-ai-agent-payments-onchain)) | x402/MCP |

Market-size figures are weak. A research house puts "blockchain analysis software" at about **$1.4B in 2026** ([Market Research Intellect](https://www.marketresearchintellect.com/product/blockchain-analysis-software-market/)), and another claims $5.4B. Neither methodology is verifiable, and both sit well above what the vendors disclose. A bottom-up estimate puts the core compliance pool at roughly **$0.3–0.5B a year**: TRM at about $100M ARR, Chainalysis at an estimated $87M–$250M depending on the source, Elliptic at $30M, and a long tail. That estimate comes from the compliance research notes, not from a source. No credible size exists for "contract intelligence". Wherever it appears, it is a line item buried inside security or compliance spend.

Contract understanding appears inside three of the pools: security (as scanning, monitoring and token flags), compliance (as the unscored "unknown contract" problem) and DeFi risk (as collateral onboarding). It is not a pool of its own. That single fact shapes every recommendation below.

---

## 4. Competitor-by-competitor analysis: nobody sells ParaLens's exact object, and several could add it

The table separates **documented** capabilities (from the vendor's own docs or pricing) from **claimed** ones (press and marketing). It also lists what was **not found**, which does not mean the vendor cannot do it.

| Competitor | What it sells (documented) | Contract-level capability | Buyers / scale | Overlap and threat to ParaLens |
|---|---|---|---|---|
| **Dedaub** | Free decompiler; subscription Contract Library + Watchdog; Decompiler API "Contact Sales" ([pricing](https://dedaub.com/pricing/)) | Decompiles every contract "within seconds of its creation"; 100+ static analyses; LLM "Find Similar" over decompiled code; 18 filters incl. "Deployed Last 7d" ([VDL](https://dedaub.com/product/vulnerability-detection-layer)) | No counts or customers published | **Highest technical threat.** Deeper engine (Elipmoc/Shrnkr lineage). Output is vulnerabilities for auditors, not explanations, but one product decision away |
| **Blockaid** | Pre-sign transaction and dApp scanning, embedded in wallets; Risk Exposure API for institutions (May 2026) | Simulation and threat data; agent tooling in private beta ([Blockaid](https://blockaid.io/blog/how-to-build-smarter-safer-onchain-ai-agents-with-blockaid)) | MetaMask default-on, Coinbase Wallet, Uniswap ([The Block](https://www.theblock.co/amp/post/278156/metamask-blockaid-security-alerts)); 500M+ tx/month claimed; pricing private | Owns the signing-time verdict. Its response schema (reasons or no reasons) was not retrieved. Likely buyer of a feed, not a target to displace |
| **Hypernative** | Monitoring + automated response; Transaction Guard at signing | "Operates at the bytecode level" (claim) | 350+ orgs, $100B+ protected (self-reported); $40M Series B ([The Block](https://www.theblock.co/post/357627/crypto-security-startup-hypernative-series-b)) | Owns protocol/custodian real-time monitoring. Moving into wallet-level protection |
| **Hexagate (Chainalysis)** | ML threat detection for chains, protocols, exchanges | Exploit and governance-attack detection | Coinbase, Consensys; acquisition price reported ~$60M, unconfirmed ([Calcalist](https://calcalistech.com/ctechnews/article/skfy4vehye)) | Shows the largest compliance incumbent pays for contract-behaviour signals |
| **GoPlus** | Token/address security API, x402 at $0.10–0.20/call ([x402](https://x402.gopluslabs.io)) | Honeypot, owner privileges, mint/blacklist flags; DeepScan claims <5% FP (internal) | ~15–22M calls/day; small paid revenue | Commoditised flags. Resellers sell its output at $0.002/call ([2s.io](https://2s.io/crypto/token-safety)), which marks the price floor for "verdict" answers |
| **CertiK Skynet** | Token scan, contract screening with risk tags ([CertiK docs](https://docs.skyinsights.certik.com/docs/risk-inspection/contract-screening)) | "Malicious permissions, owner privileges, dangerous code patterns" (claim) | Audits remain main revenue | Overlaps capability flags for tokens |
| **Etherscan** | Explorer, API ($199–399/mo per third parties), MCP | Similar Match and Similar Contracts (Exact/High/Med/Low) against *verified* code, "not foolproof" ([KB](https://kb.etherscan.com/find-similar-contracts)); Code Reader on verified source only | De facto default for humans | Family matching overlaps for verified code; does not explain unverified bytecode |
| **Sourcify** | Open verified-contract DB, daily Parquet export | Roadmap: "vulnerability and pattern detection" on open data ([Sourcify](https://docs.sourcify.dev/blog/recap-2026-h1/)) | 38.5M verified (mid-2026) | Could commoditise family detection **for verified code** only |
| **Chainalysis** | Reactor, KYT, Address Screening, Hexagate, Alterya | No public documentation of bytecode classification, proxy resolution or fork-label inheritance | Revenue estimates conflict, $87M–$420M ([Sacra](https://sacra.com/research/chainalysis); [Latka](https://www.getlatka.com/companies/chainalysis.com)) | Not a competitor on the contract axis; a possible customer or acquirer |
| **TRM Labs** | Screening (155+ risk settings), investigations, DeFi pool due diligence | Risk scores for smart-contract addresses based on counterparties ([TRM DeFi](https://trmlabs.com/defi)); lifecycle labels for contract creation | ~$100M ARR (CEO claim) ([Fortune](https://fortune.com/2026/09/09/trmlabs-valuation/)) | Same as Chainalysis |
| **Elliptic** | Holistic screening through DEX/bridges; stablecoin issuer due diligence | Issuer DD is cluster and flow analysis; no contract-function checks mentioned ([Elliptic](https://www.elliptic.co/media-center/elliptic-sets-industry-milestone-with-the-first-stablecoin-risk-management-suite)) | $30M revenue, 4 G-SIB backers | Possible partner for issuer/asset DD |
| **Allium** | Normalised 130+ chain data; `decoded.contracts` with proxy implementations; 750M+ labels | ABI-based decoding, "will not be 100%" | 150+ enterprises (Visa, Stripe, Circle) | Has capital ($40M) and a contracts table. Could add bytecode classification and erase ParaLens's lead outside evaluation quality |
| **Nansen** | Labels (500M+ claimed), smart money, PnL, AI trading (Jan 2026), x402 | None documented for unverified contracts | API $999/mo; Agent answers $1–4/call | Different axis (who and what wallets do). Pivoted to execution ([The Block](https://www.theblock.co/post/386116/nansen-rolls-out-integrated-ai-trading-solana-base)) |
| **Arkham** | Entity attribution, verified vs ~80% predicted labels, API from $100/mo, x402 | An endpoint `/intelligence/contract/{chain}/{address}` exists; **schema not read** ([Arkham docs](https://arkm.com/llms-full.txt)) | Hedge funds, compliance, government (commentary) | Unknown contract depth. Must be checked before claiming a gap |
| **Forta** | Firewall (pre-execution screening for rollups) | Blocks drainers, fake-token deployments, poisoning by behaviour ([Forta](https://forta.org/blog/forta-firewall-expands-scam-coverage-with-address-poisoning)) | 700M+ tx screened (self-reported); FORT down ~77% | Overlaps fresh-contract threat detection |
| **BlockSec Phalcon** | Monitoring + block, $1.2K–7.1K/mo (Apr 2024 price, later reported invite-only) ([BlockSec](https://blocksec.com/blog/ten-most-frequently-asked-questions-about-phalcon-block)) | Tied to Esim bytecode-similarity research group | Not found | Could replicate skeleton families |
| **Webacy, Token Sniffer, Honeypot.is, Tatum** | Token risk scoring APIs | Flags and simulations | Pricing mostly unpublished | Commodity layer |

Two observations follow. **No public documentation shows any vendor selling evidence-backed classification of all new unverified deployments with a published error rate.** That is the gap. But Dedaub, Allium, Blockaid and Arkham each hold some of the pieces: the engine, the distribution, or an unexplored endpoint. The gap could close through one product decision, so ParaLens's lead would have to rest on measured accuracy and on being embedded in a workflow, not on having the idea first. Tenderly, De.Fi, Web3 Antivirus, Cyvers and Halborn were not researched (see Section 20).

---

## 5. Compliance and security market analysis: the biggest budgets buy names, which ParaLens refuses to sell

### Compliance pays for attribution and tracing; contract code is not in the procurement language

Government and compliance buyers dominate disclosed spend. None of the procurement scopes found (ICE, IRS-CI, FBI, HMRC, City of London Police) mentions smart-contract or bytecode analysis. They buy tracing, attribution, case management and, increasingly, AI scam triage ([The Block](https://www.theblock.co/post/413066/chainalysis-accuses-ice-of-unfairly-steering-95-million-blockchain-contract-to-trm-labs)). Investigator job postings require "Chainalysis Reactor Certification" ([Built In](https://builtin.com/job/data/research-analyst-cyber-threats/373833)), which locks buyers in through certification. Federal buying is sole-source-heavy and litigated between incumbents; Chainalysis protested the ICE award to TRM, and the outcome was not found. **A Phase 0 newcomer that refuses to name entities cannot enter this channel**, except as a data supplier to an incumbent.

The incumbents' documented weakness is false negatives and coverage lag, not mislabelling. USENIX Security 2025 found Chainalysis had under 0.5% false positives but accuracy ranging from **24.5% to 94.9%** across three seized services ([USENIX](https://www.usenix.org/conference/usenixsecurity25/presentation/lubbertsen)). In *Sterlingov*, both Reactor witnesses conceded no peer review and no known error rate, though the court admitted the testimony on corroboration ([CourtListener](https://storage.courtlistener.com/recap/gov.uscourts.dcd.232431/gov.uscourts.dcd.232431.259.0_1.pdf)). A product whose findings state their basis and publish error rates speaks directly to that critique. ParaLens **cannot make that claim until it has labels**: its evidence advantage is currently a format, not a measured fact.

Contract understanding would change some compliance decisions, but fewer than the founders might hope. Large-hack laundering mostly runs through already-labelled rails. About 72% of Bybit's converted funds went through THORChain ([Cointelegraph](https://cointelegraph.com/news/thorchain-crossroads-decentralized-collides-illicit-activity)), and 2025–26 exploiters kept depositing into the *original* Tornado Cash after its delisting ([Decrypt](https://decrypt.co/381450?amp=1)). No 2025–26 case was found of an unlabelled Tornado fork used to launder funds. The bottleneck in hack response is speed and cross-chain tracing, not code semantics. Chainalysis's own June 2026 research on **$36.7M** stolen from unverified contracts frames the issue as protocol security, not compliance screening ([Cointelegraph](https://cointelegraph.com/news/ai-powered-attackers-stole-367m-from-unverified-defi-contracts-chainalysis)).

Regulation creates three contract-shaped hooks, all **inferred from rule text rather than stated buyer demand**:

- **GENIUS Act NPRM.** It requires stablecoin issuers to be able to block, freeze and reject transactions in **secondary markets** ([DLA Piper](https://www.dlapiper.com/en/insights/publications/2026/04/treasury-proposes-aml-cft-and-sanctions-compliance-rules-for-stablecoin-issuers-under-the-genius-act)). Freezing a pool or router instead of an attacker's address would freeze innocent users' funds, so the issuer needs to know what the target contract is. The final rule's status was not found.
- **FATF's July 2026 DeFi report.** It puts arrangements under R.15 where someone holds "control or sufficient influence" ([FATF](https://www.fatf-gafi.org/en/publications/Virtualassets/targeted-report-decentralised-finance-2026.html)). Owner, upgrade, pause and blocklist powers are evidence of exactly that control.
- **Tornado Cash delisting.** It turned mixers from a hard sanctions block into a risk-based call ([Steptoe](https://www.steptoe.com/en/news-publications/international-compliance-blog/treasury-department-delists-tornado-cash-following-the-fifth-circuits-decision.html)).

None of these hooks has yet produced an observed purchase of contract analysis.

### Security pays for verdicts, consolidates fast and punishes consumer models

Security is where contract understanding is actually paid for, but as a verdict. Blockaid's alerts are on by default in MetaMask. Coinbase Wallet reported about 800K malicious dApp connections blocked in five months ([The Block](https://theblock.co/post/282230/coinbase-wallet-blockaid-75-million-usd)). Every surviving model is B2B. Harpie shut down in March 2025 saying it could not build "a sustainable business" around theft prevention ([crypto.news](https://crypto.news/coinbase-backed-crypto-firewall-harpie-shuts-down-over-business-model-struggles/)). Wallet Guard was folded into MetaMask. Phantom bought Blowfish and shut it off for other customers ([Phantom](https://phantom.com/learn/blog/phantom-acquires-blowfish)). OpenZeppelin retired hosted Defender because open source "will outpace any hosted SaaS alternative" ([OpenZeppelin](https://www.openzeppelin.com/news/doubling-down-on-open-source-and-phasing-out-defender)). Code4rena wound down in May 2026 ([The Block](https://www.theblock.co/news/regulation/2026-05-13-immufefi-absorb-code4rena-bug-bounty-customers-shutdown-decision-401179)).

The loss pool that motivates consumer security is shrinking. Scam Sniffer counted **$83.85M** in 2025 drainer phishing losses, down 83% ([Scam Sniffer](https://drops.scamsniffer.io/scam-sniffer-2025-crypto-phishing-losses-fall-83-to-84-million/)). That decline is consistent with, but does not prove, the effect of default-on scanning.

The security segment still has a documented blind spot that bytecode reasoning addresses. A preprint reported **4,224 contracts that show benign simulation previews and then reroute funds**, with about 5,742 victims ([CryptoSlate](https://cryptoslate.com/researchers-just-uncovered-4200-malicious-smart-contracts-that-successfully-tricked-5700-victims-into-signing-away-their-crypto/)). Inferno Drainer uses single-use contracts to evade lists ([Check Point](https://research.checkpoint.com/2025/inferno-drainer-reloaded-deep-dive-into-the-return-of-the-most-sophisticated-crypto-drainer/)), and Pink Drainer deploys new phishing contracts daily "at a rate that outpaces" blacklist updates ([BlockSec](https://blocksec.com/blog/how-phishing-websites-bypass-wallet-security-alerts-strategies-unveiled)). The buyer for that signal is a security vendor or wallet, already served by Blockaid. ParaLens would be a supplier into that slot, not a rival for it. Its drainer check went 0 for 5, so it has not yet shown it can supply it.

---

## 6. Smart contract and bytecode intelligence market analysis: commoditised parts, uncommoditised whole

Almost every individual capability in `classify.rules` is published, open source or sold cheaply:

- **Decompilation.** Shrnkr reports up to 99.7% on Elipmoc's dataset, and Heimdall-rs is MIT-licensed ([Shrnkr](https://arxiv.org/html/2409.11157v2); [Heimdall](https://github.com/jon-becker/heimdall-rs)).
- **Function-signature recovery.** SigRec reports 98.7% accuracy at 0.074 s per function ([arXiv](https://arxiv.org/pdf/2305.07067)).
- **Upgradeable-proxy detection.** It ran across **60M contracts at 96.26% precision** ([NDSS 2024](https://www.ndss-symposium.org/wp-content/uploads/2024-992-paper.pdf)).
- **Bytecode similarity.** Esim reaches 96.3% AUC over 2.68M contracts ([arXiv](https://arxiv.org/html/2511.12971v1)).
- **Token capability flags.** GoPlus, CertiK and Webacy sell them for cents.

None of these is defensible as a feature, and ParaLens should benchmark against them (for example, selector extraction against SigRec and WhatsABI, proxy detection against the NDSS detector) before calling anything "evidence-grade".

What is *not* commoditised, as far as public evidence shows, is the combination. That means covering every deployment rather than only tokens or verified code, grouping by skeleton with implementations followed, tying each claim to bytecode or transaction evidence, and attaching a published precision number guarded by a regression gate. Token-risk APIs return booleans without evidence trails or published accuracy. Academic phishing detectors report about 90% on curated sets ([ScamDetect](https://arxiv.org/html/2508.07094v2)), not on a live daily stream with real base rates.

The commercial evidence for bytecode intelligence is the weak point. The paying categories are audits ($10K–$150K+ per engagement), protocol monitoring (quote-only; Phalcon's last public range was $1.2K–7.1K/month), and wallet security (Blockaid). Dedaub's continuous decompilation has existed for years and sells subscriptions, but no customer counts or revenue were found. Hosted analysis tooling keeps failing: MythX reportedly shut down in March 2026 (third-party report, unconfirmed by Consensys), Defender was sunset, and Manticore is no longer maintained ([Trail of Bits](https://trailofbits.com/tools/manticore/)).

Two forces will raise demand for fast triage of new contracts. Anthropic's SCONE-bench found agents produced exploits for 207 of 405 historically exploited contracts, with simulated exploit revenue doubling roughly every 1.3 months ([Anthropic](https://red.anthropic.com/2025/smart-contracts/)). Chainalysis also reports attackers using decompilers and AI on unverified bytecode. Faster attackers raise demand for fast answers to "what is this new contract" on the defensive side. That demand is likely to flow to whoever owns the response action (Hypernative, Hexagate, Forta), not to a standalone explainer.

"Verified source" is itself an attack surface. Malicious source has been matched to bytecode on Etherscan, Sourcify and Blockscout, and Etherscan responded by whitelisting similar-match upgrades ([arXiv](https://arxiv.org/html/2307.00549v1)). Evidence taken from the deployed bytecode is therefore a real trust argument against source-matching approaches, but it is a selling point, not a market.

---

## 7. Data and indexing infrastructure analysis: owning the data layer is duplication, not a moat

Raw EVM data (blocks, transactions, logs and, increasingly, traces) is a commodity:

- **Google BigQuery** charges only query cost for full EVM history including call traces ([Google Cloud](https://docs.cloud.google.com/blockchain-analytics/docs/overview?authuser=2)).
- **AWS** publishes date-partitioned Parquet that needs no account ([AWS](https://registry.opendata.aws/aws-public-blockchain/)).
- **HyperSync** costs $70–480/month across 82+ chains, with traces as a priced-on-request add-on for Ethereum and Base ([Envio](https://envio.dev/pricing/hypersync)).
- **Alchemy** cut its `debug_trace*` costs by about 3x ([Alchemy](https://www.alchemy.com/blog/debug-trace-now-3x-cheaper)).

Only historical state and per-transaction state diffs still require archive RPC or a node. A Reth Ethereum archive is about **2.3–2.8 TB**. Base archive needs **4.1 TB+ and 128 GB RAM** ([reth.rs](https://reth.rs/run/system-requirements)). Hardware runs about €259/month at Hetzner against $2,774/month for a managed Chainstack archive ([Chainstack](https://chainstack.com/ethereum-node-hardware-requirements-and-cost/)); that roughly tenfold markup is what the market charges for operations work.

From ParaLens's own volumes, Base generates roughly **12x Ethereum's traces per year** (about 65B against 5.3B). At an assumed 50–150 bytes per compressed trace row (no source; ParaLens should measure its own files), that is about **3.2–9.7 TB per chain-year for Base** against 0.27–0.8 TB for Ethereum. This is an estimate from the data-infrastructure notes. It means keeping full Base traces would outgrow a laptop or single box within months.

The consolidation record is unambiguous:

- Flipside sold its data business to SonarX without IP.
- Parsec and DappRadar shut down, DappRadar citing "financial unsustainability" ([Cointelegraph](https://cointelegraph.com/news/dappradar-shut-down-financial-unsustainability)).
- Blocknative wound down.
- Subsquid was sold to Rezolve Ai.
- Token Terminal is absorbing Artemis's data business ([Cointelegraph](https://cointelegraph.com/news/token-terminal-acquire-artemis-crypto-data-business)).
- Dune cut 25% of staff to go "all-in on AI and institutions" ([Decrypt](https://decrypt.co/367949?amp=1)).

Where money flowed in 2026 was normalised, cross-chain, institutional data (Allium across 130+ chains), with consolidators buying customer books. ParaLens covers two chains. **Its extraction layer is justified only as a thin, reproducible cache supporting evidence and replay.** The repo's own ADR 0004 ("no hardware before Gate 1") already encodes this lesson.

The one data asset that might become distinctive is **contract code history**: which implementation sat behind an address at a given block, and when it changed. No vendor found sells this as a headline product. Allium exposes current proxy implementations only. This matters because the strongest buyer use case (Section 11) is detecting that a reviewed contract has changed.

---

## 8. Actual customer problems and purchasing behaviour: the problem exists everywhere, the purchase exists almost nowhere

Using the four evidence levels the founders specified ((A) the problem exists, (B) it is recognised, (C) it is actively paid for, (D) the buyer would pay *ParaLens*), the segments sort as follows:

| Segment | Contract-level problem | A | B | C | D (would pay us) | Notes |
|---|---|---|---|---|---|---|
| Law enforcement / government | Unknown contracts in a trace | Yes | Weak | No (pay for attribution) | No evidence; blocked by ADR 0002 | Seats + services; certification lock-in |
| VASP/bank AML compliance | Unscored contract counterparties | Yes | Partial (TRM scores contracts by counterparties) | Indirectly, inside KYT (~$69.5K median) | No evidence | Must map to their risk taxonomy (sanctions, mixer, scam) |
| Exchange listing / asset onboarding | Mint/pause/blacklist/upgrade powers; post-review upgrades | Yes | **Yes, mandated** (NYDFS coin reviews ([NYDFS](https://www.dfs.ny.gov/industry_guidance/industry_letters/il20231115_listing_virtual_currencies)); Coinbase review covers "contract code, design and operational risks") | In-house staff; **no vendor named** | Unproven; strongest candidate | Bancor rejects upgradeable tokens outright ([Bancor](https://docs.bancor.network/about-bancor-network/resources-for-daos/token-whitelisting-requirements)) |
| Custodians | Token functions that "blacklist… or confiscate funds" ([Coinbase](https://www.coinbase.com/blog/token-custody-risks-defining-security-in-the-crypto-world)) | Yes | Yes | Unknown (not researched) | Unknown | Anchorage, BitGo, Fireblocks not checked |
| Wallets | Unknown counterparty at signing | Yes | Yes | **Yes (Blockaid, Blowfish)** | Weak: served or in-sourced | Large wallets buy or acquire |
| Agent platforms | Unknown token/contract before execution | Yes | Yes | Yes, B2B (Blockaid in MetaMask Agent Wallet ([The Block](https://theblock.co/post/403865/metamask-debuts-agent-wallet-giving-ai-bots-self-custody-access-ethereum)), Bankr) | Weak | Per-call agent spend is tiny |
| Protocols (security) | Exploit staging, governance attacks | Yes | Yes | Yes (Hypernative, audits) | Weak; crowded | Monitoring tooling sold alone keeps failing |
| Lending protocols / curators | Collateral onboarding; hidden dependencies; oracle design | Yes ($285M Stream exposure) | **Yes** (arXiv, post-mortems) | Yes for people (risk retainers $1.6–3M), not tools | Unproven | Curators are conflicted; DAO budgets contested |
| Stablecoin issuers | Freeze targeting; secondary-market blocks | Yes | Partial (NPRM) | Yes for tracing (Tether T3 with TRM froze $450M+ ([Cointelegraph](https://cointelegraph.com/news/tethers-t3-crime-unit-frozen-450m-in-suspected-illicit-crypto))) | Inferred only | Circle's analytics vendors not found |
| Security and data vendors (B2B supply) | Unknown contracts in their own products | Yes | Yes (they acquire Hexagate, Transpose, Blowfish) | Yes, via M&A | Unproven; plausible | Sales cycle and build-vs-buy risk |
| Funds, quants, market makers | Protocol/contract risk for DeFi exposure | Partial | Weak | Market data, yes; contract data, **not evidenced** | No evidence | 67% of crypto-exposed hedge funds use derivatives ([AIMA](https://www.aima.org/article/press-release-crypto-friendly-regulatory-changes-accelerate-institutional-investment.html)) |
| Retail traders | Is this token safe | Yes | Yes | Free tiers | No | GoPlus App revenue fell 86% in H2 2025 |
| Insurers, investigators | Evidence for claims and cases | Likely | Unknown | Not researched | Unknown | Research gap |

The table has a recurring shape. **The problem exists and is recognised almost everywhere, active spending exists only where it buys a decision (sign, pause, list, freeze), and there is no direct evidence anywhere of level D.** The closest thing to a D signal is structural, not observed. Listing teams run a recurring, regulator-mandated review of exactly the capabilities ParaLens extracts, and no vendor is named as the tool they use. That is either an opening or a sign that in-house review is good enough. Only interviews can tell which.

---

## 9. Commercial evaluation of every technical capability: substrate is cheap, the combined answer is the only candidate product

The founders' twelve evaluation questions were not included in the brief, so this section uses twelve questions that cover the same ground: decision changed, decision owner, how it is done today, who sells it, whether it is commoditised, ParaLens's edge, problem evidence, spending evidence, evidence of willingness to pay ParaLens, feasibility now, defensibility, and verdict.

| Question | Transaction execution understanding | Contract classification | Bytecode understanding | Contract relationship intelligence |
|---|---|---|---|---|
| 1. Decision it changes | Investigate/explain a transaction; spot hidden DELEGATECALL | List, allow/warn, label | Whether to trust unverified code | Re-review after upgrade; exposure when a skeleton is exploited |
| 2. Decision owner | Investigators, incident responders | Listing teams, wallet security, label vendors | Researchers, auditors | Security teams, curators, listing teams |
| 3. Done today by | Phalcon/Tenderly explorers, analysts | In-house review, GoPlus flags, labels | Dedaub, Heimdall, Etherscan Similar | Etherscan Similar, Dedaub Find Similar, manual |
| 4. Who sells it | BlockSec, Tenderly; embedded in Hypernative | GoPlus, Blockaid, CertiK, Webacy | Dedaub (subscription) | Dedaub; academic (Esim) |
| 5. Commoditised? | Largely | Flags yes; families no | Components yes | Partially |
| 6. ParaLens edge | Trace facts inside one evidence object | Families + capabilities + evidence on all deployments | Clone/proxy following with cited offsets | Daily skeleton feed resolved to implementations |
| 7. Problem evidence | Bybit delegatecall to 3-day-old contract | Coinbase/NYDFS review powers; Bancor rule | $36.7M stolen from unverified contracts | Balancer: 27 forks, no full loss list |
| 8. Spending evidence | Inside security suites | GoPlus ~$0.5M paid (est.); Blockaid funded | Dedaub subscriptions (no figures) | None found |
| 9. Would pay ParaLens | No evidence | No evidence | No evidence | No evidence |
| 10. Feasible now | Yes (HyperSync traces) | Yes, accuracy unmeasured | Yes | Yes for Ethereum/Base |
| 11. Defensible | Low | Medium, if labelled and calibrated | Low alone | Medium |
| 12. Verdict | Retain as substrate | Core; sell inside a decision | Retain as substrate | Investigate as feature |

| Question | State-change understanding | Real-time monitoring | Cross-chain reconstruction | Combined intelligence |
|---|---|---|---|---|
| 1. Decision it changes | Confirm what a tx did to roles, implementations, balances | Pause, freeze, re-review | Trace funds across bridges | "What is this, what can it do, who controls it, what did it do" |
| 2. Decision owner | Risk teams, investigators | Protocols, curators, custodians | Compliance, LE, issuers | Listing/onboarding, vendors, agents |
| 3. Done today by | Archive RPC, simulation | Hypernative, Hexagate, Forta | TRM, Elliptic, Chainalysis, Range; Allium/Dune bridge tables | Analysts by hand |
| 4. Who sells it | Alchemy/QuickNode (raw) | Hypernative, Chainalysis | TRM, Elliptic, Range | No one found as a product |
| 5. Commoditised? | Raw yes; interpretation no | Crowded; hosted tooling sunset | Crowded in forensics | No |
| 6. ParaLens edge | Upgrades and admin changes as decoded facts | Capability-change alerts rather than exploit alerts | Confidence per hop fits ADR 0002 | Evidence + regression gate |
| 7. Problem evidence | "Pin bytecode hash; proxy can replace reviewed contract" | Stream, Kelp, Balancer | Official Orbiter API silently dropped 93% of records ([arXiv](https://arxiv.org/pdf/2609.18158)) | Etherscan MCP example "summarize what a verified contract does" |
| 8. Spending evidence | Inside RPC spend | Strong (350+ orgs claimed by Hypernative) | Strong (compliance) | None |
| 9. Would pay ParaLens | No evidence | No evidence | No evidence | No evidence |
| 10. Feasible now | Partial: current state yes, history needs archive | Partial: tip follower, no alert product | No: two chains | Yes, but unlabelled |
| 11. Defensible | Low | Low against incumbents | Low | Medium–high if calibrated |
| 12. Verdict | Retain narrowly (upgrades, roles, config) | Only as change alerts tied to onboarding | Stop | The product, if sold inside a decision |

Row 9 is uniform across all eight capabilities, and that is the single most important result of this section. **The engineering has run ahead of any evidence of purchase, for every capability.**

The capabilities still differ in kind:

- **Substrate**: execution understanding, bytecode understanding and state decoding are necessary inputs, valuable only as evidence behind an answer.
- **Product candidates**: combined intelligence is the only candidate product. Classification and relationship intelligence are what it is made of.
- **Commercial dead ends for ParaLens**: real-time monitoring sold alone and cross-chain reconstruction. Incumbents own the buyer in both, and the failure record (Defender, Forta's token, the forensics incumbents' head start) is long.

---

## 10. Deep blockchain understanding vs conventional market analytics: it explains far better, discovers sometimes, predicts rarely

The four capabilities need to be judged separately, because the evidence differs sharply between them.

| Capability | Evidence | Lead time | Verdict |
|---|---|---|---|
| **Explain better (E)** | Strong in every crisis studied (Terra, stETH/Celsius, FTX, SVB, Stream) | After the fact | **Supported**: the core value |
| **Discover earlier (D)** | Structural fragility visible weeks to months ahead (Celsius stETH, Stream backing gap); exploit staging minutes ahead | Minutes (exploits) to months (structure) | **Supported for structure and exploit staging**; precision unknown |
| **Predict an event (P)** | Exploit staging learnable (hundreds of labelled incidents); crises too few (~5–10 positives) | — | **Weak**, except exploit pre-detection |
| **Predict financial consequences (F)** | Small, decaying, regime-specific effects | Hours | **Weakest** |

**Explain better** is where deep understanding clearly beats conventional analytics. Nansen reconstructed the Terra depeg from Curve, Anchor and Wormhole flows and found no single attacker ([Nansen](https://nansen.ai/research/on-chain-forensics-demystifying-terrausd-de-peg)). It traced Alameda's mid-2022 transfer of about 163M FTT to FTX wallets ([Nansen](https://nansen.ai/post/blockchain-analysis-the-collapse-of-alameda-and-ftx)). The value is real, but it arrives after the fact and is often given away free as research.

**Discover earlier** holds in two forms. The first is **structural fragility**. Pseudonymous analyst "Cbb0fe" flagged xUSD's roughly $170M of backing against $530M borrowed about a week before Stream collapsed ([rekt.news](https://rekt.news/loop-contagion)). Arkham flagged Egorov's CRV loans the day before their June 2024 liquidation ([The Block](https://www.theblock.co/post/299864/curve-founder-loan-positions-liquidation-risk)). The second is **attack staging**. Adversarial contracts precede attacks by a median of **4m51s** (from a search summary attributing the figure to an ACM study, which should be checked) ([ACM](https://dl.acm.org/doi/pdf/10.1145/3691620.3695526)), and LookAhead self-reports detecting 92.8% of adversarial contracts before the attack ([arXiv](https://arxiv.org/html/2401.07261v5)). Minutes of lead time are only useful to someone holding a pause key, which is why the money goes to Hypernative-style protocol security. Hypernative's own blog describes a case where detection without hard controls did not prevent the loss ([Hypernative](https://hypernative.io/blog/how-three-compounding-failures-let-an-attacker-mint-1-2b-in-bridged-tokens)).

**Predict events** fails because the triggers are mostly off-chain. FTX was triggered by a leaked balance sheet ([Blockworks](https://blockworks.co/news/ftx-meltdown-timeline)), USDC's depeg by a bank failure ([Federal Reserve](https://www.federalreserve.gov/econres/notes/feds-notes/in-the-shadow-of-bank-run-lessons-from-the-silicon-valley-bank-failure-and-its-impact-on-stablecoins-20251217.html)), October 10 by a presidential post, and Stream by an off-chain fund manager's loss. On-chain state determines the **amplification and contagion path** of a shock, not usually its origin. Structural warnings can also be "true but early": the CRV loan structure was visible for roughly a year before it broke.

**Predict financial consequences** has the weakest support. Of 141 Bitcoin return predictors, only 4 consistently beat a random walk out of sample, and those were mostly technical rather than on-chain ([Sanhueza 2026](https://doctorados.udp.cl/cms/wp-content/uploads/2026/06/Tesis_Doctoral_Aliro_Sanhueza.pdf)). Even CEX order flow gives an out-of-sample R² of about 0.66% ([EFMA 2025](https://www.efmaefm.org/0EFMAMEETINGS/EFMA%20ANNUAL%20MEETINGS/2025-Greece/papers/OrderFlowpaper.pdf)). Stock-to-flow and Metcalfe fail out of sample ([JRFM](https://www.mdpi.com/1911-8074/17/10/443)). Tether-mint effects fade within about 60 minutes ([Griffin & Shams](https://onlinelibrary.wiley.com/doi/10.1111/jofi.12903)). The "informed" Hyperliquid whale that shorted ahead of October 10 was later reported net down about $128M ([crypto.news](https://crypto.news/trader-linked-to-whale-now-down-128-million-after-eth-wipeout/)), so even striking on-chain positioning is not reliably informed.

The defensible claim is "we show the structure a shock will travel through, with evidence", not "we predict prices". No study has backtested a structural dependency index against DeFi crises out of sample. That gap could become a research contribution, but it is not a product.

---

## 11. Opportunities from combining capabilities: "claims versus does" and "reviewed versus now" are the valuable joins

Individually commoditised capabilities become distinctive when they are joined, but only some joins map onto a buyer's decision.

**Interface claims versus observed behaviour (bytecode + decoded events).** A contract presents as an ERC-20, but its transfer events do not match its code or state. The two contradicted findings in the live run, a homoglyph USDT and seven fake-transfer emitters, were exactly this. This join addresses address poisoning, which reached 3.4M attempts in January 2026 by Blockaid's count (secondary report) and caused a reported $50M single loss in December 2025 ([Cointelegraph](https://cointelegraph.com/news/crypto-phishing-losses-fell-83-percent-2025-wallet-drainers)). The buyer slot (wallets) is served, so this join belongs in a data feed, not a product.

**Reviewed versus now (capabilities + proxy-upgrade decoding + code history).** A token listed or onboarded as collateral silently gains a mint path, a blocklist or a new implementation. Diligence practice explicitly warns about this ([Coincub](https://coincub.com/blog/token-listing-due-diligence/)). Hypernative's Morpho monitoring lists oracle misconfiguration, health factor and depegs, but the sources found do not list upgrade or admin-change checks ([Hypernative/Morpho](https://www.hypernative.io/blog/morpho-integrates-hypernative-to-secure-onchain-lending-for-professional-investors)). This is the most commercially aligned join, because it ties a recurring alert to a decision a named role already owns.

**Control mapping (capabilities + current state).** This means mapping who holds each power: owner, admin, multisig threshold, timelock, guardian. It answers the listing checklist's "admin-key holder, multisig threshold and timelock" items. It also answers FATF's "control or sufficient influence" test and the GENIUS freeze-targeting question (is this address an EOA, a pool, a router or a clone?). It needs current-state RPC reads, not an archive node, so it fits Phase 0.

**Code lineage (skeleton families + exploit events).** When a vulnerability is disclosed, this join lists every deployment that shares the vulnerable skeleton, across forks and chains. Balancer's post-mortem says it "cannot speak to" the 27 forks ([Bankless](https://www.bankless.com/read/unpacking-the-balancer-v2-exploit-fallout.md)), and BlockSec showed the bug "propagated across chains" through shared code ([BlockSec](https://blocksec.com/blog/balancer-v2-incident-a-rounding-inconsistency-breaks-the-invariant-and-propagates-across-chains)). Dedaub's "Find Similar" and Etherscan's similarity search overlap with this. The demand is episodic, so it is best as a feature of the first two joins.

**Configuration edges (bytecode + protocol state + dependency graph).** Some of the most damaging hidden facts in 2025–26 were contract configuration, not flows. xUSD was priced at a **hardcoded $1** in lending markets, so liquidations never fired ([Pharos](https://pharos.watch/learn/case-studies/stream-elixir-contagion-2025/)). rsETH's bridge ran a **1-of-1 DVN** ([Galaxy](https://www.galaxy.com/insights/research/kelpdao-layerzero-exploit-defi)). Both facts can be read from deployed code and state. This is where the "economic dependency" idea and ParaLens's actual skills meet, so it is the narrow slice of the Economic Intelligence direction worth keeping (Section 14).

**Combinations to avoid.** Behavioural + capital flow + wallet clustering is Nansen and Arkham territory. Execution understanding + market data + prediction rests on the weakest evidence in this report.

---

## 12. Unsolved and underserved problems: six real gaps, two of them a fit

### 12.1 Fresh, unverified counterparty contracts at the moment of decision

| Field | Assessment |
|---|---|
| Problem | A new, unverified contract must be judged before anyone has labelled it |
| Customer | Wallet/security vendors, exchange withdrawal teams, custodians |
| Existing solutions | Blockaid, Hypernative Transaction Guard, Forta Firewall, GoPlus, label vendors |
| Why insufficient | Blocklists lag CREATE2/single-use contracts; simulation can be evaded (4,224 contracts) |
| Gap type | Coverage and latency |
| Why incumbents haven't closed it | They partly have: Blockaid's internals are not public. Simulation evasion suggests a residual gap |
| Evidence customers feel it | Strong (Scam Sniffer, Check Point, BlockSec) |
| Evidence they'd pay | Strong for verdicts from incumbents; none for ParaLens |
| Can ParaLens solve it | Partially. Classifies structure; drainer check 0/5; no labels |
| Difficulty / opportunity | High difficulty, crowded; **supplier opportunity only** |

### 12.2 Asset onboarding and post-review change detection

| Field | Assessment |
|---|---|
| Problem | Listing and collateral teams must document mint/pause/blacklist/upgrade powers and controllers, then notice when they change |
| Customer | Mid-tier exchanges, custodians, lending listing processes, vault curators, RWA/stablecoin due-diligence teams |
| Existing solutions | In-house engineers; Etherscan; audits; GoPlus flags; risk retainers (LlamaRisk scope doesn't list token-capability review) |
| Why insufficient | Manual, unverified-code-blind, no continuous change detection; proxies can swap code after review |
| Gap type | Workflow and evidence |
| Why incumbents haven't closed it | Small, unglamorous segment; incumbents sell entity risk or exploit alerts, not asset dossiers (inference) |
| Evidence customers feel it | Moderate: NYDFS mandate, Coinbase guide, Bancor rule, Aave adding bridge-risk review after Kelp (secondary source) |
| Evidence they'd pay | **None direct**: the work is done in-house, so spend is on staff |
| Can ParaLens solve it | Yes for capabilities and proxies now; controllers and config need current-state reads |
| Difficulty / opportunity | Moderate difficulty; **best-fit opportunity** |

### 12.3 Code-lineage exposure after a vulnerability disclosure

| Field | Assessment |
|---|---|
| Problem | Which deployments share a newly exploited skeleton? |
| Customer | Security responders, affected forks, curators, chains |
| Existing solutions | Dedaub Find Similar, Etherscan Similar Contracts, BlockSec analyses, manual |
| Why insufficient | No complete Balancer fork loss list was published |
| Gap type | Completeness and speed |
| Why incumbents haven't closed it | Episodic demand; no recurring buyer |
| Evidence customers feel it | Moderate (Balancer, Berachain halt) |
| Evidence they'd pay | None |
| Can ParaLens solve it | Yes; the family feed already groups by skeleton |
| Difficulty / opportunity | Low difficulty; **feature, not business** |

### 12.4 Cross-protocol rehypothecation and dependency mapping

| Field | Assessment |
|---|---|
| Problem | Collateral token, then its backing, then where the backing is looped, then which vaults hold claims |
| Customer | Allocators (Sky/Spark-type), curators, lending listing teams, rating firms |
| Existing solutions | Per-protocol risk providers; Credora ratings per vault ([RedStone](https://blog.redstone.finance/2025/11/06/redstone-brings-credora-to-market-following-acquisition-introducing-defi-risk-ratings-to-morpho-and-spark/)); volunteer analysts |
| Why insufficient | The Stream map took about 4 days, was built by volunteers (YAM) and excluded indirect exposure ([Cointelegraph](https://cointelegraph.com/news/defi-sleuths-trace-284m-stream-finance-exposure)) |
| Gap type | Ownership: no single protocol owns cross-protocol recursion |
| Why incumbents haven't closed it | Paid per protocol; DAO budgets shrinking; curators conflicted |
| Evidence customers feel it | **Strong**: academics call for a "rehypothecation map" ([arXiv](https://arxiv.org/html/2512.11976)); Morpho's co-founder says the on-chain data "doesn't always make it easy to interpret" ([X](https://x.com/MerlinEgalite/status/1988976734872678674)) |
| Evidence they'd pay | Weak: Compound's Gauntlet fee proposed down ~80%; Chaos loss-making at Aave |
| Can ParaLens solve it | Not in Phase 0: needs protocol semantics, positions and oracle state across many protocols and chains |
| Difficulty / opportunity | High difficulty, weak payer; **investigate narrowly via configuration edges** |

### 12.5 Freeze and block targeting for stablecoin issuers

| Field | Assessment |
|---|---|
| Problem | Freezing the right address without hitting pools or routers that hold innocent users' funds |
| Customer | GENIUS-regulated issuers |
| Existing solutions | Tracing vendors (TRM in Tether's T3), in-house teams |
| Why insufficient | Inferred only |
| Gap type | Regulatory, emerging |
| Why incumbents haven't closed it | Rule not final |
| Evidence customers feel it | USDT froze about $1.26B in 2025 ([BlockSec](https://blocksec.com/blog/1-26-billion-frozen-usdt-blacklisting-on-ethereum-and-tron-in-2025)) |
| Evidence they'd pay | None for contract analysis |
| Can ParaLens solve it | Contract-type classification, yes |
| Difficulty / opportunity | Low difficulty, small and concentrated buyer set; **watch** |

### 12.6 Explainable, error-rated evidence for investigations and disputes

| Field | Assessment |
|---|---|
| Problem | Label-based findings lack known error rates (Sterlingov); tracing is over-inclusive and has frozen victims' own wallets ([Cooley](https://www.cooley.com/news/insight/2026/2026-01-22-to-address-crypto-fraud-effectively-learn-how-blockchain-works)) |
| Customer | Expert witnesses, defence and plaintiff counsel, insurers, investigators |
| Existing solutions | Chainalysis Reactor, TRM, Elliptic; manual expert work |
| Why insufficient | Probabilistic attribution, no published error rates |
| Gap type | Trust and evidence |
| Why incumbents haven't closed it | Their product is attribution; courts have admitted it anyway |
| Evidence customers feel it | Moderate (court record, USENIX) |
| Evidence they'd pay | Not researched |
| Can ParaLens solve it | Only for contract facts, not attribution; needs published error rates |
| Difficulty / opportunity | Niche; **retain as positioning, not product** |

---

## 13. Technically advanced but commercially unnecessary capabilities: the infrastructure is the overbuild

| Technical capability | Technical difficulty | Existing competition | Customer demand | Willingness to pay | Commercial potential |
|---|---|---|---|---|---|
| Immutable Parquet fact store / own extraction layer | Medium | Very high (BigQuery, AWS, HyperSync, Allium, Dune, Goldsky) | None as product | None | **Low**: keep as cache only |
| ClickHouse warehouse | Medium | Very high | None as product | None | **Low** |
| Archive node / historical state (planned) | Medium–high ops | High (managed archive RPC) | Indirect | None | **Low before Gate 1** |
| Bytecode family classification of unverified contracts | High | Low–medium (Dedaub closest) | Recognised | Unproven | **Medium–high if labelled and sold inside a decision** |
| Clone / proxy following (EIP-1167, 1967, Safe, 7702) | Medium | High (WhatsABI, NDSS detector, Allium proxies) | Embedded | Embedded only | Medium as substrate |
| Capability flags (mint, pause, blocklist, upgrade…) | Low–medium | High for tokens (GoPlus, CertiK); low for non-tokens | High (listing reviews) | Flags commoditised ($0.002–0.20/call) | **Medium**, with controllers and change history |
| Skeleton family feed over all daily deployments | Medium | Low | Weak (mostly clones/noise) | None | Low alone; **medium as lineage feature** |
| Proxy-upgrade / admin-change decoding over time | Medium | Low as a product | Recognised (pin bytecode hash) | Unproven | **Medium–high** |
| Trace-level execution reconstruction | High | Medium (Phalcon, Tenderly) | Investigators | Inside suites | Low–medium |
| Behavioural drainer detection | High | High (Blockaid, Forta, Scam Sniffer) | High | Paid to incumbents | **Low for ParaLens** (0/5, crowded) |
| Real-time tip following + alerting platform | Medium | Very high (Hypernative, Hexagate, Forta, OZ OSS Monitor) | High | Paid to incumbents | **Low** unless scoped to change alerts |
| Cross-chain capital reconstruction | Very high | High (TRM, Elliptic, Range) | Compliance | High, to incumbents | **Low** |
| Cross-protocol economic dependency graph | Very high | Low–medium (Credora, risk providers, partial) | Recognised | Weak | Medium long-term; low now |
| Market transition / predictive models | Very high | Medium (Glassnode, CryptoQuant, Nansen) | Traders want it | Retail prices collapsed | **Low**: evidence weak |
| MCP / x402 serving | Low | High (Nansen, Arkham, Dune, Etherscan, GoPlus) | Developer curiosity | ~$5–11K/month agent spend in total | **Low as revenue**; keep as channel |
| No-regression evaluation gate + labelled corpus | Medium (labour) | **None found publishing one** | Implied (court, USENIX critiques) | Indirect | **High as moat**, but only once labels exist |

The pattern is clear. The capabilities that cost the most engineering (data layer, warehouse, tracing, real-time, cross-chain, prediction) have the most competition and the least evidence of willingness to pay ParaLens. The cheapest asset to build, a labelled corpus with published error rates, is the one nobody else publishes, and it does not exist yet.

---

## 14. Potential new product categories, and an evaluation of the "economic intelligence" proposal

**Investigation infrastructure: reject as a category for ParaLens.** Incumbents hold the buyers, the certifications and the court history. The investigations market pays for attribution, which ADR 0002 forbids. Keep the evidence format as a feature for any investigator who uses ParaLens's contract facts.

**Contract intelligence infrastructure: accept, but it is not a new category.** Dedaub, GoPlus, CertiK and Blockaid occupy adjacent ground. A precise definition makes it distinct: *reference answers about deployed code, covering what it is, what it can do, who controls it and how that has changed, each claim tied to bytecode or transaction evidence and backed by published, regression-gated accuracy.* This is the category ParaLens should claim. The claim is credible only once accuracy is published.

**Behavioural intelligence: reject for now.** At the wallet level it is Nansen's and Arkham's product. At the contract level, ParaLens's attempt (the drainer check) went 0 for 5, and Blockaid and Forta hold the buyer.

**Financial exposure intelligence: investigate narrowly.** The need is recognised (Stream, Kelp, the arXiv rehypothecation map), and no vendor was found that owns cross-protocol recursion. Willingness to pay is the weakest of any recognised need, and full coverage requires protocol semantics ParaLens lacks. The slice that fits is **configuration and control edges** (hardcoded oracles, bridge verifier settings, upgrade and admin powers, shared skeletons), delivered as part of onboarding dossiers.

**Real-time risk infrastructure: reject.** Hypernative, Hexagate (Chainalysis) and Forta own it. Hosted monitoring tooling sold to protocols has been repeatedly sunset.

**Agent intelligence infrastructure: retain as a channel, reject as a business.** Total agent spend across x402 is about $5–11K a month, and roughly half of x402 volume is artificial ([Forkast](https://forkast.news/half-of-x402s-transaction-volume-is-artificial-the-infrastructure-layer-keeps-building-anyway/)). Nansen, one of the top x402 services, had about 111 unique payers in one tracker ([x402station](https://www.x402station.io/state-of-x402)). Security MCP adoption is tiny: goplus-mcp has 7 GitHub stars and 117 npm downloads a month ([GitHub](https://github.com/GoPlusSecurity/goplus-mcp)). Agent security revenue flows through B2B embedding (Blockaid in MetaMask Agent Wallet and Bankr), not per-call purchases. The one pricing signal in ParaLens's favour is Nansen's synthesised "Agent" answers at **$1–4 per call against $0.01 for data** ([Nansen](https://docs.nansen.ai/getting-started/agentic-payments/x402-payments)). That is a price list, not evidence of purchases.

**Economic intelligence: reject as the company's category now.** The separate AI chat proposed ParaLens become "blockchain economic intelligence": capital provenance, market structure, economic dependency mapping, market transitions, predictive simulation and eventually execution. Each part can be checked against the evidence:

| Proposal element | What the evidence says | Verdict |
|---|---|---|
| "Nansen and Arkham are more advanced than price tools" | Correct: smart-money flows, perps, PnL, AI trading, entity graphs ([Nansen](https://docs.nansen.ai/about/credits-and-pricing-guide); [Arkham](https://arkm.com/llms-full.txt)) | Accept |
| Capital intelligence (new vs recycled vs borrowed capital) | Not productised by named vendors, but answerable by hand in Arkham/Nansen. Cross-chain links are probabilistic for solver bridges and broken by CEX hops ([TRM](https://www.trmlabs.com/post/cross-chain-swap-traceability-seven-models-one-engineering-framework)). No payer found | Reject for now |
| Market structure intelligence | Partly served by Kaiko, Sentora, Chaos and Gauntlet. Institutional data is consolidating, not opening | Reject |
| Economic dependency mapping | Recognised, unowned gap (Stream, arXiv). Weak WTP; needs protocol semantics; the triggers that matter are often off-chain | **Keep only the code-dependent edges** |
| Behavioural intelligence | Nansen's core | Reject |
| Market transition detection | Out-of-sample predictability small and regime-specific | Reject |
| Predictive and scenario simulation | Roughly 5–10 crisis positives in DeFi history (estimate); cannot estimate precision | Reject |
| Universal data layer (blocks to historical state) | Commodity; contradicts ADR 0004; the companies that built it alone were sold or closed | Reject |
| Execution infrastructure ("trigger financial actions") | Nansen already pivoted to trading; regulatory exposure; contradicts the evidence-not-verdict stance | Reject |

The chat makes two good points: do not build another whale tracker, and validate the gap before building. Its company thesis, "Understand the blockchain economy. Anticipate what happens next", fails on the evidence in four ways. It moves ParaLens *into* the Nansen, Arkham, Glassnode and Kaiko categories the founders want to avoid. It bets on the capability with the weakest support (F). It requires a universal multi-chain data and semantics layer that the market prices as a commodity. And it targets buyers (DAOs, curators, traders) whose budgets are small, contested or retail-priced. The chat itself concedes that one month of data "won't be sufficient for reliable forecasting".

---

## 15. Business models, economics and defensibility: cheap to run, expensive to sell, moat only in measured accuracy

**Costs.** Data inputs are not the constraint. HyperSync runs $70–480/month plus an unpriced trace add-on. BigQuery charges per query. Current-state RPC reads cost cents at pay-as-you-go rates (Alchemy lists about $0.45–0.52 per million compute units, and sources conflict). An Ethereum plus Base archive would cost about €520/month in Hetzner-class hardware (estimate; Base needs more than 4 TB and 128 GB RAM), against about $2,774/month managed. Labour dominates: label creation, enterprise sales and integration support. Enterprise sales cycles for compliance and government buyers were not found in any source.

**Business models with evidence behind them:**

| Model | Evidence | Price anchors (as published, not ParaLens prices) | Fit |
|---|---|---|---|
| Data licence / OEM feed to vendors | Incumbents acquire capabilities (Hexagate, Transpose, Blowfish, Wallet Guard); Token Terminal lists Nansen as a customer | None public | **Good fit**, but long cycles and build-vs-buy risk |
| Workflow subscription (dossiers + alerts) | Listing review is mandated and recurring; recurring revenue in this market comes from monitoring, screening or seats | Phalcon $1.2K–7.1K/mo (2024); Forta feed $399/mo; Nansen API $999/mo; Glassnode Pro $584+/mo | **Best fit**, unvalidated |
| Usage-based embedded API | Blockaid's model | Private | Poor: incumbent holds the slot |
| Per-call micro (x402) | GoPlus $0.10–0.20; resold at $0.002; Nansen $0.01–$4 | Tiny totals | Channel only |
| Retainers (DAO risk) | $1.6–3M/yr; providers exited, citing losses | — | Avoid |
| Services / audits | $10K–150K+ per engagement | — | Possible bridge revenue; distracts from product |
| Enterprise compliance seats | ~$69.5K median KYT | — | Blocked by ADR 0002 and incumbents |

**What is reproducible.** The algorithms (published decompilation, signature recovery, proxy detection, similarity), the data layer, MCP and x402 serving, and an LLM-over-decompiler explainer that anyone can assemble from Heimdall and a model.

**What is harder to copy.** First, a **human-labelled evaluation corpus with notes on how each label is known, and published per-family precision**: nobody publishes one, and it compounds. Second, **continuous code history**, meaning what implementation sat behind an address when it was reviewed. Third, **institutional acceptance**, the moat that actually held in this market (SOC 2 was a stated reason in Lukka's Coinfirm deal; court testimony history for Chainalysis). Fourth, **distribution** inside a workflow.

Moats tied to the customer held; moats tied to data or technology were reproduced quickly ([Lukka](https://www.newswire.ca/news-releases/lukka-acquires-coinfirm-bringing-audited-data-to-blockchain-analytics-compliance-and-investigations-817925461.html); [Chainalysis pivot](https://www.theblock.co/news/business/2023-10-02-chainalysis-lays-off-15-of-staff-plans-to-focus-on-public-sector-254051)).

**Realistic exits.** Small technical teams in this market were usually absorbed: Hexagate and Transpose into Chainalysis, Coinfirm into Lukka, Spindl into Coinbase ([The Block](https://www.theblock.co/post/338276/coinbase-acquires-web3-adtech-platform-spindl)), and Blocknative's and Edisyl's teams into Deloitte. Clean, embeddable evidence formats and a pinned evaluation set raise value in those outcomes. ParaLens should design for acquisition as a legitimate result, not treat it as failure.

---

## 16. Ranked commercial opportunities: onboarding evidence beats every alternative, but only on paper

Each opportunity is scored 1–5 on the founders' ten criteria. Higher is better throughout, so for cost and time a higher score means cheaper or faster. **Scores are the analyst's judgement from the evidence above, not measurements**, and the criteria are unweighted.

| # | Opportunity | Severity | Existing spend | WTP | Competitive gap | Tech differentiation | Feasibility now | Cost to deliver | Time to revenue | Defensibility | Expansion | **Total /50** |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| A | Asset onboarding evidence + post-listing change alerts | 3 | 3 | 2 | 4 | 4 | 4 | 4 | 3 | 3 | 4 | **34** |
| C | Code-lineage exposure alerts | 3 | 2 | 2 | 3 | 4 | 4 | 4 | 3 | 3 | 3 | **31** |
| B | First-seen contract classification feed (OEM/data licence) | 3 | 4 | 2 | 3 | 4 | 3 | 3 | 2 | 2 | 3 | **29** |
| H | Error-rated contract evidence for investigations and disputes | 2 | 3 | 2 | 3 | 4 | 3 | 3 | 2 | 3 | 2 | **27** |
| F | Agent explanation API (MCP/x402) | 1 | 1 | 1 | 3 | 3 | 5 | 5 | 4 | 1 | 2 | **26** |
| E | Stablecoin freeze/block targeting support | 3 | 2 | 1 | 3 | 3 | 3 | 4 | 1 | 2 | 3 | **25** |
| G | Wallet pre-sign verdict API | 4 | 5 | 4 | 1 | 2 | 2 | 2 | 1 | 1 | 3 | **25** |
| D | Cross-protocol dependency map for allocators/curators | 4 | 2 | 1 | 4 | 3 | 1 | 1 | 1 | 3 | 4 | **24** |
| J | AML attribution / KYT | 4 | 5 | 5 | 1 | 1 | 1 | 1 | 1 | 1 | 3 | **23** |
| I | Market prediction / trading signals ("economic intelligence" for traders) | 2 | 3 | 2 | 2 | 2 | 1 | 2 | 2 | 1 | 3 | **20** |

**Trade-offs.**

- **WTP is low across the top of the table.** Weighting willingness to pay or existing spend double would lift G (wallet verdicts) and J (attribution). Both are blocked: G by an entrenched, default-on incumbent and ParaLens's 0/5 detection record, J by ADR 0002 and certification lock-in. The high-WTP opportunities are the ones ParaLens cannot win.
- **C scores above B but is a feature, not a business.** Its demand is episodic, so it should ship inside A and B.
- **B has the best evidence that money moves**, since incumbents acquire contract signals, but its defensibility is weakest: the buyer can build or buy someone else.
- **D has the best story and the worst economics.**
- **A wins on fit**, with an unproven buyer.

### Opportunity profiles (top three)

| Field | A. Asset onboarding evidence + change alerts | B. Contract classification feed (OEM) | C. Code-lineage exposure alerts |
|---|---|---|---|
| Problem | Listing/collateral teams must document and re-check mint, pause, blacklist and upgrade powers, controllers and config; proxies change code after review | Security, compliance and data vendors show "Unknown" for fresh/unverified contracts | After an exploit, which deployments share the vulnerable skeleton? |
| Customer | Mid-tier exchanges, custodians, lending listing processes, vault curators, RWA/stablecoin DD teams | Blockaid-type wallet security, Chainalysis/TRM/Elliptic, Allium/Nansen/Arkham data vendors | Security responders, forks, curators, chains |
| Competitors | In-house teams; GoPlus/CertiK token flags; audits; risk retainers | Their own R&D; Dedaub; GoPlus; acquisitions | Dedaub Find Similar; Etherscan Similar Contracts; BlockSec |
| Alternatives | Engineers + Etherscan + spreadsheet | Build in-house, buy a startup | Manual analysis |
| Differentiation | Unverified code covered; controllers + change history; bytecode-hash pinning; evidence per claim | Coverage of all deployments; evidence; published precision | Skeleton resolution through clones/proxies across Ethereum and Base |
| Demand evidence | NYDFS mandate; Coinbase review scope; Bancor rule; Aave bridge-risk review (secondary) | Hexagate/Alterya/Transpose/Blowfish/Wallet Guard acquisitions; TRM–Hypernative partnership | Balancer forks; Berachain halt |
| WTP evidence | None direct; budgets are staff time | Indirect (M&A prices reported, unconfirmed) | None |
| Market size (credible) | Not estimable from sources | Not estimable | Not estimable |
| Feasibility | High: capabilities exist; controllers/config need current-state reads | Medium: needs labels, latency, a schema mapped to buyer taxonomies | High: family feed exists |
| Data needs | Current state via RPC; code history from the fact store | Daily deployments + traces (existing) | Existing family feed |
| Ops complexity | Low–medium (alerts, per-asset watchlists) | Medium (SLA, uptime, versioning) | Low |
| Defensibility | Medium: workflow embedding + code history + labelled accuracy | Low–medium: easy to replicate or acquire elsewhere | Low–medium |
| Time to first paying customer | Estimate: one to two quarters if pilots convert; no evidence either way | Estimate: two to four quarters (enterprise evaluation) | Unlikely standalone |
| Expansion | Custodians → issuers (GENIUS) → curators → collateral config edges (narrowed dependency map) | More chains, more vendors, acquisition | Feeds A and B |
| Main failure reasons | In-house review judged "good enough"; low volume of listings per buyer; buyer wants a verdict, not a dossier | Vendors build it; long procurement; single-customer dependence; accuracy unproven | Episodic demand; no budget owner |

The remaining opportunities in brief:

- **H (investigation evidence)** is credible positioning but not a business without attribution, and the segment was not researched for willingness to pay.
- **F (agents)** is nearly free to keep and earns nearly nothing.
- **E (issuers)** depends on a rule not yet final and on a small, concentrated buyer set; revisit when GENIUS rules finalise.
- **G** and **J** are owned by incumbents.
- **D** should survive only as configuration edges inside A.
- **I** should be dropped.

---

## 17. Abandon, retain, investigate further: stop the infrastructure race, keep the classifier, build the labels

| Item | Decision | Reason |
|---|---|---|
| Extending the data layer, warehouse or archive node | **Abandon** (freeze at a thin cache) | Commodity; no buyer; ADR 0004 already says so |
| Cross-chain capital reconstruction | **Abandon** | Forensic incumbents; two chains; probabilistic links |
| Market prediction, transition detection, scenario simulation | **Abandon** | Weakest evidence; too few positives |
| Economic intelligence as the company thesis | **Abandon** | Moves into Nansen/Arkham/Kaiko territory; weak WTP |
| Behavioural drainer check as a product | **Abandon** (keep as research) | 0/5; Blockaid/Forta own the slot |
| Real-time monitoring platform | **Abandon** | Hypernative, Hexagate, Forta; Defender sunset |
| All-deployments family feed as a product | **Abandon as product**, keep as internal input | Mostly clones and blobs |
| `classify.rules`, clone/proxy following, capability flags | **Retain** | Core of the only candidate product |
| Proxy-upgrade and admin-change decoding; code history | **Retain and prioritise** | Directly serves "reviewed versus now" |
| Evidence object + ADR 0002 stance | **Retain** | Differentiates and avoids doxxing backlash |
| No-regression evaluation gate | **Retain; fill with labels** | The moat exists only with labels |
| MCP/x402 serving | **Retain at minimal cost** | Channel and demo, not revenue |
| Controllers, multisig thresholds, timelocks, oracle and bridge config reads | **Investigate** | Completes the onboarding dossier; Phase 0 compatible |
| Onboarding/listing buyers | **Investigate first** | Best fit, unproven WTP |
| OEM feed to security and data vendors | **Investigate second** | Money moves here via M&A |
| Stablecoin issuer freeze targeting | **Investigate later** | Await GENIUS final rule |
| Arkham `/intelligence/contract` and Blockaid response schemas | **Investigate now** | Could close the gap claimed here |

---

## 18. Recommended strategic direction: become the reference for what deployed code is and when it changes

**(A) Is ParaLens on the right technical path?** Partly. Bytecode-first, evidence-carrying, regression-gated classification is the right core. It addresses the one blind spot every ABI-based pipeline shares, and it answers the "no known error rate" critique of label vendors. The path went wrong in its breadth: a data layer, a warehouse, a family feed over all deployments and a behavioural detector were built before a single human label or buyer conversation existed. The core is sound, but the system around it is overbuilt.

**(B) Is it commercially valuable: who pays, for what, why?** Not yet demonstrated. The most plausible payer is a team that must **justify admitting an asset or counterparty**: exchange and custodian listing, lending and curator collateral onboarding, and later stablecoin issuers. They would pay for a defensible evidence file and for alerts when the reviewed contract changes, because regulators (NYDFS), risk committees and post-incident reviews (Kelp, Stream) hold them accountable for what they admitted. The second payer is a **security or data vendor** that would rather license or acquire coverage of unverified contracts than build it. No source shows either paying yet.

**(C) Are we competing with Nansen or Arkham?** Not today. They answer "who is this wallet and what are they doing"; ParaLens answers "what is this code and what can it do". They treat contracts as labels or noise: Bubblemaps hides contracts by default ([Bubblemaps](https://wiki.bubblemaps.io/llms-full.txt)). Arkham's `/intelligence/contract` endpoint needs checking before relying on this. ParaLens *would* compete with them if it adopted the Economic Intelligence agenda of capital flows, behavioural intelligence and market transitions, and it would compete with them on x402/MCP agent distribution, where both already sell.

**(D) What can we understand that competitors cannot, or at least do not?** Four examples, with the caveat that "not advertised" is not "cannot":

1. **A token that is not a token.** The live run found ERC-20-shaped contracts whose behaviour contradicts their interface: a homoglyph USDT and seven fake-transfer emitters. ParaLens sees this by joining code structure with observed events. A label vendor sees an unlabelled address, and an ABI decoder sees transfers. Customers care because poisoning has caused eight-figure single losses. Wallets already defend against it, so the commercial value is as a feed.
2. **A reviewed asset that has changed underneath the reviewer.** Proxy implementation, admin or capability changes after listing. Following proxies and decoding upgrades over time gives "this is not the code you approved". Monitoring vendors are not documented as watching this, and ABI pipelines read current ABIs, not code history. Listing teams care because diligence practice already tells them to pin bytecode hashes.
3. **An unverified contract's powers and controllers.** For the ~97% of new Ethereum contracts without source (ParaLens sample), mint, pause, blocklist, upgrade, self-destruct and delegatecall paths come from bytecode alone. Etherscan's explainers need verified source, and Bybit's signers called into exactly such a contract.
4. **Configuration facts behind a dependency.** A lending market priced at a constant, or a bridged collateral token behind a 1-of-1 verifier. These are readable from deployed code and state. Per-protocol risk providers own only their own protocol, and volunteers mapped Stream after the fact. Curators and allocators care because those two facts turned into roughly $285M of mapped exposure and $124M–$262M of Aave bad-debt estimates.

**(E) Is this a new category?** No. "Contract intelligence" is adjacent to existing security, token-risk and decompiler categories. ParaLens should define a precise position within it rather than claim a new category: *the reference answer about deployed code, with evidence and measured accuracy*. "Blockchain economic intelligence" should be rejected as a category for now.

**(F) What should we stop building?** Data-layer extensions, the archive node, the warehouse beyond what evidence needs, cross-chain reconstruction, behavioural detection as a product, real-time monitoring as a platform, anything predictive, and the all-deployments family feed as a customer-facing product. Stop treating x402 as a revenue line.

**(G) What should we build?**

- **Product.** An asset and counterparty evidence dossier with change monitoring.
- **Customer.** Listing, onboarding and collateral teams at mid-tier exchanges, custodians, lending protocols and curators.
- **Expensive problem.** Admitting an asset whose code or controllers can mint, freeze, confiscate or be swapped after review, which today must be documented by hand and is blind to unverified code.
- **Intelligence provided.** What the contract is (family, implementation); what it can do (capabilities); who controls it (owner, admin, multisig threshold, timelock); how its markets and bridges are configured (oracle type, verifier settings); what it shares code with; and what changed since review. Every claim carries evidence and a published precision figure.
- **Foundation.** The existing classifier, proxy and upgrade decoders, fact store as cache, plus current-state reads and a labelled evaluation set.
- **Differentiation.** Unverified code coverage, code history, evidence and measured accuracy.
- **Business model.** A workflow subscription per team, plus a licence of the same classification feed to security and data vendors. Prices should be discovered in pilots, not set from this report.
- **Why they would buy.** It turns a mandated, manual, defensibility-sensitive review into a documented, continuously checked file. This last point is the hypothesis Section 20 must test.

**(H) What is the long-term company?** If the tests pass, ParaLens becomes a B2B contract-intelligence supplier: the place listing teams, custodians, issuers and security vendors go for the definitive, evidence-backed answer about deployed code. It expands chain by chain and toward configuration-level dependency edges once a payer exists. If the tests fail, the realistic long-term company is a licensing or acquisition outcome, with the classifier, code history and labelled corpus sold to a security, compliance or data vendor. That is an honest and common result in this market. Neither path involves becoming Nansen.

---

## 19. Evidence supporting the recommendation

The recommendation rests on seven converging lines of evidence:

1. **Decoders, label vendors and source-based explainers stop at unverified code**, while most new contracts are unverified ([Moralis](https://docs.moralis.io/web3-data-api/transaction-labelling); [Etherscan MCP](https://docs.etherscan.io/build-with-ai/mcp); [SCDBench](https://arxiv.org/html/2605.29059v1)).
2. **Costly failures cluster in fresh and unverified code**: Bybit's three-day-old contract, CREATE2 drainers, simulation-evading contracts and Balancer forks ([Trail of Bits](https://blog.trailofbits.com/2025/02/25/how-threat-modeling-could-have-prevented-the-1.5b-bybit-hack/); [Check Point](https://research.checkpoint.com/2025/inferno-drainer-reloaded-deep-dive-into-the-return-of-the-most-sophisticated-crypto-drainer/)).
3. **Listing diligence checks exactly ParaLens's capability set and warns about post-review proxy swaps**, under a regulatory mandate, with no named vendor ([Coincub](https://coincub.com/blog/token-listing-due-diligence/); [NYDFS](https://www.dfs.ny.gov/industry_guidance/industry_letters/il20231115_listing_virtual_currencies)).
4. **Incumbents pay for contract-behaviour capability through acquisitions and partnerships** rather than building it ([Cointelegraph](https://cointelegraph.com/news/chainalysis-acquires-web3-security-firm-hexagate); [SiliconANGLE](https://siliconangle.com/2025/01/13/crypto-analysis-firm-chainalysis-acquires-ai-powered-fraud-detection-startup-alterya-150m/); [TRM](https://www.trmlabs.com/resources/blog/trm-labs-and-hypernative-partner-to-deliver-pre-transaction-enforcement-and-on-chain-security-for-web3)).
5. **Label-based evidence has documented error-rate weaknesses** that an evidence-and-accuracy product addresses ([USENIX](https://www.usenix.org/conference/usenixsecurity25/presentation/lubbertsen); [CourtListener](https://storage.courtlistener.com/recap/gov.uscourts.dcd.232431/gov.uscourts.dcd.232431.259.0_1.pdf)).
6. **Data alone, consumer security, hosted tooling and DAO retainers have repeatedly failed**, which argues against the infrastructure and economic-intelligence paths ([GlobalFintechSeries](https://globalfintechseries.com/blockchain/flipside-sells-blockchain-data-business-to-sonarx-commits-fully-to-edisyl-enterprise-ai-platform/); [crypto.news](https://crypto.news/coinbase-backed-crypto-firewall-harpie-shuts-down-over-business-model-struggles/); [OpenZeppelin](https://www.openzeppelin.com/news/doubling-down-on-open-source-and-phasing-out-defender); [CoinDesk](https://www.coindesk.com/tech/2026/04/06/aave-loses-key-risk-manager-chaos-labs-amid-contributor-exodus-and-disputes)).
7. **On-chain prediction of returns and crises has weak out-of-sample support**, and most triggers were off-chain ([Sanhueza](https://doctorados.udp.cl/cms/wp-content/uploads/2026/06/Tesis_Doctoral_Aliro_Sanhueza.pdf); [Federal Reserve](https://www.federalreserve.gov/econres/notes/feds-notes/in-the-shadow-of-bank-run-lessons-from-the-silicon-valley-bank-failure-and-its-impact-on-stablecoins-20251217.html)).

Some evidence cuts against the recommendation, and it should be weighed honestly:

- **Verdicts, not explanations, are what every observed buyer pays for.** GoPlus shows contract flags commoditise toward a fraction of a cent per call.
- **Dedaub and Allium could add this product quickly.**
- **Listing teams may well be satisfied with in-house review.**

The recommendation stands because it is the only path whose failure is cheap and fast to detect.

---

## 20. Uncertainties, risks and assumptions requiring validation

### The assumptions that would sink the recommendation

The central unproven assumption, repeated in every research note, is that **someone will pay for evidence-backed explanations rather than verdicts**. Three more assumptions follow from it. Listing, onboarding and collateral teams must feel enough pain with in-house review to buy a tool. ParaLens's accuracy must, once measured, be good enough on the contracts those teams care about: those that hold value or are being listed, not the clone-dominated daily stream. And incumbents (Dedaub, Allium, Blockaid, Arkham) must not already offer the same object behind sales calls or undocumented endpoints.

Competitive risks include Dedaub productising explanations, Sourcify's open pattern detection for verified code, Allium adding bytecode classification, and cheap LLM-plus-decompiler pipelines. ParaLens's counter to the last risk, measured accuracy, does not yet exist.

There are also conflicts between sources that readers should not resolve by choosing the convenient number:

- Chainalysis revenue ($87M to $420M)
- Chaos Labs' Aave pay ($2M on the forum against $3M in The Block)
- Hexagate's price (~$60M reported, undisclosed officially)
- GoPlus revenue (app $18.3K in H2 2025; ~$0.5M cumulative paid API per RootData; a $4.7M headline mostly from the consumer app and token)
- The verified share of Ethereum contracts (Etherscan ~1%, SCDBench >99% unverified, ParaLens 2.4% on Sourcify for new contracts)
- Blockaid's reported November 2026 round (unconfirmed)
- Whether Phalcon's public pricing still applies
- Whether the GoPlus x402 endpoint is maintained (its certificate had expired when fetched)

### Customer-discovery tests that would settle the biggest unknowns

These are falsifiable tests with kill criteria, not a roadmap. Run the first three in parallel before writing more pipeline code.

| Test | Who | What ParaLens shows | Pass signal | Kill signal |
|---|---|---|---|---|
| 1. Labels first | Internal (human labellers, per `eval/README.md`) | A few hundred human labels on contracts that hold value or were recently listed, not random deployments | Published per-family precision; abstention rate the buyer accepts | Precision on value-bearing contracts too low to defend in front of a buyer |
| 2. Listing dossier pilot | 10–15 listing/onboarding leads at mid-tier exchanges, custodians, lending protocols and curators | Dossiers for 5 tokens each team recently reviewed, plus a retrospective "changed since review" report | At least 2–3 paid pilots or signed letters of intent at a price they name; teams describe the hours saved | Teams say the in-house review is sufficient, or want only a score |
| 3. Feed bake-off | 3–5 security/data vendors (wallet security, compliance, label vendors) | 30 days of first-seen contract classifications, compared against what they already flagged or labelled | Measurable time-to-label advantage on contracts they care about; a paid evaluation | No incremental coverage over their own systems |
| 4. Explanation vs verdict | One wallet, agent platform or analyst team | The same alerts, as verdict only and as verdict plus evidence | Users act differently, or analysts resolve faster, with evidence | No behavioural difference |
| 5. Time-to-label measurement | Internal | ParaLens first-seen classification time against public label appearance (explorer labels, public scam lists) on drainers and poisoning contracts | Hours-to-days lead on a meaningful share | Labels already appear as fast |
| 6. Retrospective dependency test | 5 curators/allocators | Configuration edges (hardcoded oracles, bridge verifier config, shared skeletons) for Stream- and Kelp-type assets, built from pre-incident state | Paid follow-up interest from allocators | "Interesting" without budget, the expected DAO-retainer pattern |

If tests 2 and 3 both fail, the evidence says ParaLens should stop building product and pursue licensing or acquisition of the classifier and labelled corpus. That is the "no genuine opportunity" answer the founders asked to hear if true. This report cannot yet tell whether it is true; the tests can.

### Research gaps where the search budget ran out

These segments and competitors were not researched, or only thinly, and should not be filled from memory:

- **Customers not researched:** quant firms, market makers, prop firms, OTC desks and ETF issuers (vendor choices, budgets); insurers and underwriters (Nexus Mutual, Evertas, Coincover); professional investigators' tooling spend; custodians' token-support review (Anchorage, BitGo, Fireblocks); Circle's, Paxos's and Ethena's analytics and blocklist vendors; exchange listing-team job postings and tools.
- **Competitor schemas and pricing not retrieved:** Blockaid's response schema and pricing; Arkham's contract endpoint schema; Dedaub Contract Library coverage, chains and pricing; Chainalysis Reactor and KYT seat pricing; TRM, Elliptic and Merkle Science enterprise pricing; Envio's trace add-on price.
- **Security and dev-tool vendors not researched:** Tenderly, De.Fi, Web3 Antivirus, Cyvers, Halborn, ChainSecurity, Kerberus.
- **DeFi risk and ratings not researched:** whether Chaos Labs, Gauntlet, LlamaRisk, Block Analitica, Steakhouse or Sentora launched exposure-graph products in 2026; DefiLlama risk dashboards; Exponential.fi; Bluechip.
- **Cross-chain tooling not researched:** LayerZero Scan, Wormholescan, CCIP and Hyperlane explorers, L2Beat's bridge-trust framework, Chainalysis's cross-chain product.
- **Agent platforms not researched:** Virtuals, Olas, Giza, Wayfinder, Questflow; developer surveys on explanation versus verdict and alert fatigue.
- **Market analytics not researched:** Glassnode, CryptoQuant, Santiment, Nansen and Arkham funding and customer counts; TradingView, Coinalyze, Breadcrumbs, DeBank depth.
- **Regulatory and legal status unknown:** GENIUS final rule; EU Travel Rule specifics for self-hosted wallets; outcome of Chainalysis's ICE protest; Van Loon mootness.
- **Market structure unknown:** share of price discovery on CEX versus DEX; Bitquery capabilities (unusable here without billing).
- **Verification still needed:** a targeted literature search to confirm whether ParaLens's per-day verified-share measurement is novel; primary confirmation of several secondary-sourced incident figures (Resolv, Morpho PT-reUSD, Aave's post-Kelp listing changes, the ACM 4m51s median attribution).

## Conclusion

The question was framed as "technically advanced but commercially unnecessary, or valuable information others cannot provide". The evidence says both, split along a line the founders can act on. The information is real and largely unserved: what unverified code can do, who controls it, what it shares with exploited code, and whether it has changed since someone approved it. Everything built to *produce that information at scale* (data, warehouse, real-time, cross-chain) is commercially unnecessary as a product, and the information itself has no observed buyer yet. ParaLens's edge is therefore no longer engineering. It is two things it has not done: publishing measured accuracy, and finding one team whose job requires defending a decision with exactly this evidence.

The more ambitious "economic intelligence" vision is not wrong about the world. Hidden dependencies did turn into hundreds of millions in losses, and they were mapped by volunteers after the fact. It is wrong about the order of operations. The configuration and control facts that made those dependencies dangerous are contract facts, the thing ParaLens already reads. The way to that larger ambition, if it ever pays, runs through being trusted for small, verifiable answers about code first.
