#!/usr/bin/env node
/**
 * Build ethereum_v1.yaml registry candidates from:
 *   1. eth-labels.com (Etherscan labels — https://github.com/dawsbot/eth-labels)
 *   2. config/protocol_registry.json (curated protocol bundles)
 *   3. config/stablecoins.json (manual stablecoin list)
 *
 * Data policy (mirrors src/registry/ethereum_v1.yaml):
 * - Singleton contracts, factories, routers, settlement, canonical pools, major assets.
 * - Not every AMM pool, CEX wallet, oracle, or strategy vault.
 *
 * Usage:
 *   node config/fetch_eth_labels.js   # refresh eth-labels cache (~94k accounts, ~49k tokens)
 *   node config/index.js              # filter into registry candidates
 *   node config/index.js --fetch      # fetch eth-labels then filter
 *
 * Outputs:
 *   config/registry_contract_candidates.yaml
 *   config/registry_asset_candidates.yaml
 *   config/registry_filter_summary.json
 */

const fs = require('fs');
const path = require('path');
const { spawnSync } = require('child_process');

const ROOT = path.join(__dirname, '..');
const REGISTRY_YAML = path.join(ROOT, 'src/registry/ethereum_v1.yaml');
const PROTOCOL_REGISTRY = path.join(__dirname, 'protocol_registry.json');
const STABLECOINS = path.join(__dirname, 'stablecoins.json');
const ETH_LABELS_DIR = path.join(__dirname, 'eth_labels');
const ETH_LABELS_ACCOUNTS = path.join(ETH_LABELS_DIR, 'ethereum_accounts.json');
const ETH_LABELS_TOKENS = path.join(ETH_LABELS_DIR, 'ethereum_tokens.json');

const CHAIN_ID = 1;

// ─────────────────────────────────────────────
// PROTOCOL ID ALIASES (protocol_registry → ethereum_v1.yaml)
// ─────────────────────────────────────────────

const PROTOCOL_ID_MAP = {
    '0x_protocol': '0x',
    curve_fi: 'curve',
    maker_mcd: 'maker',
    gnosis_safe: 'safe',
    openocean: 'openocean',
    kyberswap: 'kyberswap',
    paraswap: 'paraswap',
    sushiswap: 'sushiswap',
    pancakeswap_v3: 'pancakeswap_v3',
    ekubo_protocol: 'ekubo',
    convex_finance: 'convex',
    aura_finance: 'aura',
    frax_eth: 'frax',
    metamask_swap: 'metamask_swap',
    crypto_com: 'crypto_com',
    wormhole: 'wormhole',
    hop_protocol: 'hop',
    celer_network: 'celer',
    connext: 'connext',
    synapse: 'synapse',
    axelar: 'axelar',
    ether_fi: 'etherfi',
    eigenlayer: 'eigenlayer',
    kelp_dao: 'kelp',
    renzo: 'renzo',
    liquity: 'liquity',
    morpho: 'morpho',
    spark: 'spark',
    pendle: 'pendle',
    euler: 'euler',
    gmx: 'gmx',
    dydx: 'dydx',
    synthetix: 'synthetix',
    yearn: 'yearn',
    beefy: 'beefy',
    gelato: 'gelato',
    chainlink: 'chainlink',
    rarible: 'rarible',
    sudoswap: 'sudoswap',
    opensea: 'seaport',
    maverick: 'maverick',
    ambient: 'ambient',
    balancer_v3: 'balancer_v3',
};

// Issuer protocol for stablecoin asset_relations
const STABLECOIN_PROTOCOL = {
    USDC: 'circle',
    USDT: 'tether',
    DAI: 'maker',
    FRAX: 'frax',
    BUSD: 'binance',
    USDP: 'paxos',
    PYUSD: 'paypal',
    LUSD: 'liquity',
    MIM: 'abracadabra',
    GHO: 'aave',
};

// eth-labels label slugs → registry filter category
const LABEL_SLUG_TO_CATEGORY = {
    '1inch': 'Aggregator',
    '0x-protocol': 'Aggregator',
    'paraswap': 'Aggregator',
    'cow-protocol': 'Aggregator',
    'kyberswap': 'Aggregator',
    'openocean': 'Aggregator',
    'metamask': 'Aggregator',
    uniswap: 'DexRouter',
    'curve-fi': 'DexRouter',
    'curve-finance': 'DexRouter',
    sushiswap: 'DexRouter',
    balancer: 'DexRouter',
    'balancer-v2': 'DexRouter',
    pancakeswap: 'DexRouter',
    dodo: 'DexRouter',
    bancor: 'DexRouter',
    ambient: 'DexRouter',
    maverick: 'DexRouter',
    ekubo: 'DexRouter',
    dex: 'DexRouter',
    amm: 'DexRouter',
    aave: 'Lending',
    compound: 'Lending',
    maker: 'Lending',
    morpho: 'Lending',
    spark: 'Lending',
    euler: 'Lending',
    liquity: 'Lending',
    goldfinch: 'Lending',
    'across-protocol': 'Bridge',
    stargate: 'Bridge',
    wormhole: 'Bridge',
    'hop-protocol': 'Bridge',
    synapse: 'Bridge',
    'celer-network': 'Bridge',
    connext: 'Bridge',
    axelar: 'Bridge',
    opensea: 'NftMarketplace',
    blur: 'NftMarketplace',
    looksrare: 'NftMarketplace',
    sudoswap: 'NftMarketplace',
    lido: 'Lst',
    'rocket-pool': 'Lst',
    'ether-fi': 'Lst',
    'kelp-dao': 'Lst',
    renzo: 'Lst',
    eigenlayer: 'Infra',
    yearn: 'Vault',
    pendle: 'Vault',
    'convex-finance': 'Vault',
    gmx: 'Perps',
    dydx: 'Perps',
    synthetix: 'Perps',
    permit2: 'Infra',
    'gnosis-safe': 'Infra',
    ens: 'Infra',
    defi: 'DexRouter',
};

const CEX_LABEL_SLUGS = new Set([
    'binance', 'coinbase', 'kraken', 'okx', 'bybit', 'bitfinex', 'huobi', 'gate-io',
    'kucoin', 'mexc', 'bitget', 'gemini', 'bitstamp', 'crypto-com', 'upbit', 'alpaca',
    'alameda-research', 'anchorage', 'anchorage-digital', 'alphapo', 'bitpanda',
]);

const SKIP_LABEL_SLUGS = new Set([
    'burn', 'genesis', 'blocked', 'old-contract', 'airdrop-hunter', 'airdrop-distributor',
    'phishing', 'exploit', 'hack', 'scam', 'tornado-cash', 'ofac-sanctioned',
]);

const STABLECOIN_LABEL_SLUGS = new Set([
    'stablecoin', 'algorithmic-stablecoin', 'usd-stablecoin', 'stablecoins',
]);

const NAMETAG_PROTOCOL_PATTERNS = [
    [/uniswap v4/i, 'uniswap_v4'],
    [/uniswap v3/i, 'uniswap_v3'],
    [/uniswap v2/i, 'uniswap_v2'],
    [/uniswap/i, 'uniswap_v3'],
    [/curve/i, 'curve'],
    [/aave v3|aave: pool v3|pool v3/i, 'aave_v3'],
    [/aave v2|lending pool v2/i, 'aave_v2'],
    [/aave/i, 'aave_v3'],
    [/compound iii|comet/i, 'compound_v3'],
    [/compound/i, 'compound_v2'],
    [/maker|mcd vat/i, 'maker'],
    [/morpho/i, 'morpho'],
    [/spark/i, 'spark'],
    [/pendle/i, 'pendle'],
    [/1inch/i, '1inch'],
    [/0x:/i, '0x'],
    [/cow protocol|gpv2/i, 'cow_protocol'],
    [/paraswap|velora/i, 'paraswap'],
    [/kyberswap/i, 'kyberswap'],
    [/balancer v3/i, 'balancer_v3'],
    [/balancer/i, 'balancer_v2'],
    [/sushiswap|sushi swap/i, 'sushiswap'],
    [/pancakeswap/i, 'pancakeswap_v3'],
    [/stargate/i, 'stargate'],
    [/across/i, 'across'],
    [/wormhole/i, 'wormhole'],
    [/hop protocol/i, 'hop'],
    [/lido/i, 'lido'],
    [/rocket pool/i, 'rocket_pool'],
    [/euler/i, 'euler'],
    [/liquity/i, 'liquity'],
    [/yearn/i, 'yearn'],
    [/convex/i, 'convex'],
    [/gmx/i, 'gmx'],
    [/dydx/i, 'dydx'],
    [/blur/i, 'blur'],
    [/looksrare/i, 'looksrare'],
    [/opensea|seaport/i, 'seaport'],
    [/ens:/i, 'ens'],
    [/safe:/i, 'safe'],
    [/permit2/i, 'permit2'],
    [/ekubo/i, 'ekubo'],
    [/crypto\.com/i, 'crypto_com'],
    [/pancake/i, 'pancakeswap_v3'],
];

// Categories we never emit (CEX wallets are out of registry scope)
const SKIP_CATEGORIES = new Set(['CEX']);

// Infra protocols allowed through the infra gate
const INFRA_PROTOCOL_ALLOW = new Set(['permit2', 'gnosis_safe', 'ens']);

const TOKEN_SYMBOLS = new Set([
    'eth', 'weth', 'usdc', 'usdt', 'dai', 'wbtc', 'link', 'snx', 'mkr', 'uni',
    'yfi', 'crv', 'cvx', 'bal', 'comp', 'aave', 'sushi', 'cake', 'frax', 'lusd',
    'susd', 'tusd', 'busd', 'gusd', 'steth', 'wsteth', 'reth', 'cbeth', 'steth',
]);

// ─────────────────────────────────────────────
// LABEL NORMALIZATION
// ─────────────────────────────────────────────

const normalize = (str) =>
    (str || '')
        .toLowerCase()
        .replace(/["']/g, '')
        .replace(/[^a-z0-9\s/]/g, ' ')
        .replace(/\s+/g, ' ')
        .trim();

const checksumAddress = (addr) => {
    const hex = (addr || '').toLowerCase().replace(/^0x/, '');
    if (!/^[0-9a-f]{40}$/.test(hex)) return addr;
    return `0x${hex}`;
};

// ─────────────────────────────────────────────
// EXISTING REGISTRY INDEX (from ethereum_v1.yaml)
// ─────────────────────────────────────────────

function loadExistingRegistry(yamlText) {
    const contractAddresses = new Set();
    const assetAddresses = new Set();
    const protocolByAddress = new Map();

    const contractBlocks = yamlText.split(/^  - address:/m).slice(1);
    for (const block of contractBlocks) {
        const addrMatch = block.match(/^\s*"(0x[a-fA-F0-9]+)"/);
        if (!addrMatch) continue;
        const addr = addrMatch[1].toLowerCase();
        contractAddresses.add(addr);
        const protocolMatch = block.match(/protocol:\s*"([^"]+)"/);
        if (protocolMatch) protocolByAddress.set(addr, protocolMatch[1]);
    }

    const assetRe = /asset:\s*"(0x[a-fA-F0-9]+)"/gi;
    let m;
    while ((m = assetRe.exec(yamlText))) {
        assetAddresses.add(m[1].toLowerCase());
    }

    return { contractAddresses, assetAddresses, protocolByAddress };
}

// ─────────────────────────────────────────────
// ROLE INFERENCE
// ─────────────────────────────────────────────

// Protocol-specific label gates (run before category gates)
const PROTOCOL_LABEL_GATES = {
    '0x_protocol': (text) => /\bexchange proxy\b/.test(text),
    gnosis_safe: (text) => /\b1\.3\.0\b/.test(text),
    yearn: (text) =>
        /\b(v3 registry|release registry|factory vault registry|4626 router|curve lp factory)\b/.test(
            text,
        ),
    convex_finance: (text) => /\bbooster\b/.test(text) && !/\bowner\b/.test(text),
    pendle: (text) => !/\bstatic\b/.test(text),
    sushiswap: (text) => !/\b(furo|trident)\b/.test(text),
};

const ROLE_PATTERNS = [
    [/entry\s*point|entrypoint/, 'EntryPoint'],
    [/\bbundler\b/, 'Router'],
    [/\bposition manager\b/, 'PositionManager'],
    [/\bpool manager\b/, 'Manager'],
    [/\buniversal router\b/, 'Router'],
    [/\baggregation router\b|\brouter\b|\broute processor\b/, 'Router'],
    [/\bsettlement\b/, 'Settlement'],
    [/\bexchange proxy\b|\bexchange v\d\b/, 'Aggregator'],
    [/\baugustus\b/, 'Aggregator'],
    [/\bmarketplace\b|\bseaport\b|\bwyvern exchange\b|\bexchange v2\b/, 'Marketplace'],
    [/\bspoke pool\b|\bhub pool\b|\bbridge\b|\btoken messenger\b|\bdepository\b/, 'Bridge'],
    [/\blending pool\b|\bpool v\d\b|\bcomet\b|\bsparklend\b|\bmorpho blue\b/, 'LendingPool'],
    [/\bcomptroller\b|\baddress provider\b|\bpool registry\b|\bregistry\b/, 'Manager'],
    [/\bgateway\b/, 'Gateway'],
    [/\bfactory\b/, 'Factory'],
    [/\bwithdrawal queue\b/, 'WithdrawalQueue'],
    [/\bwsteth\b|\bsteth token\b/, 'LiquidStakingToken'],
    [/\bwrapped\b.*\btoken\b|\bweth\b/, 'Wrapper'],
    [/\b3pool\b|\btripool\b|\btricrypto\b|\bsteth pool\b/, 'Pool'],
    [/\bvault\b/, 'Vault'],
    [/\bperpetual proxy\b/, 'Manager'],
];

const CATEGORY_DEFAULT_ROLE = {
    Aggregator: 'Aggregator',
    DexRouter: 'Router',
    Lending: 'LendingPool',
    Bridge: 'Bridge',
    NftMarketplace: 'Marketplace',
    Lst: 'LiquidStakingToken',
    Vault: 'Vault',
    Perps: 'Manager',
    Infra: 'Manager',
};

function inferRole(label, category) {
    const text = normalize(label);
    for (const [pattern, role] of ROLE_PATTERNS) {
        if (pattern.test(text)) return role;
    }
    return CATEGORY_DEFAULT_ROLE[category] || 'Unknown';
}

function inferVersion(label) {
    const text = normalize(label);
    const v = text.match(/\bv\s*(\d+(?:\.\d+)?)\b/);
    if (v) return v[1];
    const named = text.match(/\brouter\s+(\d+)\b/);
    if (named) return named[1];
    return null;
}

function mapProtocolId(registryId, label) {
    const normalizedLabel = normalize(label);
    if (registryId === 'cow_protocol' && /\beth flow\b/.test(normalizedLabel)) {
        return 'cow';
    }
    if (registryId === 'opensea' && /\bseaport\b/.test(normalizedLabel)) {
        return 'seaport';
    }
    return PROTOCOL_ID_MAP[registryId] || registryId;
}

// ─────────────────────────────────────────────
// FILTERING HEURISTICS (category-aware)
// ─────────────────────────────────────────────

const GLOBAL_REJECT =
    /\b(adapter|oracle|data provider|configurator|admin|reward|govern|deprecated|multicall|multisig|treasury|escrow|impl|blueprint|sampler|relayer|allowance holder|settler|meta\s*txn|timelock|governance|staking|vesting|claimer|distributor|emitter|strategy|harvester|zap|helper|util|library|module|facet|beacon|initializer|migration|testnet|mock|faucet|price feed|aggregator v3|proxy admin|implementation|logic|interest rate|incentives|ui pool|ui incentive|emission|aeth|debt token|atoken|stable debt|variable debt|sorted troves|active pool|old borrower|old sorted|margin position|erc721|insurance fund|booster owner|rewards|claim zap|staking proxy)\b/;

const EXECUTION_ACCEPT =
    /\b(router|universal router|settlement|aggregation router|exchange proxy|augustus|paraswap|pool manager|position manager|permit2|ekubo|core)\b/;

const LENDING_ACCEPT =
    /\b(lending pool|pool v\d|comet|comptroller|gateway|pool provider|pool registry|address provider|vat|sparklend|morpho blue|morpho:|metamorpho|bundler|evault factory|ethereum vault connector|borrower operations|swapper|swap periphery)\b/;

const BRIDGE_ACCEPT =
    /\b(spoke pool|hub pool|token messenger|depository|router\.sol|routereth|bridge|gateway)\b/;

const BRIDGE_REJECT =
    /\b(adapter|oft|composer|ultra light|light node|oracle|relayer|counterpart)\b/;

const NFT_ACCEPT =
    /\b(seaport|marketplace|exchange v\d|wyvern exchange|blur|looksrare|x2y2|sudoswap)\b/;

const LST_ACCEPT =
    /\b(steth|wsteth|reth|cbeth|withdrawal queue|liquid staking|deposit pool)\b/;

const VAULT_ACCEPT =
    /\b(registry|factory|deployer|router|gauge registry|market factory|debt allocator|4626 router)\b/;

const VAULT_REJECT =
    /\b(ycrv|ytoken|\/|yvault|strategy|rewards|staking|zap|booster|cvx|vault v\d|: vault|: y)\b/i;

const INFRA_ACCEPT =
    /\b(permit2|proxy factory|singleton|multi send|registry|registrar|reverse registrar)\b/;

const CANONICAL_POOL =
    /\b(3pool|tripool|tricrypto|steth pool|eth steth|dai usdc usdt)\b/;

const hasPoolWeights = (text) => /\b\d{1,3}\s+\d{1,3}\b/.test(text);

const isLiquidityPair = (text) => {
    const words = text.split(' ').filter((w) => w.length > 0 && w.length <= 8);
    return words.filter((w) => TOKEN_SYMBOLS.has(w)).length >= 2;
};

const isPoolInstance = (text) => {
    const n = normalize(text);
    if (CANONICAL_POOL.test(n)) return false;
    if (/\b(pair|lp token|liquidity token|amm pool|swap pool)\b/.test(n)) return true;
    if (/\b\w+\s*\/\s*\w+\b/.test(text) && !CANONICAL_POOL.test(n)) return true;
    return isLiquidityPair(n) || hasPoolWeights(n);
};

function labelForProtocol(protocol, address) {
    const target = address.toLowerCase();
    for (const [label, addr] of Object.entries(protocol.labels || {})) {
        if ((addr || '').toLowerCase() === target) return label;
    }
    return protocol.name || protocol.id;
}

// ─────────────────────────────────────────────
// ETH-LABELS INGESTION
// ─────────────────────────────────────────────

function loadEthLabels() {
    if (!fs.existsSync(ETH_LABELS_ACCOUNTS)) {
        return { accounts: [], tokens: [], loaded: false };
    }
    const accounts = JSON.parse(fs.readFileSync(ETH_LABELS_ACCOUNTS, 'utf8'));
    const tokens = fs.existsSync(ETH_LABELS_TOKENS)
        ? JSON.parse(fs.readFileSync(ETH_LABELS_TOKENS, 'utf8'))
        : [];
    return { accounts, tokens, loaded: true };
}

const GENERIC_LABEL_SLUGS = new Set([
    'defi', 'dex', 'bridge', 'lending', 'vaults', 'deprecated', 'charity', 'gaming',
    'payments', 'donate', 'bridge', 'router', 'token-sale', 'ico-wallets', 'analytics',
    'infrastructure', 'infra', 'services', 'tools', 'wallet', 'multisig',
]);

function inferProtocolFromNameTag(nameTag, labelSlug) {
    const text = nameTag || '';
    for (const [pattern, protocolId] of NAMETAG_PROTOCOL_PATTERNS) {
        if (pattern.test(text)) return protocolId;
    }
    if (GENERIC_LABEL_SLUGS.has(labelSlug)) return 'unknown';
    if (PROTOCOL_ID_MAP[labelSlug]) return PROTOCOL_ID_MAP[labelSlug];
    if (LABEL_SLUG_TO_CATEGORY[labelSlug]) {
        return labelSlug.replace(/-/g, '_');
    }
    return 'unknown';
}

function inferCategoryFromNameTag(nameTag) {
    const text = normalize(nameTag);
    if (!text || text.startsWith('null ')) return null;
    if (/\b(aggregation router|augustus|exchange proxy|exchange v\d|openocean)\b/.test(text)) {
        return 'Aggregator';
    }
    if (LENDING_ACCEPT.test(text)) return 'Lending';
    if (BRIDGE_ACCEPT.test(text)) return 'Bridge';
    if (NFT_ACCEPT.test(text)) return 'NftMarketplace';
    if (LST_ACCEPT.test(text)) return 'Lst';
    if (VAULT_ACCEPT.test(text) && !VAULT_REJECT.test(text)) return 'Vault';
    if (EXECUTION_ACCEPT.test(text) || /\b(factory|vault|address provider|pool registry)\b/.test(text)) {
        return 'DexRouter';
    }
    return null;
}

function resolveEthLabelCategory(labelSlug, nameTag) {
    if (LABEL_SLUG_TO_CATEGORY[labelSlug]) return LABEL_SLUG_TO_CATEGORY[labelSlug];
    return inferCategoryFromNameTag(nameTag);
}

function scoreEthLabelRow(row) {
    let score = 0;
    if (row.nameTag && !row.nameTag.startsWith('Null:')) score += 10;
    score += Math.min((row.nameTag || '').length, 80);
    if (LABEL_SLUG_TO_CATEGORY[row.label]) score += 25;
    if (SKIP_LABEL_SLUGS.has(row.label)) score -= 200;
    if (CEX_LABEL_SLUGS.has(row.label)) score -= 200;
    return score;
}

function pickBestEthLabelRows(accounts) {
    const byAddress = new Map();
    for (const row of accounts) {
        if (row.chainId !== CHAIN_ID) continue;
        const addr = (row.address || '').toLowerCase();
        if (!addr || !addr.startsWith('0x')) continue;

        const existing = byAddress.get(addr);
        if (!existing || scoreEthLabelRow(row) > scoreEthLabelRow(existing)) {
            byAddress.set(addr, row);
        }
    }
    return byAddress;
}

function ethLabelsToSources(accounts) {
    const sources = [];
    const byAddress = pickBestEthLabelRows(accounts);

    for (const [addr, row] of byAddress) {
        const nameTag = row.nameTag || '';
        if (!nameTag || nameTag.startsWith('Null:')) continue;
        if (CEX_LABEL_SLUGS.has(row.label) || SKIP_LABEL_SLUGS.has(row.label)) continue;

        const category = resolveEthLabelCategory(row.label, nameTag);
        if (!category || SKIP_CATEGORIES.has(category)) continue;

        const protocolId = inferProtocolFromNameTag(nameTag, row.label);
        if (protocolId === 'unknown') continue;

        sources.push({
            id: protocolId,
            category,
            address: addr,
            label: nameTag,
            data_source: 'eth-labels',
            label_slug: row.label,
        });
    }
    return sources;
}

function protocolRegistryToSources(protocolRegistry) {
    const sources = [];
    for (const protocol of protocolRegistry.protocols) {
        if (SKIP_CATEGORIES.has(protocol.category)) continue;
        for (const address of protocol.contracts) {
            sources.push({
                id: protocol.id,
                category: protocol.category,
                address: address.toLowerCase(),
                label: labelForProtocol(protocol, address),
                data_source: 'protocol_registry',
            });
        }
    }
    return sources;
}

const KNOWN_STABLE_SYMBOLS = new Set([
    ...Object.keys(STABLECOIN_PROTOCOL),
    'USDE', 'CRVUSD', 'SUSD', 'GUSD', 'HUSD', 'MUSD', 'USDS', 'FDUSD', 'EURC', 'PYUSD',
    'USDD', 'DOLA', 'ALUSD', 'EURS', 'EURA', 'CUSD', 'CEUR', 'MIMATIC',
]);

function isEthLabelsStablecoin(token) {
    const sym = (token.symbol || '').toUpperCase();
    if (!sym || sym.length > 12) return false;
    return KNOWN_STABLE_SYMBOLS.has(sym);
}

function buildAssetCandidateFromEthLabel(token) {
    const sym = (token.symbol || '').toUpperCase();
    return {
        asset: checksumAddress(token.address),
        chain_id: CHAIN_ID,
        relation: 'KnownStableUsd',
        protocol: STABLECOIN_PROTOCOL[sym] || (token.label || 'unknown').replace(/-/g, '_'),
        underlying: ['usd'],
        valid_from_block: 0,
        source: 'Curated',
        confidence: 'Medium',
        source_note: `${sym || token.name} (eth-labels: ${token.label}).`,
        _meta: {
            symbol: sym,
            name: token.name,
            data_source: 'eth-labels',
        },
    };
}

function passesCategoryGate(category, label, protocolId) {
    const text = normalize(label);

    if (GLOBAL_REJECT.test(text)) return false;

    const protocolGate = PROTOCOL_LABEL_GATES[protocolId];
    if (protocolGate && !protocolGate(text)) return false;

    switch (category) {
        case 'Aggregator':
            return EXECUTION_ACCEPT.test(text);
        case 'DexRouter':
            if (isPoolInstance(label)) return CANONICAL_POOL.test(text);
            return (
                EXECUTION_ACCEPT.test(text) ||
                /\b(factory|vault|address provider|pool registry)\b/.test(text) ||
                CANONICAL_POOL.test(text)
            );
        case 'Lending':
            return LENDING_ACCEPT.test(text);
        case 'Bridge':
            return BRIDGE_ACCEPT.test(text) && !BRIDGE_REJECT.test(text);
        case 'NftMarketplace':
            return NFT_ACCEPT.test(text);
        case 'Lst':
            return LST_ACCEPT.test(text);
        case 'Vault':
            if (VAULT_REJECT.test(text)) return false;
            return VAULT_ACCEPT.test(text);
        case 'Perps':
            return (
                /\b(perpetual proxy|clearing house|exchange)\b/.test(text) &&
                !/\b(margin position|solo margin|liquidation)\b/.test(text)
            );
        case 'Infra':
            if (!INFRA_PROTOCOL_ALLOW.has(protocolId)) return false;
            return INFRA_ACCEPT.test(text);
        default:
            return false;
    }
}

function scoreCandidate({ category, role, label, protocolId }) {
    let score = 0;
    const text = normalize(label);

    const categoryWeight = {
        Aggregator: 100,
        DexRouter: 95,
        Lending: 85,
        Bridge: 80,
        NftMarketplace: 70,
        Lst: 65,
        Vault: 50,
        Perps: 40,
        Infra: 45,
    };
    score += categoryWeight[category] || 0;

    const roleWeight = {
        Router: 30,
        Aggregator: 30,
        Settlement: 28,
        LendingPool: 25,
        Bridge: 22,
        Factory: 20,
        Manager: 15,
        Marketplace: 18,
        Pool: 12,
        Gateway: 10,
        LiquidStakingToken: 15,
        PositionManager: 18,
    };
    score += roleWeight[role] || 5;

    if (/\b(v\d|universal router|aggregation router v6|pool v3|gpv2)\b/.test(text)) {
        score += 8;
    }
    if (/\b(old|deprecated|v0|v1)\b/.test(text) && !/\b(factory|registry)\b/.test(text)) {
        score -= 15;
    }
    if (protocolId === 'uniswap_v3' && /\buniswap v4\b/.test(text)) {
        score += 5;
    }

    return score;
}

// ─────────────────────────────────────────────
// CANDIDATE BUILDERS
// ─────────────────────────────────────────────

function buildContractCandidate(source, address, label) {
    const role = inferRole(label, source.category);
    const version = inferVersion(label);
    const mappedProtocol = mapProtocolId(source.id, label);
    const score = scoreCandidate({
        category: source.category,
        role,
        label,
        protocolId: source.id,
    }) + (source.data_source === 'eth-labels' ? 3 : 0);

    return {
        address: checksumAddress(address),
        chain_id: CHAIN_ID,
        protocol: mappedProtocol,
        ...(version ? { version } : {}),
        role,
        valid_from_block: 0,
        source: 'Curated',
        confidence: score >= 120 ? 'High' : score >= 90 ? 'Medium' : 'Low',
        source_note: label,
        _meta: {
            score,
            registry_id: source.id,
            registry_category: source.category,
            label,
            data_source: source.data_source,
            ...(source.label_slug ? { label_slug: source.label_slug } : {}),
        },
    };
}

function buildAssetCandidate(stable) {
    const addr = stable.contract_address.toLowerCase();
    return {
        asset: checksumAddress(stable.contract_address),
        chain_id: CHAIN_ID,
        relation: 'KnownStableUsd',
        protocol: STABLECOIN_PROTOCOL[stable.symbol] || stable.symbol.toLowerCase(),
        underlying: ['usd'],
        valid_from_block: 0,
        source: 'Curated',
        confidence: 'High',
        source_note: `${stable.symbol} (${stable.type}).`,
        _meta: {
            symbol: stable.symbol,
            decimals: stable.decimals,
            type: stable.type,
        },
    };
}

// ─────────────────────────────────────────────
// YAML RENDERING
// ─────────────────────────────────────────────

function yamlQuote(value) {
    return `"${String(value).replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"`;
}

function renderContractCandidates(candidates) {
    const lines = [
        '# Contract candidates for ethereum_v1.yaml — human review required.',
        '# Generated by config/index.js from eth-labels + protocol_registry.json',
        `# ${candidates.length} entries (sorted by score desc)`,
        '',
        'contracts:',
    ];

    for (const c of candidates) {
        lines.push(`  - address: ${yamlQuote(c.address)}`);
        lines.push(`    chain_id: ${c.chain_id}`);
        lines.push(`    protocol: ${yamlQuote(c.protocol)}`);
        if (c.version) lines.push(`    version: ${yamlQuote(c.version)}`);
        lines.push(`    role: ${yamlQuote(c.role)}`);
        lines.push(`    valid_from_block: ${c.valid_from_block}`);
        lines.push(`    source: ${yamlQuote(c.source)}`);
        lines.push(`    confidence: ${yamlQuote(c.confidence)}`);
        lines.push(`    source_note: ${yamlQuote(c.source_note)}`);
        lines.push(`    # score=${c._meta.score} category=${c._meta.registry_category} id=${c._meta.registry_id} src=${c._meta.data_source}`);
    }
    lines.push('');
    return lines.join('\n');
}

function renderAssetCandidates(candidates) {
    const lines = [
        '# Asset relation candidates for ethereum_v1.yaml — human review required.',
        '# Generated by config/index.js from stablecoins.json + eth-labels tokens',
        `# ${candidates.length} entries`,
        '',
        'asset_relations:',
    ];

    for (const a of candidates) {
        lines.push(`  - asset: ${yamlQuote(a.asset)}`);
        lines.push(`    chain_id: ${a.chain_id}`);
        lines.push(`    relation: ${yamlQuote(a.relation)}`);
        lines.push(`    protocol: ${yamlQuote(a.protocol)}`);
        lines.push(`    underlying: [${a.underlying.map(yamlQuote).join(', ')}]`);
        lines.push(`    valid_from_block: ${a.valid_from_block}`);
        lines.push(`    source: ${yamlQuote(a.source)}`);
        lines.push(`    confidence: ${yamlQuote(a.confidence)}`);
        lines.push(`    source_note: ${yamlQuote(a.source_note)}`);
    }
    lines.push('');
    return lines.join('\n');
}

function stripMeta(entry) {
    const { _meta, ...rest } = entry;
    return rest;
}

// ─────────────────────────────────────────────
// MAIN
// ─────────────────────────────────────────────

function main() {
    const registryYaml = fs.readFileSync(REGISTRY_YAML, 'utf8');
    const protocolRegistry = JSON.parse(fs.readFileSync(PROTOCOL_REGISTRY, 'utf8'));
    const stablecoins = JSON.parse(fs.readFileSync(STABLECOINS, 'utf8'));
    const ethLabels = loadEthLabels();

    if (!ethLabels.loaded) {
        console.warn(
            'Warning: eth-labels cache missing. Run: node config/fetch_eth_labels.js',
        );
    }

    const existing = loadExistingRegistry(registryYaml);

    const allSources = [
        ...ethLabelsToSources(ethLabels.accounts),
        ...protocolRegistryToSources(protocolRegistry),
    ];

    const contractCandidates = [];
    const skipped = {
        already_present: 0,
        category_skip: 0,
        filter_reject: 0,
        duplicate_address: 0,
    };
    const bestByAddress = new Map();

    for (const source of allSources) {
        const addr = source.address.toLowerCase();
        if (existing.contractAddresses.has(addr)) {
            skipped.already_present += 1;
            continue;
        }

        if (!passesCategoryGate(source.category, source.label, source.id)) {
            skipped.filter_reject += 1;
            continue;
        }

        const candidate = buildContractCandidate(source, source.address, source.label);
        if (candidate.role === 'Unknown') {
            skipped.filter_reject += 1;
            continue;
        }

        const prev = bestByAddress.get(addr);
        if (prev && prev._meta.score >= candidate._meta.score) {
            skipped.duplicate_address += 1;
            continue;
        }
        if (prev) skipped.duplicate_address += 1;
        bestByAddress.set(addr, candidate);
    }

    contractCandidates.push(...bestByAddress.values());

    contractCandidates.sort((a, b) => {
        const ds = b._meta.score - a._meta.score;
        if (ds !== 0) return ds;
        return a.protocol.localeCompare(b.protocol) || a.address.localeCompare(b.address);
    });

    const capped = [];
    const capKeyCount = new Map();
    const CAP_PER_PROTOCOL_ROLE = 3;
    const MIN_SCORE = 88;
    for (const candidate of contractCandidates) {
        if (candidate._meta.score < MIN_SCORE) continue;
        const key = `${candidate.protocol}:${candidate.role}`;
        const used = capKeyCount.get(key) || 0;
        if (used >= CAP_PER_PROTOCOL_ROLE) continue;
        capKeyCount.set(key, used + 1);
        capped.push(candidate);
    }
    contractCandidates.length = 0;
    contractCandidates.push(...capped);

    const assetSeen = new Set();
    const assetCandidates = [];

    for (const stable of stablecoins.stablecoins || []) {
        const addr = stable.contract_address.toLowerCase();
        if (existing.assetAddresses.has(addr) || assetSeen.has(addr)) continue;
        assetSeen.add(addr);
        assetCandidates.push(buildAssetCandidate(stable));
    }

    for (const token of ethLabels.tokens) {
        if (token.chainId !== CHAIN_ID) continue;
        const addr = (token.address || '').toLowerCase();
        if (!addr || existing.assetAddresses.has(addr) || assetSeen.has(addr)) continue;
        if (!isEthLabelsStablecoin(token)) continue;
        assetSeen.add(addr);
        assetCandidates.push(buildAssetCandidateFromEthLabel(token));
    }

    assetCandidates.sort((a, b) =>
        (a._meta.symbol || '').localeCompare(b._meta.symbol || ''),
    );

    const bySource = contractCandidates.reduce((acc, c) => {
        const src = c._meta.data_source || 'unknown';
        acc[src] = (acc[src] || 0) + 1;
        return acc;
    }, {});

    const summary = {
        generated_at: new Date().toISOString(),
        existing_registry: {
            contract_addresses: existing.contractAddresses.size,
            asset_addresses: existing.assetAddresses.size,
        },
        eth_labels: {
            loaded: ethLabels.loaded,
            accounts: ethLabels.accounts.length,
            tokens: ethLabels.tokens.length,
            unique_addresses: pickBestEthLabelRows(ethLabels.accounts).size,
        },
        protocol_registry: {
            protocols: protocolRegistry.protocols.length,
            total_contracts: protocolRegistry.protocols.reduce(
                (n, p) => n + p.contracts.length,
                0,
            ),
        },
        filtering: {
            contract_candidates: contractCandidates.length,
            asset_candidates: assetCandidates.length,
            candidates_by_source: bySource,
            skipped,
        },
        top_contract_candidates: contractCandidates.slice(0, 25).map((c) => ({
            address: c.address,
            protocol: c.protocol,
            role: c.role,
            score: c._meta.score,
            label: c._meta.label,
            source: c._meta.data_source,
        })),
        candidates_by_category: contractCandidates.reduce((acc, c) => {
            const cat = c._meta.registry_category;
            acc[cat] = (acc[cat] || 0) + 1;
            return acc;
        }, {}),
        candidates_by_protocol: contractCandidates.reduce((acc, c) => {
            acc[c.protocol] = (acc[c.protocol] || 0) + 1;
            return acc;
        }, {}),
        stablecoins_missing: assetCandidates.map((a) => a._meta.symbol || a._meta.name),
    };

    const contractYaml = renderContractCandidates(contractCandidates);
    const assetYaml = renderAssetCandidates(assetCandidates);

    fs.writeFileSync(path.join(__dirname, 'registry_contract_candidates.yaml'), contractYaml);
    fs.writeFileSync(path.join(__dirname, 'registry_asset_candidates.yaml'), assetYaml);
    fs.writeFileSync(
        path.join(__dirname, 'registry_filter_summary.json'),
        JSON.stringify(
            {
                ...summary,
                contract_candidates: contractCandidates.map(stripMeta),
                asset_candidates: assetCandidates.map(stripMeta),
            },
            null,
            2,
        ),
    );

    console.log('Registry filter complete');
    console.log(`  Existing contracts in ethereum_v1.yaml: ${existing.contractAddresses.size}`);
    console.log(`  eth-labels accounts ingested: ${ethLabels.accounts.length}`);
    console.log(`  Contract candidates written: ${contractCandidates.length}`);
    console.log(`  Asset candidates written: ${assetCandidates.length}`);
    console.log(`  By source: ${JSON.stringify(bySource)}`);
    console.log(`  Skipped: ${JSON.stringify(skipped)}`);
    console.log('  By category:', summary.candidates_by_category);
    console.log('');
    console.log('Top 10 candidates:');
    for (const c of contractCandidates.slice(0, 10)) {
        console.log(
            `  [${c._meta.score}] ${c.protocol} / ${c.role} (${c._meta.data_source}) — ${c._meta.label.slice(0, 60)}`,
        );
    }
}

if (process.argv.includes('--fetch')) {
    const result = spawnSync(process.execPath, [path.join(__dirname, 'fetch_eth_labels.js')], {
        stdio: 'inherit',
    });
    if (result.status !== 0) process.exit(result.status || 1);
}

main();
