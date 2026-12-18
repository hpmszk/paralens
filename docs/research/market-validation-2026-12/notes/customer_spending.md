# What crypto customer segments actually pay for in blockchain data, analytics, intelligence, compliance and security (as of Dec 2026)

Research notes for the ParaLens customer decision. Scope: evidence of purchasing behaviour (contracts, revenue, pricing, funding tied to customers, named deployments), not stated interest. Research date 2026-12-14.

**Method caveat (read first).** The run hit the shared web-search limit after about 30 searches. The segments marked "NO EVIDENCE GATHERED" below were not searched, or were searched without finding anything. That means the evidence is missing, not that it shows no demand. Vendor revenue numbers are mostly third-party estimates and often conflict; each is labelled. Several 2026 figures come from company press releases (self-reported).

Evidence scale used below:
- (A) Problem exists
- (B) Customers recognise it
- (C) Customers actively spend on it
- (D) Customers would pay a new vendor

---

## Q0. Per-segment profiles: problems, vendors bought, budget evidence, decisions, time horizon, contract-level demand

### Takeaway
The clearest money is in three places:
- **Compliance and investigations**, bought by government, banks and exchanges from Chainalysis, TRM and Elliptic. This tier is large and growing, with nine-figure contracts and ARR.
- **Real-time security monitoring and transaction scanning**, bought by protocols, wallets, custodians and issuers from Hypernative, Hexagate/Chainalysis and Blockaid. These vendors are venture-funded and have hundreds of customers, but disclose no revenue.
- **Market and on-chain data infrastructure**, bought by institutions and fintechs from Kaiko, Allium and Dune.

Contract-level analysis shows up mostly as one feature inside these purchases: transaction simulation, "bytecode-level" detection, token-security flags. It is not a standalone line item. The one standalone token-flag API with public numbers (GoPlus) had large free usage but small paid revenue.

### Cited Findings

#### Regulators and law enforcement (C: strong, documented spend)
- ICE awarded TRM Labs a sole-source contract worth $94.66M, with a performance period from 1 Jul 2026 to 30 Jun 2027.
  - Scope: "forensic software and support services" for Homeland Security Task Force investigations, covering scam disruption, cybercrime and sextortion.
  - Listed capabilities: AI victim-complaint triage, "real-time scam wallet screening", asset tracing and recovery, and ransomware detection.
  - Chainalysis calls it "the largest blockchain analytics contract ever awarded by the U.S. government" and filed a protest (GAO, then the Court of Federal Claims). — [The Block](https://www.theblock.co/post/413066/chainalysis-accuses-ice-of-unfairly-steering-95-million-blockchain-contract-to-trm-labs); [Cointelegraph](https://cointelegraph.com/news/chainalysis-sues-us-over-ices-sole-source-contract-with-trm-labs)
- Smaller 2025 TRM federal awards (per USAspending-derived records, as summarised by search):
  - Secret Service: up to $2.28M (Aug 2025)
  - IRS-CI: up to $3.77M (Sep 2025)
  - ICE delivery order: up to $1.95M (Sep 2025)

  These are seat- and licence-type purchases in the low millions. — [HigherGov 70US0925C70093522](https://www.highergov.com/contract/70US0925C70093522); [HigherGov ICE order](https://www.highergov.com/contract/70CMSD22D00000002-70CMSD25FR0000144)
- UK public procurement (Contracts Finder and Find a Tender):
  - City of London Police / NPCC cybercrime programme: "Blockchain forensics investigation SaaS" for police forces, awarded to Chainalysis in Jul 2023 for £1.5M. Bidstats lists it as £2M over 2 years.
  - HMRC "Cryptoasset Investigation Services": about £478K for 1 year, awarded to Chainalysis in 2024.
  - A 2020 tracing-tool award to Chainalysis for £293,988.
  - The FCA bought a blockchain analysis tool via G-Cloud from 1 Apr 2025 (value not shown). — [Contracts Finder 2023](https://www.contractsfinder.service.gov.uk/Notice/de0864ac-cae2-4f5d-abd4-d092bc5dadc9); [bidstats NPCC](https://bidstats.uk/tenders/2023/W28/802488339); [bidstats HMRC](https://bidstats.uk/tenders/2024/W36/829882492); [Contracts Finder 2025](https://www.contractsfinder.service.gov.uk/Notice/21d02c61-0080-42d5-9611-e5f1b28189c4)
- What government buys: tracing, attribution (entity labels), case management, and increasingly AI scam and fraud triage. None of the procurement scopes found mention smart-contract or bytecode analysis. — [The Block](https://www.theblock.co/post/413066/chainalysis-accuses-ice-of-unfairly-steering-95-million-blockchain-contract-to-trm-labs)
- Job postings in investigations require vendor certification. For example, a Chainalysis research analyst role asks for "Chainalysis Reactor Certification" and the Chainalysis Investigations Specialist course, and a deployment-strategist role names Reactor, KYT and Data Solutions. This is evidence of tool lock-in through certification. Postings naming TRM, Elliptic, Nansen, Dune or Arkham were not found in the one search run. — [Built In](https://builtin.com/job/data/research-analyst-cyber-threats/373833); [startup.jobs](https://startup.jobs/associate-investigator-chainalysis-4784317)
- Time horizon: historical tracing plus "real-time" screening. Delivery: investigator UI seats plus services.

#### Compliance departments, exchanges (deposits and KYT), banks (C: strong)
- TRM Labs:
  - Expected to reach $100M ARR "in the coming weeks" as of Sep 2026 (CEO claim).
  - ARR "quadrupled in the past three years".
  - Valuation went from $1B (Feb 2026 Series C, $70M) to $2B (Sep 2026).
  - Customers named include law enforcement and banks.
  - Investors include Goldman Sachs, Citi Ventures and Brevan Howard. — [Fortune](https://fortune.com/2026/09/09/trmlabs-valuation/); [TRM blog](https://www.trmlabs.com/post/trm-labs-announces-series-c-expansion-at-usd-2-billion-valuation-to-continue-building-crimefighting-ai)
- Elliptic:
  - Revenue of $30M for the year to Mar 2025, up 61% year on year, with a $14M net loss.
  - Over 700 customers in 30 countries.
  - Backed by four G-SIBs, including HSBC (Sep 2025).
  - The Series D of about $120M (2026) included Nasdaq Ventures and Deutsche Bank. — [Elliptic/HSBC release](https://www.elliptic.co/newsroom/elliptic-secures-strategic-investment-from-hsbc-to-accelerate-global-growth-first-blockchain-analytics-firm-backed-by-four-gsibs); [Cointelegraph](https://cointelegraph.com/news/nasdaq-ventures-deutsche-bank-back-elliptic-in-120m-funding-round); [Ledger Insights](https://www.ledgerinsights.com/nasdaq-deutsche-bank-back-blockchain-analytics-firm-elliptic-in-120m-funding/)
- Chainalysis revenue is undisclosed and estimates conflict badly:
  - Sacra: about $190M ARR in 2023
  - CB Insights: $250M revenue in 2024
  - Latka: $87M (2025)
  - Unverified sites: $275M to $420M

  Treat all of these as unverified. — [Sacra](https://sacra.com/research/chainalysis-at-190m-arr/); [CB Insights](https://www.cbinsights.com/company/chainalysis/financials); [Latka](https://www.getlatka.com/companies/chainalysis.com)
- Elliptic's "Stablecoin Risk Management Suite" (Aug 2025) has buyers who are banks and FIs holding issuer reserves, and it was co-designed with G-SIBs.
  - Its "Issuer Due Diligence" product is address- and cluster-level analysis: value flows and cross-chain exposure.
  - The release says nothing about checking contract functions such as freeze, mint, blacklist or upgrade. — [Elliptic](https://www.elliptic.co/media-center/elliptic-sets-industry-milestone-with-the-first-stablecoin-risk-management-suite)
- Coinbase + EY-Parthenon institutional surveys:
  - 2025 wave (n=352): 83% planned to increase allocations, and regulatory clarity was the top driver.
  - 2026 wave (n=351, fieldwork Jan 2026) is titled "Volatility Drives Discipline, Not Retreat". It reports tighter risk management, and security and key-signing as a custody concern rose from 8% to 66%.
  - Neither wave, as summarised, asks about on-chain analytics or data spend. — [The Block](https://www.theblock.co/news/business/2025-03-18-coinbase-study-finds-over-75-of-institutional-investors-to-increase-crypto-exposure-346881); [EY 2026 PDF](https://www.ey.com/content/dam/ey-unified-site/ey-com/en-us/campaigns/financial-services/documents/ey-volatility-drives-discipline-not-retreat.pdf)
- Regulatory driver: NYDFS listing guidance requires coin reviews to "assess technical, operational, cybersecurity, market, liquidity, illicit-finance, legal, reputational, and regulatory risks". Procedures must align with NYDFS "Guidance on Use of Blockchain Analytics". The guidance creates a mandated review, but its summaries do not name smart-contract checks. — [NYDFS Nov 2023 letter](https://www.dfs.ny.gov/industry_guidance/industry_letters/il20231115_listing_virtual_currencies); [Greenberg Traurig](https://www.gtlaw.com/es/insights/2023/10/nydfs-updates-guidance-on-virtual-coin-listing-delisting-frameworks-and-the-greenlist)

#### Exchanges: token listing reviews (B is clear; C is in-house; D is unproven)
- Coinbase's listing guide (published 10 Sep 2025, as summarised by Coincub) describes a security review of "contract code, design and operational risks".
  - Coincub's diligence checklist says the deciding powers are "mint, pause, blacklist or freeze, and upgrade".
  - It also lists admin-key holder, multisig threshold and timelock.
  - It recommends recording the bytecode hash of the listed contract, because "an upgradeable proxy can replace the contract the venue reviewed".
  - The article names no vendor or tool used for this review. — [Coincub, 19 Sep 2026](https://coincub.com/blog/token-listing-due-diligence/); Coinbase's own blog returned 403: [Coinbase](https://www.coinbase.com/blog/securing-an-erc-20-token-for-launch-on-coinbase)
- Coinbase custody guidance warns that token functions can "blacklist certain accounts, or confiscate funds from arbitrary accounts". — [Coinbase blog](https://www.coinbase.com/blog/token-custody-risks-defining-security-in-the-crypto-world) (via search snippet)
- Other exchanges:
  - Bitget says tokens already listed elsewhere still get a review of smart-contract security and distribution.
  - BitMart claims to screen about 1,700 tokens (page returned 403, unverified).
  - Bancor's whitelisting rules reject upgradeable tokens outright and require Etherscan verification. — [Bitget](https://www.bitget.com/blog/articles/bitget-tightens-token-listing-criteria); [Bancor docs](https://docs.bancor.network/about-bancor-network/resources-for-daos/token-whitelisting-requirements)
- Exchanges and wallets buy token-risk flags as an API. GoPlus Token Security API:
  - Average calls were 22.2M/day in H2 2025 and 15.2M/day in H1 2026.
  - It moved from free to paid at the end of 2025. GoPlus says paid B2B volume was "stable" and demand "remained strong" (company claim).
  - Customers are exchanges, trading terminals and wallets: OKX Wallet live May 2026, DexScreener, OKX.
  - Cumulative paid API subscription revenue was about $0.5M (RootData estimate), because "most large integrations use the free tier".
  - The headline "$4.7M revenue" came mostly from the consumer GoPlus App and token model, not the B2B API. — [CoinDesk H1 2026](https://www.coindesk.com/research/goplus-security-h1-2026); [CoinDesk H2 2025](https://www.coindesk.com/research/goplus-security-h2-2025); [RootData](https://www.rootdata.com/Projects/detail/GoPlus%20Security?k=MzgxNw%3D%3D); [Crypto Briefing](https://cryptobriefing.com/goplus-security-gps-token-revenue-model/?rand=59535)

#### Stablecoin issuers (C for analytics partnerships and in-house freeze ops; contract-level spend unproven)
- Tether's T3 Financial Crime Unit (launched Sep 2024) is a partnership of Tether, TRON and TRM Labs. TRM does tracing, TRON provides network visibility, and Tether holds freeze authority.
  - It had frozen more than $450M by May 2026, and intercepted proceeds grew 43.9% in 2025. — [TRM blog](https://www.trmlabs.com/fr/resources/blog/t3-financial-crime-unit-a-model-for-public-private-disruption-in-the-age-of-stablecoins); [Cointelegraph](https://cointelegraph.com/news/tethers-t3-crime-unit-frozen-450m-in-suspected-illicit-crypto)
- Freeze volumes:
  - USDT blacklisting on Ethereum and Tron totalled about $1.26B in 2025.
  - Over 2023–2025: about $3.3B frozen across 7,268 addresses.
  - Circle has blacklisted about 372 addresses (about $109M), tied mostly to formal legal triggers. — [BlockSec](https://blocksec.com/blog/1-26-billion-frozen-usdt-blacklisting-on-ethereum-and-tron-in-2025); [AMLBot](https://blog.amlbot.com/stablecoin-freezes-2023-2025-a-data-backed-analysis-of-usdt-usdc-by-amlbot/); [KuCoin news](https://www.kucoin.com/news/flash/tether-freezes-3-3-billion-in-usdt-blacklists-7-268-addresses-2023-2025)
- Hypernative names stablecoin issuers (Dirham issuer DDSC, Rakbank) as "real-time security partners". — [Hypernative blog, 24 Jun 2026](https://hypernative.io/insights/blog/a-new-look-for-hypernative-built-for-the-age-of-institutional-onchain-finance)
- Allium lists Circle as a data customer. — [The Block](https://www.theblock.co/post/405776/blockchain-data-startup-allium-raises-40m-series-b-as-institutional-interest-in-onchain-analytics-grows-fortune)

#### DeFi protocols, lending protocols and vault curators (C: strong for risk-management services and monitoring)
- Aave risk service providers (on-chain DAO payments, the best public budget evidence in DeFi):
  - Chaos Labs was paid $3M in 2025. It asked for about $8M (about 5.6% of Aave revenue) and declined Aave's $5M offer, then exited in Apr 2026.
  - LlamaRisk's renewal (May 2026 revision) is 1.5M GHO up front, plus 1.5M GHO streamed over 12 months, plus 5K AAVE. That is about $3M+ per year at GHO≈$1; this is an inference, and the AAVE price was not checked.
  - LlamaRisk's scope covers V3, V4 and Horizon risk, oracle design, parameter automation, Risk Steward and Guardian duties, and AIP payload review. Explicit token-contract capability review is not listed. — [The Block](https://www.theblock.co/news/defi/2026-04-06-top-aave-risk-manager-chaos-labs-exits-amid-governance-dispute-396458); [Aave forum ARFC](https://governance.aave.com/t/arfc-renew-llamarisk-as-risk-service-provider-epoch-4/24446)
- Hypernative:
  - $40M Series B (Jun 2025).
  - "200+ customers" in 2025, rising to "350+ organizations" and "$100B+ protected" in Jun 2026 (self-reported).
  - Customer types: chains, wallets, protocols, exchanges, asset managers, stablecoin issuers, custodians and "traditional financial institutions".
  - Products: monitoring and automated response, and "Transaction Guard" (simulation, intent verification and policy at signing). Detection "operates at the bytecode level". — [The Block](https://www.theblock.co/post/357627/crypto-security-startup-hypernative-series-b); [Hypernative](https://hypernative.io/insights/blog/a-new-look-for-hypernative-built-for-the-age-of-institutional-onchain-finance)
- Morpho integrated Hypernative for curators and asset managers (Jul 2025).
  - It monitors security anomalies, "bad oracle configurations", health factor, utilisation, bad debt, depegs, new markets and APY changes.
  - Vaults V2 "Sentinel" roles (revoke, decrease caps, deallocate) make real-time alerts operationally necessary.
  - Who pays was not stated. — [Hypernative/Morpho](https://www.hypernative.io/blog/morpho-integrates-hypernative-to-secure-onchain-lending-for-professional-investors); [Morpho docs](https://docs.morpho.org/curate/tutorials-v2/sentinel/)
- Chainalysis bought Hexagate in Dec 2024, its third acquisition. Hexagate does real-time threat detection for chains, protocols, asset managers and exchanges, and its customers include Coinbase and Consensys. It claimed ">98% of known hacks detected before they occurred". Price undisclosed. — [Cointelegraph](https://cointelegraph.com/news/chainalysis-acquires-web3-security-firm-hexagate); [Decrypt](https://decrypt.co/297729/chainalysis-scoops-up-blockchain-security-firm-hexagate-amid-surge-in-crypto-hacks)
- Audits are the main pre-deployment spend. CertiK still says audits are its "main revenue source". CertiK revenue was $6.3M in 2023 (CB Insights); Similarweb estimates $15–25M.
  - Audit price bands are $5K–$60K for boutique firms and $80K–$500K+ for top tier. This comes from the aggregator Gitnux, so it is weak. — [Yahoo/CertiK](https://finance.yahoo.com/news/certik-rebuilt-trust-huione-related-021343436.html); [CB Insights](https://www.cbinsights.com/company/certik/financials); [Gitnux](https://gitnux.org/smart-contract-auditing-industry-statistics/)

#### Wallets and transaction security (C: strong, but consolidating)
- Blockaid:
  - About $83M raised, including a $50M Series B in Feb 2025.
  - Customers: MetaMask (Nov 2023), Coinbase Wallet (late 2023), Privy (Apr 2025). A secondary source adds Rainbow, Safe, Uniswap, OKX and Ledger.
  - Business model: usage-based or enterprise contracts tied to transaction volume.
  - Revenue undisclosed; one estimate is about $12.9M (unverified). — [SecurityWeek](https://www.securityweek.com/blockaid-emerges-from-stealth-with-33-million-investment/); [Privy blog](https://blog.privy.io/blog/transaction-scanning); [yespress](https://yespress.io/blockaid)
- Phantom bought Blowfish (Nov 2024) and shut down Blowfish's service for its other customers. The co-founder said embedding in a wallet protects users "more deeply than they could as a standalone company".
  - Phantom also bought SimpleHash, its token-data provider (Feb 2025). Large wallets bring this capability in-house. — [Phantom blog](https://phantom.com/learn/blog/phantom-acquires-blowfish); [Blowfish blog](https://blog.blowfish.xyz/blowfish-phantom-our-next-chapter-in-crypto-security); [The Block](https://www.theblock.co/amp/post/343523/crypto-wallet-phantom-acquires-token-data-platform-simplehash)

#### Hedge funds, quant firms, market makers, prop firms, crypto-native funds, asset managers and ETF issuers (C for market data; on-chain and contract-level spend NOT evidenced)
- Kaiko acquired Amberdata (Jun 2026), its fifth acquisition. The combined firm serves about 250–260 institutional clients: banks, asset managers, hedge funds, exchanges and trading firms.
  - Amberdata's GVOL options analytics was "among the most requested capabilities".
  - Talos acquired Coin Metrics (Jul 2025, about $100M reported).
  - The demand is market data and derivatives analytics, not contract analysis. — [Cointelegraph](https://cointelegraph.com/news/kaiko-acquires-amberdata-blockchain-data-consolidation); [TechFinitive](https://www.techfinitive.com/inside-kaikos-amberdata-deal-what-crypto-data-consolidation-means-for-institutions/)
- AIMA/PwC 7th Global Crypto Hedge Fund Report (Nov 2025; 122 managers, about $982B AUM):
  - 55% hold crypto, up from 47%. Most hold under 2% of AUM.
  - 67% of exposed funds use derivatives.
  - 43% of traditional hedge funds with exposure plan to expand into DeFi within 3 years.
  - The summaries name no data vendors. — [AIMA press release](https://www.aima.org/article/press-release-crypto-friendly-regulatory-changes-accelerate-institutional-investment.html); [FinTech News](https://fintechnews.ch/?p=79364)
- Nansen API pricing:
  - Standard plan $999/month; credits at $10 per 1,000.
  - "Reach out" for enterprise; a Nansen Academy article says there is no enterprise plan.
  - Consumer Pro is about $49–69/month. — [Nansen API pricing](https://api-docs.nansen.ai/reference/pricing); [Nansen docs](https://docs.nansen.ai/getting-started/credits.md); [Nansen Academy](https://academy.nansen.ai/articles/1287744-plans-and-pricing)
- Arkham launched paid "Arkham Enterprise" (Oct 2025). Its API is application-gated with custom pricing and is listed on Google Cloud and AWS Marketplace.
  - RootData says its revenue comes from subscriptions and APIs sold to hedge funds, compliance teams and governments (no amounts).
  - Third-party price bands are $150–$3,000/month (unconfirmed). — [Crypto Briefing](https://cryptobriefing.com/arkham-launches-paid-enterprise-platform/); [RootData](https://www.rootdata.com/projects/detail/arkham?k=NTQzNg%3D%3D); [rfp.wiki](https://www.rfp.wiki/crypto/digital-assets-nfts/crypto-data-analytics-market-risk/the-block/arkham-intelligence)

#### Data infrastructure companies and fintechs (C: strong)
- Allium:
  - $40M Series B (Jun 2026) on top of a $16.5M Series A (Jul 2024).
  - "150+ enterprise customers" across FIs, fintechs and government.
  - Named customers: Visa (on-chain analytics dashboard), Stripe, Circle, MAS, and reportedly the Federal Reserve. — [The Block](https://www.theblock.co/news/deals/2026-06-23-blockchain-data-startup-allium-raises-40m-series-b-as-institutional-interest-in-onchain-analytics-grows-fortune-405776); [Allium](https://allium.so/blog/allium-raises-40m-series-b-led-by-amplify-partners-with-participation-from-kleiner-perkins-and-theory-ventures/)
- Dune:
  - 2025 revenue about $15.9M with an EBITDA loss of about $14.2M (rfp.wiki, unverified).
  - Enterprise pricing is custom; usage-based since 2022. — [rfp.wiki](https://www.rfp.wiki/vendors/dune-analytics); [Dune enterprise](https://community.dune.com/enterprise); [Orb case study](https://www.withorb.com/customers/dune)

#### AI agent developers (A and B only; spend is tiny)
- TRM's measurement of x402 (Sep 2026):
  - Gross volume about $52.7M across 198.9M transactions since May 2025. After removing self-payments and bulk flows, about $25.6M of "commerce".
  - The agentic share is only 0.6–7.5%, about $5K–$11K per month of agent-linked volume.
  - Categories include "data and developer APIs", AI services and meme mints. No category shares are given. — [TRM tech blog](https://www.trmlabs.com/trm-tech-blog/whos-actually-paying-measuring-ai-agent-payments-onchain)
- Nansen (Apr 2026, $0.01/call basic tier) and CoinGecko (Feb 2026, $0.005–0.01/call) launched x402 pay-per-call. Neither disclosed x402 revenue. — [Nansen](https://nansen.ai/post/how-nansen-enabled-pay-per-call-onchain-data-access-with-x402-and-payai); [Coinbase CDP / CoinGecko](https://www.coinbase.com/developer-platform/discover/launches/coingecko-x402)
- GoPlus positions an "AI Agent Security API" (token checks, malicious address, simulation, rug-pull) with integrations in Bitget, BNB Chain Skills Hub and others. No revenue split. — [CoinDesk H1 2026](https://www.coindesk.com/research/goplus-security-h1-2026)

#### Professional investigators (SEAL 911, ZachXBT-style, insurers)
- SEAL 911 (Security Alliance) claimed more than $50M recovered by Apr 2024 and launched a free crypto ISAC. Funding and donors were not found. It is a non-profit and a free service, with no evidence of purchasing. — [Business Wire](https://www.businesswire.com/news/home/20240417493276/en/Security-Alliance-SEAL-Launches-Free-Crypto-Native-ISAC)
- Insurers: searching stopped at the budget limit, so there is no evidence either way (see Gaps).

#### Blockchain foundations
- Arbitrum approved 56 grant projects in H1 2025, with DeFi taking the largest share. Curia Lab was funded for governance analytics. No evidence was found of foundations paying Dune, Blockworks or growthepie. Optimism's Grants Council is "selective", aligned with OP Mainnet activity. — [Arbitrum Foundation H1 2025](https://forum.arbitrum.foundation/t/the-arbitrum-foundation-bi-annual-progress-update-h1-2025/29931); [L2BEAT governance review](https://l2beat.com/publications/governance-review-94)

#### Market-size reports (labelled, low quality)
- Marketintelo: "blockchain analytics" market $5.4B in 2025, rising to $29.8B by 2034, from "primary and secondary research through Q4 2025". The methodology is not verifiable, and the number is inconsistent with disclosed vendor revenues. The top vendors (TRM about $100M ARR, Elliptic about $30M, Chainalysis about $190–250M estimated) sum to well under $1B. — [Marketintelo](https://marketintelo.com/report/blockchain-analytics-market)
- Grand View's "blockchain technology" market ($57.7B in 2025) is a different and much broader scope. Do not use it for analytics. — [Grand View](https://www.grandviewresearch.com/industry-analysis/blockchain-technology-market)

### Inferences
- Ranked by evidenced spend:
  1. Government and law enforcement (tracing and attribution)
  2. Compliance at exchanges, banks and fintechs (KYT, screening)
  3. Real-time security monitoring and transaction scanning (protocols, wallets, custodians, issuers)
  4. Market and derivatives data (funds, trading firms)
  5. Risk-management services for lending protocols (Aave, about $3–5M/yr per provider)
  6. Data infrastructure (fintechs, payments companies)
  7. Agent and x402 data purchases (tiny)
- The large compliance and investigations budgets buy attribution and tracing, meaning labels on addresses and entities. ParaLens's ADR 0002 ("never name people", no entity fields) deliberately rules out the thing government and compliance buyers pay most for. Those segments are a poor fit for ParaLens's design.
- Contract-level understanding is paid for today as embedded features in three places:
  1. Wallet transaction scanning (Blockaid, Blowfish-in-Phantom, Hypernative Transaction Guard)
  2. Real-time protocol monitoring (Hypernative "bytecode level", Hexagate)
  3. Token-risk flags (GoPlus)
- In each case the buyer pays for a decision at a moment (block, sign, pause, list), not for an explanation.

### Gaps
- No evidence was gathered for quant firms, market makers, prop firms, OTC desks or ETF issuers specifically: vendors, job postings, budgets. Kaiko and AIMA are the only proxies.
- No pricing for Chainalysis Reactor or KYT seats was found. The search budget ran out before that query.
- Chainalysis revenue is unresolved; sources range from $87M to $420M.
- Circle's, Paxos's and Ethena's analytics or blocklist vendors were not found.
- Banks' named vendor selections for custody and tokenization were not searched beyond Elliptic's G-SIB backing and Allium's Visa and Fed mentions.
- Nothing on insurers' underwriting tools (Nexus Mutual, Evertas, Coincover) or on ZachXBT-style investigator tooling spend.
- No EU TED or SAM.gov records were retrieved beyond the US awards above.

---

## Q1. Where does the money actually go (top spend categories by segment)?

### Takeaway
Most disclosed spend is on compliance and investigations (labels, tracing, screening) and on market data. Security monitoring and transaction scanning is the fastest-funded newer category. The money buys attribution, real-time prevention, or a mandated compliance artefact.

### Cited Findings
- Government: nine-figure single awards for forensic software plus services (ICE–TRM $94.66M). Typical agency licence buys are $0.3M–$4M (Secret Service, IRS-CI, HMRC, City of London Police). — [The Block](https://www.theblock.co/post/413066/chainalysis-accuses-ice-of-unfairly-steering-95-million-blockchain-contract-to-trm-labs); [HigherGov](https://www.highergov.com/contract/70US0925C70093522); [bidstats HMRC](https://bidstats.uk/tenders/2024/W36/829882492)
- Compliance vendors' scale: TRM at about $100M ARR (Sep 2026, CEO claim); Elliptic $30M revenue (FY to Mar 2025) with 700+ customers. — [Fortune](https://fortune.com/2026/09/09/trmlabs-valuation/); [Cointelegraph](https://cointelegraph.com/news/nasdaq-ventures-deutsche-bank-back-elliptic-in-120m-funding-round)
- Lending protocol risk: Aave paid $3M (Chaos Labs, 2025). LlamaRisk's 2026 renewal is about 3M GHO plus 5K AAVE. — [The Block](https://www.theblock.co/news/defi/2026-04-06-top-aave-risk-manager-chaos-labs-exits-amid-governance-dispute-396458); [Aave forum](https://governance.aave.com/t/arfc-renew-llamarisk-as-risk-service-provider-epoch-4/24446)
- Institutional market data: Kaiko plus Amberdata serve about 260 institutions. Consolidation (Kaiko–Amberdata, Talos–Coin Metrics) suggests a mature, contested category. — [TechFinitive](https://www.techfinitive.com/inside-kaikos-amberdata-deal-what-crypto-data-consolidation-means-for-institutions/)
- Security monitoring and transaction scanning: Hypernative ($40M Series B, 350+ orgs), Blockaid ($50M Series B), and Chainalysis buying Hexagate. — [The Block](https://www.theblock.co/post/357627/crypto-security-startup-hypernative-series-b); [SecurityWeek](https://www.securityweek.com/blockaid-emerges-from-stealth-with-33-million-investment/); [Cointelegraph](https://cointelegraph.com/news/chainalysis-acquires-web3-security-firm-hexagate)
- On-chain data infrastructure: Allium has 150+ enterprises (Visa, Stripe, Circle). Dune's revenue is about $16M (estimate). — [The Block](https://www.theblock.co/post/405776/blockchain-data-startup-allium-raises-40m-series-b-as-institutional-interest-in-onchain-analytics-grows-fortune); [rfp.wiki](https://www.rfp.wiki/vendors/dune-analytics)

### Inferences
- Label and attribution data at TRM, Elliptic and Chainalysis has the deepest wallets but also the strongest incumbents and certification lock-in. A new vendor without entity labels cannot compete there.
- Security budgets come from loss avoidance and are justified per incident. That is where a technical-depth vendor gets in.

### Gaps
- No per-segment wallet-share data, such as the percentage of a hedge fund's data budget spent on on-chain analytics. No survey found asks this.

---

## Q2. Which segments have evidenced demand for contract-level understanding?

### Takeaway
There is evidenced demand in exchange listing reviews (recognised and mandated, but done in-house with no named vendor), wallets (bought as transaction simulation and scanning), protocols, curators and custodians (bought as bytecode-level real-time monitoring), and token-risk-flag consumers (bought mostly at the free tier). There is no evidence that anyone buys contract explanations as a standalone product.

### Cited Findings
- Listing: Coinbase's review covers "contract code, design and operational risks". The diligence literature focuses on the mint, pause, blacklist or freeze, and upgrade powers, plus admin key, multisig and timelock. It recommends pinning the bytecode hash because proxies can swap code after review. No vendor is named. — [Coincub](https://coincub.com/blog/token-listing-due-diligence/)
- NYDFS requires coin reviews covering technical and cybersecurity risk under an approved listing policy. This is a regulatory reason the review must exist and be documented. — [NYDFS](https://www.dfs.ny.gov/industry_guidance/industry_letters/il20231115_listing_virtual_currencies)
- Bancor rejects any upgradeable token. That is a concrete decision rule driven by contract capability. — [Bancor docs](https://docs.bancor.network/about-bancor-network/resources-for-daos/token-whitelisting-requirements)
- Wallets pay for simulation and scanning: MetaMask, Coinbase Wallet and Privy use Blockaid. Phantom bought Blowfish rather than keep buying from it. — [Privy](https://blog.privy.io/blog/transaction-scanning); [Phantom](https://phantom.com/learn/blog/phantom-acquires-blowfish)
- Monitoring vendors say they work at bytecode level: Hypernative's detection "operates at the bytecode level", and its customers include custodians, asset managers, issuers and TradFi. — [Hypernative](https://hypernative.io/insights/blog/a-new-look-for-hypernative-built-for-the-age-of-institutional-onchain-finance)
- Token-flag API market: GoPlus had more than 15M calls/day. After it went paid, paid B2B volume was "stable", but cumulative paid API revenue is only about $0.5M (estimate). — [CoinDesk](https://www.coindesk.com/research/goplus-security-h1-2026); [RootData](https://www.rootdata.com/Projects/detail/GoPlus%20Security?k=MzgxNw%3D%3D)
- Absent where you might expect it:
  - Elliptic's bank-facing stablecoin issuer due diligence is cluster and flow analysis and does not mention contract functions.
  - LlamaRisk's Aave scope does not list token-contract capability review.
  - Hypernative's Morpho monitoring lists oracle misconfiguration but not upgrade or admin-change checks.

  — [Elliptic](https://www.elliptic.co/media-center/elliptic-sets-industry-milestone-with-the-first-stablecoin-risk-management-suite); [Aave forum](https://governance.aave.com/t/arfc-renew-llamarisk-as-risk-service-provider-epoch-4/24446); [Hypernative/Morpho](https://www.hypernative.io/blog/morpho-integrates-hypernative-to-secure-onchain-lending-for-professional-investors)

### Inferences
- Strongest D-candidate (would pay a new vendor): mid-tier exchanges and custodians doing listing and asset-onboarding reviews. They have a recognised, regulator-mandated, repeated workflow, they check exactly the capabilities ParaLens extracts (mint, blacklist, upgrade, clone/proxy following), and no incumbent vendor is named. The deliverable would be an evidence-backed review file per token, plus upgrade alerts after listing. This is an inference; no purchase was observed.
- Second candidate: vault curators and lending risk providers (LlamaRisk-type) for collateral-asset onboarding and post-listing upgrade monitoring. The budget exists (about $3M/yr per provider at Aave), but it is spent on people and services, not tools.
- Weak candidate: wallets. Large wallets buy from Blockaid or build in-house through acquisition, and GoPlus shows token-flag APIs get commoditised and free-ridden.

### Gaps
- No exchange states which tool it uses for contract review, and no listing team job postings were retrieved. A direct check of Coinbase, Kraken and OKX listing-team postings is needed.
- Whether custodians (Anchorage, BitGo, Fireblocks) buy contract-capability analysis for token support was not found.

---

## Q3. Which segments are satisfied with labels and entity data and would not pay more for deeper understanding?

### Takeaway
Evidence points to government and law enforcement, bank and exchange compliance (KYT and screening), and stablecoin freeze operations. All of them buy attribution, tracing and speed of response. None of the evidence shows them asking for contract or bytecode depth.

### Cited Findings
- The ICE scope is scam screening, tracing, recovery, ransomware and sextortion. TRM's growth engine is "AI-driven crime" investigation. — [The Block](https://www.theblock.co/post/413066/chainalysis-accuses-ice-of-unfairly-steering-95-million-blockchain-contract-to-trm-labs); [Fortune](https://fortune.com/2026/09/09/trmlabs-valuation/)
- Tether's T3 FCU combines TRM tracing with issuer freeze. The bottleneck is attribution and coordination, not code understanding. — [TRM](https://www.trmlabs.com/fr/resources/blog/t3-financial-crime-unit-a-model-for-public-private-disruption-in-the-age-of-stablecoins)
- Elliptic's bank product is address and cluster risk. — [Elliptic](https://www.elliptic.co/media-center/elliptic-sets-industry-milestone-with-the-first-stablecoin-risk-management-suite)
- Hedge funds mostly use derivatives (67%), and the institutional data consolidation is around market and options data. — [TradeSilvania/AIMA](https://www.tradesilvania.com/en/?p=34900); [Cointelegraph](https://cointelegraph.com/news/kaiko-acquires-amberdata-blockchain-data-consolidation)

### Inferences
- Funds that trade through CEX derivatives have no evidenced need for contract-level understanding. DeFi-active funds (43% of traditional hedge funds with exposure plan DeFi expansion) may need protocol and contract risk, but that is unevidenced as spend.
- In compliance, a contract-level signal might be bought as an input to a label vendor (for example, "this is a drainer contract"). That would be a data-licensing play with incumbents, not selling to compliance teams directly. This is an inference.

### Gaps
- Nothing found directly showing that a compliance buyer declined deeper analysis. "Satisfied" is inferred from what they buy.

---

## Q4. What delivery form fits each segment?

### Takeaway
Purchases cluster by delivery form:
- **Investigator UI seats plus services:** government
- **Screening APIs:** compliance, exchanges
- **Real-time alerts tied to automated action:** protocols, curators, custodians, issuers
- **Embedded pre-sign API:** wallets
- **Bulk feeds, SQL and warehouse:** funds, fintechs, data infra
- **Pay-per-call:** agents; real but negligible volume

### Cited Findings
- Government buys forensic software licences plus support (ICE, HMRC, NPCC). — [The Block](https://www.theblock.co/post/413066/chainalysis-accuses-ice-of-unfairly-steering-95-million-blockchain-contract-to-trm-labs); [bidstats](https://bidstats.uk/tenders/2023/W28/802488339)
- Hypernative and Morpho: "alerts tied to automated actions", plus dashboards; the Sentinel role acts on alerts. — [Hypernative/Morpho](https://www.hypernative.io/blog/morpho-integrates-hypernative-to-secure-onchain-lending-for-professional-investors)
- Blockaid is usage-priced and embedded in the wallet signing flow. — [Privy](https://blog.privy.io/blog/transaction-scanning); [yespress](https://yespress.io/blockaid)
- Data infrastructure: Dune is usage-based with custom enterprise plans, and Allium serves enterprises. Nansen's API is $999/month with credits. — [Orb/Dune](https://www.withorb.com/customers/dune); [Nansen](https://api-docs.nansen.ai/reference/pricing)
- Agents: x402 at $0.005–$0.01/call (CoinGecko, Nansen). Agent-linked volume is about $5–11K/month. — [TRM](https://www.trmlabs.com/trm-tech-blog/whos-actually-paying-measuring-ai-agent-payments-onchain)
- Marketplace distribution: Arkham API on AWS and Google Cloud Marketplace. — [rfp.wiki/Arkham](https://www.rfp.wiki/crypto/digital-assets-nfts/crypto-data-analytics-market-risk/the-block/arkham-intelligence)

### Inferences
- Likely ParaLens form factors by fit:
  - **Listing and onboarding teams:** a per-token evidence report plus post-listing upgrade and admin-change alerts (webhook).
  - **Curators and risk providers:** an alerts API covering collateral contract upgrades and capability changes.
  - **Agents:** x402 per-call (keep it, but do not plan revenue on it).
- A one-off explanation page has no evidenced buyer. Recurring revenue in the evidence comes from monitoring, screening or seats.

### Gaps
- No public price points for alerting or monitoring products (Hypernative, Hexagate) or for listing-review tooling. Primary interviews or quotes are needed.
