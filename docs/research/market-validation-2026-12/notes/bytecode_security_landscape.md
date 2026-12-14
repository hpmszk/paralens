# Smart-contract security and bytecode-analysis landscape (as of Dec 2026), for ParaLens

Scope: commercial, open-source and academic. Researched 2026-12-14 with web search and fetch. Note on evidence quality: vendor pages and press releases are labelled as company claims. Items marked "(training knowledge, not re-fetched)" come from background knowledge with a canonical URL attached; they were not re-checked in this session and should be re-checked before anyone quotes them externally.

## Q1. Which capabilities are commoditized or free, and which are hard?

### Takeaway
Decompilation, selector/ABI recovery, proxy detection, exact/near bytecode matching, honeypot/token-tax checks and token-risk APIs are commoditized: free tools, free tiers, or a few cents to $0.20 per call. What remains hard, and still mostly open in research, is semantic understanding of unverified code at scale: what a contract *can* do and *did* do, grouped into families, with evidence and measured precision. The same goes for spotting malicious intent at deploy time before any victims appear.

### Cited Findings

**Decompilers and bytecode toolkits (commoditized and free to use)**
- Dedaub's free tier ($0/month) includes on-chain and on-demand decompilation. A Decompiler API is "Contact Sales". Free monitoring allows up to 10 active custom queries/alerts. Dedaub says a contract appears in its Security Suite "within seconds of its creation", while source and balance may lag. The app also links to other decompilers (Eveem, EtherVM) — [Dedaub pricing](https://dedaub.com/pricing/)
- Heimdall-rs: an MIT-licensed "advanced EVM smart contract toolkit specializing in bytecode analysis and extracting information from unverified contracts". It disassembles, decompiles, builds CFGs, and decodes calldata and traces. It is maintained by one researcher (Jonathan Becker). One mirror shows the latest commit at 30 Mar 2025 and about 50 open issues; these are dated snapshots, so current maintenance status is unverified — [heimdall-rs GitHub](https://github.com/jon-becker/heimdall-rs); [ethereum.org tool page](https://ethereum.org/ru/developers/tools/heimdall-rs/)
- Elipmoc (OOPSLA 2022, Dedaub/Athens group): an EVM decompiler with "much higher precision than Gigahorse"; also compared against Panoramix — [Elipmoc paper](https://yanniss.github.io/elipmoc-oopsla22.pdf)
- Shrnkr (arXiv 2409.11157): the follow-up decompiler. It reports up to 99.7% on Elipmoc's dataset versus Elipmoc's 95.3%, and "67% more code than Heimdall-rs". It calls Heimdall-rs "the modern, most-adopted symbolic-execution-based decompiler" — [Shrnkr arXiv](https://arxiv.org/html/2409.11157v2)
- Etherscan "Similar Match": heuristics match unverified contracts and method IDs to verified ones and display that source. Etherscan warns it is "not foolproof" because constructor arguments can change behaviour. It does not recover source from bytecode — [Etherscan KB: Similar Match](https://kb.etherscan.com/what-is-similar-match-bytecode)
- Etherscan's separate "Similar Contracts Search" grades bytecode similarity as Exact (100%) or High/Medium/Low similar — [Etherscan KB: Similar Contracts Search](https://kb.etherscan.com/find-similar-contracts)
- Etherscan restricted upgrading similar matches to full matches to a whitelist of authors after the re-verification tool was abused with malicious source submissions — [Etherscan KB update](https://kbadm.etherscan.com/update-on-similar-match-contract-verification/); see also the NDSS paper on abusing verifiers (Etherscan, Sourcify, Blockscout) — [arXiv 2307.00549](https://arxiv.org/html/2307.00549v1)
- Function-signature recovery without databases is a largely solved research problem. SigRec reports 98.7% accuracy in 0.074 s per function — [SigRec arXiv 2305.07067](https://arxiv.org/pdf/2305.07067)
- Upgradeable-proxy detection on unverified bytecode at chain scale has been published. The NDSS 2024 study covered 60,251,064 contracts, and its detector reached 96.26% precision when checked against verified contracts — [NDSS 2024 paper 992](https://www.ndss-symposium.org/wp-content/uploads/2024-992-paper.pdf)
- Background (training knowledge, not re-fetched): Gigahorse (Datalog-based EVM lifter, open source) — [github.com/nevillegrech/gigahorse-toolchain](https://github.com/nevillegrech/gigahorse-toolchain); Panoramix (the Eveem decompiler formerly behind Etherscan's "Decompile Bytecode" link, little maintenance since ~2020–21) — [github.com/palkeo/panoramix](https://github.com/palkeo/panoramix); EtherVM (free web decompiler) — [ethervm.io](https://ethervm.io); WhatsABI (open-source selector/ABI and proxy resolution from bytecode) — [github.com/shazow/whatsabi](https://github.com/shazow/whatsabi); 4byte / openchain signature databases — [4byte.directory](https://www.4byte.directory)

**Source-level analysis and testing tools (free, open source, but need source)**
- Certora open-sourced the Certora Prover on 24 Feb 2025 under GPL-3.0, covering EVM, Solana (sBPF) and Stellar (Wasm) — [Certora blog](https://certora.com/blog/certora-goes-open-source); [GitHub](https://github.com/Certora/CertoraProver). In Nov 2025 it announced an "AI Composer" coding platform with the Prover embedded, open-sourced from 4 Dec — [Daily Hodl/press](https://dailyhodl.com/2025/11/21/certora-launches-the-first-safe-ai-coding-platform-for-smart-contracts/amp)
- Manticore is "no longer internally developed and maintained" by Trail of Bits. It accepts only small community bug fixes — [Trail of Bits Manticore page](https://trailofbits.com/tools/manticore/)
- Background (training knowledge, not re-fetched): Slither (Solidity static analyzer, ToB, active) — [github.com/crytic/slither](https://github.com/crytic/slither); Echidna (property fuzzer, ToB) — [github.com/crytic/echidna](https://github.com/crytic/echidna); Foundry (forge fuzz/invariant testing) — [github.com/foundry-rs/foundry](https://github.com/foundry-rs/foundry); Halmos (a16z symbolic testing on Foundry tests) — [github.com/a16z/halmos](https://github.com/a16z/halmos); Mythril (ConsenSys symbolic executor, works on bytecode, maintenance status not confirmed in this session) — [github.com/Consensys/mythril](https://github.com/Consensys/mythril). All except Mythril are aimed at developers with source and say nothing about third-party deployed bytecode.

**Token-risk and honeypot checks (commoditized and cheap)**
- GoPlus x402 endpoint: token security $0.20 USDC/call, address security $0.10 USDC/call, paid in USDC on Base — [x402.gopluslabs.io](https://x402.gopluslabs.io). Its API page lists Free, Test, Beginner, Growth, Pro and Ultra packages; the search snippet did not show prices — [GoPlus Security API](https://gopluslabs.io/en/security-api). Third parties resell GoPlus data over x402 for as little as $0.002/call (not official) — [2s.io](https://2s.io/crypto/token-safety)
- Token Sniffer (Solidus Labs): a free web scanner with paid API subscriptions for DEXs and bots — [Decrypt](https://decrypt.co/123042/token-sniffer-api-solidus-labs-rug-pulls-scams?amp=1)
- Honeypot.is offers a web check and an API, simulating buys and sells to report taxes and honeypot risk. API terms were not found — [QuickNode listing](https://www.quicknode.com/de/builders-guide/tools/honeypot-is-by-honeypot-scanner)
- Webacy API: honeypot detection, liquidity checks and risk scoring behind a developer key. Pricing was not found — [Webacy docs](https://docs.webacy.com/tokens/add-token-intelligence-to-your-app-in-minutes.md)
- CertiK Skynet Token Scan advertises honeypots, malicious permissions, owner privileges and "dangerous code patterns" — [CertiK Skynet](https://www.certik.com/products/skynet)
- Hobbyist Apify actors that wrap GoPlus and Honeypot.is sell results from $2 per 1,000 — [CoinStats comparison](https://coinstats.app/blog/best-token-security-apis-in-2026-smart-contract-risk-detection-compared/)

**The hard part: malicious-intent detection and behaviour classification**
- Opcode-based phishing-contract detection is an active research area. PhishingHook compared 16 models on about 7,000 malicious contracts using bytecode and opcodes only, and released its code and data — [arXiv 2506.19480](https://arxiv.org/html/2506.19480v1). Its vision follow-up ScamDetect cites ~90% average accuracy and calls obfuscation-robust detection an open problem — [arXiv 2508.07094](https://arxiv.org/html/2508.07094v2)
- Explainable (LIME) opcode classifiers for malicious contracts, Dec 2025 — [arXiv 2512.08782](https://arxiv.org/abs/2512.08782v1)
- A July 2025 preprint (reported as "SimGuard") describes contracts that show benign wallet-simulation previews and then reroute funds. A bytecode detector found 4,224 such contracts and about 5,742 victims. The arXiv ID was not confirmed — [CryptoSlate report](https://cryptoslate.com/researchers-just-uncovered-4200-malicious-smart-contracts-that-successfully-tricked-5700-victims-into-signing-away-their-crypto/). This is direct evidence that simulation-based wallet security has a documented blind spot that bytecode analysis can address.
- Inferno Drainer kept operating after its claimed 2023 shutdown. It uses single-use contracts to evade wallet anti-phishing lists — [Check Point Research](https://research.checkpoint.com/2025/inferno-drainer-reloaded-deep-dive-into-the-return-of-the-most-sophisticated-crypto-drainer/)
- In Bybit ($1.5B, Feb 2025), the signers delegatecalled into an **unverified contract deployed three days earlier** whose implementation had `sweepETH()`/`sweepERC20()` backdoors — [Cyfrin](https://www.cyfrin.io/blog/safe-wallet-hack-bybit-exploit); [SlowMist](https://slowmist.medium.com/slowmist-hacker-techniques-and-questions-behind-bybits-nearly-1-5-billion-theft-09f0b59da2e2); [Trail of Bits](https://blog.trailofbits.com/2025/02/25/how-threat-modeling-could-have-prevented-the-1.5b-bybit-hack/)

### Inferences
- Any single capability ParaLens lists (selector extraction, EIP-1167/1967 proxy detection, clone following, capability flags like mint/pause/blocklist) exists for free somewhere: WhatsABI/Heimdall for selectors and proxies, GoPlus/Honeypot.is for token flags, Etherscan Similar Contracts for families. None of these is defensible as a feature on its own.
- What is not commoditized is the combination: (a) all contracts, not just tokens or verified ones; (b) grouping into families by skeleton, with the implementation followed; (c) evidence attached to each claim; (d) a published precision/recall number with a no-regression gate. Token-risk APIs return booleans per token, with no evidence trail or published accuracy that I could find.
- Bybit, the SimGuard preprint and Inferno Drainer's single-use contracts all have the same shape: a fresh, unverified contract whose bytecode exposes the capability (sweep functions, delegatecall targets, simulation-aware branching). This is where bytecode-only understanding has documented value.

### Gaps
- No public, independent benchmark compares the accuracy of GoPlus, Blockaid, CertiK Token Scan, Webacy or Token Sniffer on the same contracts. Accuracy figures are self-reported (e.g. GoPlus DeepScan "<5% FP", see Q2).
- Etherscan's current decompiler offering and its API pricing for similar-contract search were not confirmed.
- Mythril maintenance status and Panoramix/EtherVM status were not checked this session.

## Q2. Who pays for what? Prices, revenue, funding

### Takeaway
The money is in (1) pre-deploy audits ($10k–$150k+ per engagement, priced by quote), (2) runtime monitoring for protocols (quote-only enterprise contracts; Phalcon's last public range was $1.2k–$7.1k/month), and (3) wallet transaction security sold to large wallets (Blockaid, venture-funded at $83M+). Token-risk APIs serve huge volumes (GoPlus: 22M calls/day) but have a free-tier-heavy user base and weak direct revenue.

### Cited Findings

**Audits**
- Indicative 2026 ranges from vendor blogs (low independence): freelancers $2k–$20k, firms $10k–$150k+; senior auditors $200–$600/hour; per-line pricing of $20–$50 is being replaced by complexity-based pricing; re-audit passes cost $5k–$20k — [Sherlock pricing reference](https://sherlock.xyz/post/smart-contract-audit-pricing-a-market-reference-for-2026); [QuillAudits](https://www.quillaudits.com/blog/smart-contract/smart-contract-audit-cost-2026). No primary pricing was found for Trail of Bits, ChainSecurity, Spearbit or Halborn (quote-only).
- CertiK: $88M Series B3 in Apr 2022 at a $2B valuation; CB Insights lists 2023 revenue at $6.3M (third-party estimate, unverified) — [CB Insights](https://www.cbinsights.com/company/certik/financials); [RootData](https://www.rootdata.com/projects/detail/certik?k=Mzc5Nw%3D%3D)

**Runtime monitoring and threat prevention (protocol-side)**
- Hypernative: $40M Series B on 10 Jun 2025 (Ten Eleven, Ballistic), after a $16M Series A. It claims 200+ customers and $100B+ assets protected. The new money funds expansion into fraud and wallet-level transaction protection. Total raised is $49M–$65M depending on the source — [The Block](https://www.theblock.co/post/357627/crypto-security-startup-hypernative-series-b); [BusinessWire](https://www.businesswire.com/news/home/20250610162307/en). No public pricing — [G2](https://www.g2.com/products/hypernative/pricing)
- Hexagate was acquired by Chainalysis in Dec 2024. One outlet reported a $60M price that other reports say was not disclosed (unconfirmed). Customers included Coinbase and Consensys — [Cointelegraph](https://cointelegraph.com/news/chainalysis-acquires-web3-security-firm-hexagate); [Decrypt](https://decrypt.co/297729/chainalysis-scoops-up-blockchain-security-firm-hexagate-amid-surge-in-crypto-hacks)
- BlockSec Phalcon: an April 2024 BlockSec post priced it at $1,200–$7,100/month (a $4,600/month tier offered with a $9 7-day trial). A later third-party page calls it invite-only. Phalcon Compliance (KYT) is separate: Essential from $39/month, Scale from $699/month — [BlockSec FAQ blog](https://blocksec.com/blog/ten-most-frequently-asked-questions-about-phalcon-block); [Phalcon compliance plans](https://docs.compliance.phalcon.blocksec.com/manual/plans-billing-and-payment)
- Forta's Attack Detector 2.0 feed was $399/month (Forta's own blog, via a comparison article); Tenderly, Hypernative, Cyvers and Hexagate are quote-only — [Startupik monitoring cost](https://startupik.com/smart-contract-monitoring-cost/)

**Wallet / transaction-simulation security**
- Blockaid: $33M seed+A (Oct 2023; Ribbit, Sequoia, Variant), then a $50M Series B (Feb 2025, Ribbit). Users named: MetaMask, Coinbase, Uniswap, Stellar, OpenSea, Zerion, Rainbow. It claims 2.4B transactions scanned in 2024 — [The Block Series B](https://www.theblock.co/post/341601/blockaid-closes-50-million-series-b-machine-learning-security); [Cointelegraph](https://cointelegraph.com/news/blockaid-secures-33-million-funding)
- Coinbase Wallet + Blockaid: "over $75M" saved in about five months, ~800k malicious dApp connections stopped, 114M transactions/connections scanned (company-reported) — [The Block](https://theblock.co/post/282230/coinbase-wallet-blockaid-75-million-usd)

**Token-risk APIs**
- GoPlus H2 2025 (CoinDesk Research, sponsored-style report): Token Security API averaged **22.2M calls/day** (−24.3% vs H1; the decline was concentrated in free-tier users); authorized requests 17.2M/day; GoPlus App revenue $18.3K in H2 2025 (−86.2%), lifetime $3.1M; "ecosystem profit" $3.44M; B2B platform launched Q3 2025 with 80+ subscribers; Transaction Simulation and Address Scan APIs launched Q3 2025; x402 coverage expanded Q4 2025 (no usage figures). DeepScan (internal) claims 15,000+ contracts across 20+ networks, "<5%" FP, "40% higher detection accuracy" — [CoinDesk Research: GoPlus H2 2025](https://www.coindesk.com/research/goplus-security-h2-2025)

**AI auditors**
- Octane: $6.75M seed (Apr 2025; Archetype, Winklevoss Capital) for AI vulnerability detection during development — [SecurityWeek](https://www.securityweek.com/octane-raises-6-75m-for-smart-contract-security-tech/)
- Nethermind AuditAgent, run after manual reviews in 29 audits, found valid issues in 62% of projects. Nethermind's conclusion is that it works best "as a pair auditor rather than a standalone solution" — [Nethermind blog](https://www.nethermind.io/blog/how-nethermind-security-uses-auditagent-alongside-manual-audits)
- Sherlock AI and Almanax market AI auditing built on audit/contest data. No funding or accuracy data was found (only low-authority comparisons) — [DEV comparison](https://dev.to/ohmygod/ai-smart-contract-auditors-compared-sherlock-ai-vs-olympix-vs-almanax-vs-quillshield-which-one-h64)
- Anthropic SCONE-bench (Dec 2025): 405 historically exploited contracts (Ethereum, BNB, Base); 10 frontier models produced exploits for 207 of them ($550.1M simulated). Against 2,849 recently deployed contracts, agents found 2 novel zero-days worth $3,694. Simulated exploit revenue roughly doubled every 1.3 months — [Anthropic Frontier Red Team](https://red.anthropic.com/2025/smart-contracts/)

**Data access cost (relevant input for ParaLens)**
- Etherscan API V2 paid tiers: Standard 10 rps / 200k per day, Advanced 20 / 500k, Professional 30 / 1M, Pro Plus 1.5M per day. Third parties list $199/$299/$399 per month; snippets of Etherscan's own page differ, so check the live page. Optional overage exists — [Etherscan rate limits](https://docs.etherscan.io/resources/rate-limits); [Etherscan pricing](https://etherscan.io/api/pricing)

### Inferences
- Buyers who pay are protocols (audits, monitoring), large wallets (Blockaid) and exchanges/custodians (Hexagate, Hypernative). Retail-facing token checks are a volume business with free-tier economics. GoPlus's 22M calls/day next to $18K half-year app revenue shows how weakly volume converts to revenue at the per-call layer. (The B2B and API revenue split was not disclosed.)
- Hypernative's Series B use of funds (moving into wallet-level protection) and GoPlus's launch of a simulation API suggest the incumbents are converging on "transaction and counterparty-contract risk at signing time". That is the buyer for "what does this unverified contract do".
- SCONE-bench shows LLM agents are becoming cheap exploit finders. That raises demand for fast "what is this new contract" triage, on both the defensive side and the attacker side.

### Gaps
- No public pricing for Blockaid, Hypernative, Hexagate, Cyvers, Tenderly enterprise, Dedaub's Decompiler API or Watchdog subscription, or GoPlus paid tiers.
- No revenue figures for Blockaid, Hypernative, Dedaub, BlockSec or Trail of Bits.
- Not checked this session: Halborn and ChainSecurity funding, Cyvers funding, Webacy funding, De.Fi scanner business model, and Tenderly pricing and funding.

## Q3. Is anyone building a continuously updated database of contract implementations, families and behaviour? How does it compare to ParaLens?

### Takeaway
Yes, partially. Dedaub (decompiles every contract within seconds, plus a filterable "Contract Library", LLM "Find Similar" on decompiled code, and Watchdog static analysis) is the closest analogue, and it sells subscriptions. Etherscan exposes bytecode similarity and similar-match source. GoPlus, Blockaid and CertiK keep per-address risk databases. None I found publishes a *family taxonomy with evidence plus measured accuracy* over all new deployments, and none is open about precision on unverified code.

### Cited Findings
- Dedaub Vulnerability Detection / Contract Library: "100+ proprietary static analysis algorithms", 75 named warning classes, fuzzing of flagged contracts, "Find Similar" LLM-assisted semantic matching over **decompiled** contracts, and hack-proximity scoring. The library has 18 primitive filters (e.g. "Contract Has Money", "Deployed Last 7d") and confidence levels. Results "require a subscription"; enterprise API on request. The page gives no contract counts and no customers — [Dedaub Vulnerability Detection page](https://dedaub.com/product/vulnerability-detection-layer)
- Dedaub Watchdog is described as continuous auditing built on symbolic value-flow static analysis. A July 2025 Dedaub paper argues that a useful detector "should flag very few programs" — [Dedaub Watchdog blog](https://dedaub.com/blog/the-dedaub-watchdog-service/); [arXiv 2507.20672](https://www.arxiv.org/abs/2507.20672)
- Etherscan Similar Match plus Similar Contracts Search (Exact/High/Medium/Low) do bytecode-level family matching, but only against *verified* code and with a "not foolproof" caveat — [Etherscan KB](https://kb.etherscan.com/what-is-similar-match-bytecode); [Similar Contracts Search](https://kb.etherscan.com/find-similar-contracts)
- Etherscan states ~1% of 67M+ Ethereum contracts were verified (undated KB figure) — [Etherscan KB](https://kb.etherscan.com/what-is-similar-match-bytecode). This is the same order of magnitude as ParaLens's 2.4% Sourcify hit rate for new Ethereum contracts.
- Sourcify: 6M verified contracts (Jan 2025) → 11M (end 2025) → **38.5M (mid-2026)**. The post gives no reason for the jump. It mentions older-Solidity support, automated chain support, and tooling that now submits to both Sourcify and Etherscan by default. Its Q3/Q4 2026 roadmap includes "general-purpose search, vulnerability and pattern detection" on the open dataset. Full DB exported daily as Parquet (verified_contracts, contract_deployments) — [Sourcify mid-2026 recap](https://docs.sourcify.dev/blog/recap-2026-h1/); [Sourcify 2025 recap](https://docs.sourcify.dev/blog/recap-2025/); [Sourcify dataset](https://docs.sourcify.dev/docs/repository/download-dataset/)
- GoPlus DeepScan covers 15,000+ contracts (internal testing, Q4 2025): a curated set, not all deployments — [CoinDesk Research](https://www.coindesk.com/research/goplus-security-h2-2025)
- Esim (Nov 2025, Lei Wu/Yajin Zhou group, ties to BlockSec) does EVM bytecode similarity with a stable-semantic graph and a heterogeneous GNN at 96.3% AUC. In a vulnerability search over 2,675,573 contracts on six chains, the authors report that it outperforms Etherscan — [arXiv 2511.12971](https://arxiv.org/html/2511.12971v1)
- A large-scale code clone study covered nearly 10M Ethereum contracts — [arXiv 1905.00272](https://arxiv.org/pdf/1905.00272.pdf)

### Inferences
- ParaLens differs from Dedaub mainly in its output. Dedaub's output is vulnerabilities for auditors/protocols (with a decompiler as the product). ParaLens's output is an explanation of what a contract is and can do, with evidence and an eval gate. Dedaub has the deeper analysis engine (Elipmoc/Shrnkr-class decompilation), and its "Find Similar" overlaps with skeleton families. Dedaub is the most likely competitor if it chose to productize "contract explanations".
- Sourcify's roadmap toward "pattern detection" on open data could commoditize family detection *for verified code*. It does not touch the ~97% unverified share of new Ethereum contracts that ParaLens measured. The 38.5M count probably includes many factory or clone instances (inference, not stated). ParaLens should re-measure its 2.4% against current Sourcify before quoting it.
- Academic work (Esim, NDSS proxy study, PhishingHook) shows the techniques are publishable and reproducible. A well-funded incumbent (BlockSec is tied to the Esim authors' group) could replicate skeleton-family work. ParaLens's moat would therefore be continuous coverage, evidence and calibration, not the algorithms.

### Gaps
- How many contracts Dedaub's Contract Library covers, its chains, and its pricing were not found.
- Whether Blockaid and Hypernative keep a reusable contract-family database (as opposed to per-transaction verdicts) is not public.
- The reason for Sourcify's 11M → 38.5M jump is unexplained; per-chain verification rates were not found (they could be computed from the Parquet export).

## Q4. Documented failures, shutdowns and pivots

### Takeaway
Consumer-facing "firewall/wallet guard" businesses have repeatedly failed to monetize (Harpie shut down; Wallet Guard was acquired and sunset; Pocket Universe was sold to Kerberus). OpenZeppelin sunset hosted Defender in favour of open source. Forta pivoted from an open detection-bot network to a paid transaction-screening Firewall for rollups. Losses persist despite all the tooling: drainer losses fell 83% in 2025 but the ecosystem "remains active", and the largest hack (Bybit) went through an unverified, days-old contract.

### Cited Findings
- **Harpie** (Coinbase Ventures-backed on-chain firewall) shut down immediately on 27 Mar 2025, saying it could not build "a sustainable business model" around theft prevention — [crypto.news](https://crypto.news/coinbase-backed-crypto-firewall-harpie-shuts-down-over-business-model-struggles/); [ForkLog](https://forklog.com/en/harpie-crypto-project-shuts-down-amid-business-model-failure/)
- **Wallet Guard** was acquired by Consensys (Jul 2024) and its features folded into MetaMask. The extension, dashboard and Snap were sunset on 31 Mar 2025 — [Wallet Guard sunset notice](https://walletguard.app/blog/wallet-guard-sunset-notice)
- **Pocket Universe** was acquired by Kerberus (21 Aug 2025) with about 200k users; a reported seven-figure deal (price undisclosed) — [The Block](https://www.theblock.co/news/deals/2025-08-21-crypto-security-firm-kerberus-acquires-power-universe-anti-fraud-browser-extension-ethereum-solana-wallets-367826); [Kerberus](https://www.kerberus.com/articles/pocket_universe/)
- **OpenZeppelin Defender**: sign-ups closed 30 Jun 2025 and the hosted service retired 1 Jul 2026. Relayer and Monitor moved to open source — [OZ Defender sunset FAQ](https://www.openzeppelin.com/news/defender-sunset-faq); [OZ announcement](https://www.openzeppelin.com/news/doubling-down-on-open-source-and-phasing-out-defender). A forum thread notes there is no migration path for CREATE2 deployments — [OZ forum](https://forum.openzeppelin.com/t/defender-sunset-no-migration-path-for-create2-deterministic-deployments-via-hardhat-upgrades/45272)
- **Forta**: launched Firewall in Aug 2024 (pre-execution exploit screening for rollups); FP-7 folded Firewall into the network. Forta's own 2025 recap says Firewall became its lead product, Firewall revenue flows to the treasury, and it screened "700M+ transactions" (self-reported). It added OFAC sanctions screening in Sept 2025. No evidence of a shutdown — [Forta 2025 recap](https://forta.org/blog/forta-2025-a-breakout-year-for-on-chain-risk-management-infrastructure); [The Block](https://www.theblock.co/post/327244/a16z-forta-firewall-smart-contract-exploits)
- **Hexagate** stopped being independent: Chainalysis acquired it in Dec 2024 — [Cointelegraph](https://cointelegraph.com/news/chainalysis-acquires-web3-security-firm-hexagate)
- **Manticore** is no longer internally maintained by Trail of Bits — [ToB](https://trailofbits.com/tools/manticore/)
- **Drainers**: Scam Sniffer reports 2025 drainer phishing losses of $83.85M (−83% from ~$494M in 2024), 106,106 victims (−68%), and an average loss of $790 per victim, as attackers moved to small, high-frequency thefts; "the drainer ecosystem is still active" — [Scam Sniffer 2025 report](https://drops.scamsniffer.io/scam-sniffer-2025-crypto-phishing-losses-fall-83-to-84-million/)
- **Bybit** ($1.5B, Feb 2025): a compromised Safe UI showed the signers a benign transaction while the hardware wallets signed a delegatecall that swapped the masterCopy to an unverified contract deployed three days earlier. Analyses frame this as a signing-layer failure, not an on-chain monitoring failure — [Trail of Bits](https://blog.trailofbits.com/2025/02/25/how-threat-modeling-could-have-prevented-the-1.5b-bybit-hack/); [BlockSec](https://blocksec.com/blog/bybit-incident-a-web2-breach-enables-the-largest-crypto-hack-in-history); [Cyfrin](https://www.cyfrin.io/blog/safe-wallet-hack-bybit-exploit)
- Simulation evasion: contracts that show benign previews to wallet simulators (4,224 found by a bytecode detector) — [CryptoSlate on preprint](https://cryptoslate.com/researchers-just-uncovered-4200-malicious-smart-contracts-that-successfully-tricked-5700-victims-into-signing-away-their-crypto/)
- Verification services themselves were exploitable (malicious source matched to bytecode on Etherscan, Sourcify and Blockscout), which led Etherscan to whitelist similar-match upgrades — [arXiv 2307.00549](https://arxiv.org/html/2307.00549v1); [Etherscan KB](https://kbadm.etherscan.com/update-on-similar-match-contract-verification/)

### Inferences
- Direct-to-consumer security does not pay. Every survivor sells B2B (to wallets, exchanges, rollups or protocols). ParaLens's paying customer is probably a platform (wallet, exchange, custodian, analytics vendor, or an agent platform via x402), not an end user.
- "Verified source" is itself a trust surface that has been attacked. Evidence taken from bytecode (what the deployed code does) is a real differentiator against source-matching approaches.
- Lower average drainer losses with persistent activity suggests attackers are adapting to list- and simulation-based defences (single-use contracts, simulation evasion). Detection based on code families and capabilities is the logical counter. Whether that measurably beats list-based detection is unproven; ParaLens's own result of "drainer check 0 for 5" is consistent with this being hard.

### Gaps
- No public post-mortem says which monitoring vendors watched Bybit's Safe and what they flagged.
- False-positive rates for Blockaid, GoPlus or Hypernative in production are not public, apart from GoPlus's self-reported DeepScan "<5%".
- Forta FORT token economics and the size of its Firewall revenue were not found.

## Q5. State of academic research, 2020–2026

### Takeaway
Research has largely solved decompilation (Elipmoc/Shrnkr), signature recovery (SigRec), proxy detection at scale (NDSS 2024) and bytecode similarity (Esim). Malicious and phishing contract detection from opcodes is active but immature (~90% accuracy on curated sets, with obfuscation and robustness open). LLM agents can now find and exploit real bugs. No paper I found offers a continuously maintained, evidence-bearing classification of all newly deployed unverified contracts with a regression-gated evaluation.

### Cited Findings
- Decompilation: Elipmoc (OOPSLA'22) → Shrnkr (2024, up to 99.7% on Elipmoc's set; +67% coverage vs Heimdall-rs) — [Elipmoc](https://yanniss.github.io/elipmoc-oopsla22.pdf); [Shrnkr](https://arxiv.org/html/2409.11157v2)
- Signature recovery: SigRec, 98.7% accuracy in 0.074 s — [arXiv 2305.07067](https://arxiv.org/pdf/2305.07067); [ePrint 2023/672](https://eprint.iacr.org/2023/672)
- Type/ABI recovery benchmark: EVMpress built ground truth for 370,745 unique contracts and evaluated NeuralFEBI, SigRec, DeepInfer, Gigahorse and VarLifter (Heimdall's inclusion not confirmed) — [EVMpress (Sogang/KAIST)](https://islab-sogang.github.io/data/cbt2025.pdf)
- Proxy/upgradeability at scale: 60.25M contracts, 96.26% precision — [NDSS 2024](https://www.ndss-symposium.org/wp-content/uploads/2024-992-paper.pdf)
- Bytecode similarity: Esim, 96.3% AUC over 2.68M contracts on six chains — [arXiv 2511.12971](https://arxiv.org/html/2511.12971v1); code reuse across ~10M contracts — [arXiv 1905.00272](https://arxiv.org/pdf/1905.00272.pdf); MultiCFV clone detection (bytecode + AST + comments) — [arXiv 2508.01346](https://arxiv.org/pdf/2508.01346v2)
- Phishing/scam contracts: PhishingHook (16 models, ~7k malicious contracts) — [arXiv 2506.19480](https://arxiv.org/pdf/2506.19480); ScamDetect (obfuscation robustness, cross-VM) — [arXiv 2508.07094](https://arxiv.org/pdf/2508.07094); SCSGuard (2021, deep scam detection) — [arXiv 2105.10426](https://arxiv.org/pdf/2105.10426); explainable opcode classifier — [arXiv 2512.08782](https://arxiv.org/abs/2512.08782v1)
- High-value vulnerability analysis at corpus scale (Dedaub) — [arXiv 2507.20672](https://www.arxiv.org/abs/2507.20672)
- Verification-service abuse — [arXiv 2307.00549](https://arxiv.org/html/2307.00549v1)
- Dependency study covering 41M+ contracts and 11B interactions up to Dec 2024 (its verified share was not seen in the snippet) — [arXiv 2503.19548](https://arxiv.org/html/2503.19548v1)
- LLM exploit agents: SCONE-bench — [Anthropic](https://red.anthropic.com/2025/smart-contracts/)

### Inferences
- The building blocks ParaLens uses are well grounded in the literature. ParaLens should cite and benchmark against them (e.g. compare its selector extraction with SigRec/WhatsABI and its proxy detection with the NDSS 2024 detector) to make its "evidence" claim credible.
- Academic phishing detectors report accuracy on static, curated datasets. They do not report on a daily stream with base rates. A labelled, versioned evaluation on live daily deployments (ParaLens's Phase 0 plan) would be a credible differentiator, provided the labels are honest. That is consistent with the repo rule that labels are human work.

### Gaps
- Honeypot-detection papers (e.g. HoneyBadger 2019 and later ML work) were not searched this session.
- No measurement study was found that reports the verified-source share of *new* deployments per day by chain. ParaLens's own Ethereum 2.4% / Base ~42% measurement may be novel, but this needs a more targeted literature search before claiming it.

## Q6. Overall assessment: is "understanding unverified contracts at scale" a real gap?

### Takeaway
It is a partial gap. The components are commoditized and Dedaub already does continuous decompilation plus vulnerability analysis of everything. What is not offered, as far as public evidence shows, is an explanation layer covering all deployments: what the contract is (family/implementation), what it can do (capabilities), and what it did (behaviour). That layer would be evidence-backed, with published, regression-gated accuracy, and sold as an API to wallets, exchanges and agent platforms. Demand for this exists through Blockaid/Hypernative-style buyers, but they buy verdicts at signing time, not explanations. The commercial risk is distribution and convergence: incumbents are moving into this space, as Hypernative's move to wallet protection and GoPlus's simulation and DeepScan show.

### Cited Findings
- ~1% of Ethereum contracts verified per Etherscan (undated) — [Etherscan KB](https://kb.etherscan.com/what-is-similar-match-bytecode); Sourcify at 38.5M verified (mid-2026) — [Sourcify](https://docs.sourcify.dev/blog/recap-2026-h1/)
- Dedaub: continuous decompilation within seconds, Contract Library filters, subscription-gated vulnerability results — [Dedaub pricing](https://dedaub.com/pricing/); [Dedaub VDL](https://dedaub.com/product/vulnerability-detection-layer)
- Buyers and money: Blockaid $83M raised, with MetaMask and Coinbase as users — [The Block](https://www.theblock.co/post/341601/blockaid-closes-50-million-series-b-machine-learning-security); Hypernative $40M Series B, 200+ customers — [The Block](https://www.theblock.co/post/357627/crypto-security-startup-hypernative-series-b); GoPlus at 22M calls/day but weak app revenue — [CoinDesk Research](https://www.coindesk.com/research/goplus-security-h2-2025); GoPlus already sells per-call via x402 at $0.10–$0.20 — [x402.gopluslabs.io](https://x402.gopluslabs.io)
- Consumer security failures: Harpie, Wallet Guard, Pocket Universe (see Q4)

### Inferences
- Defensible position (estimate, not evidence): ParaLens should sell evidence plus calibration (each claim tied to bytecode offsets and transactions, with published per-family precision), not detection breadth. That is the one thing no competitor I found publishes.
- The likeliest buyers, in order (judgement): wallet-security and transaction-simulation vendors that need a "what is this unverified counterparty" signal (they face simulation evasion); exchanges and custodians doing deposit/withdrawal counterparty checks; analytics and agent platforms paying per call over x402. GoPlus's $0.10–$0.20 per call is the price anchor.
- Main competitive threats: Dedaub productizing explanations; Sourcify's open "pattern detection" for verified code; LLM-plus-decompiler pipelines that anyone can assemble cheaply (Heimdall + an LLM). ParaLens's eval gate is the counter to the last one: being measurably right is costly to copy.

### Gaps
- No primary customer evidence (interviews, RFPs) that wallets or exchanges would pay for explanations as opposed to verdicts. This needs customer discovery, not desk research.
- Competitor accuracy on unverified contracts is unknown; no public benchmark exists.
