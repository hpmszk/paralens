const fs = require('fs');
const path = require('path');

// Flow-centric, low-noise registry from labels.csv.
// Includes: CEX flows, stablecoins, WETH wrapper, NFT marketplaces, and DeFi execution entrypoints.

const CHAIN_ID = '1';

// Canonical protocol fragments (evaluated against normalize(text))
const CANONICAL_MAP = [
    ['0x protocol', '0x'],
    ['cowswap', 'cow'],
    ['cow protocol', 'cow'],
    ['curve finance', 'curve'],
    ['convex finance', 'convex'],
    ['sushiswap', 'sushi'],
    ['pancakeswap', 'pancake'],
    ['fraxswap', 'fraxswap'],
    ['frax finance', 'frax'],
    ['morpho blue', 'morpho'],
    ['sparklend', 'spark'],
    ['spark lend', 'spark'],
    ['aave', 'aave'],
    ['compound', 'compound'],
    ['uniswap', 'uniswap'],
    ['pendle', 'pendle'],
    ['paraswap', 'paraswap'],
    ['kyber', 'kyber'],
    ['maker', 'maker'],
    ['yearn', 'yearn'],
];

// CEX “flow” surfaces (wallets, custody, deposit/withdraw)
const CEX_KEYWORDS = [
    'binance',
    'coinbase',
    'kraken',
    'okx',
    'bybit',
    'bitfinex',
    'huobi',
    'gateio',
];
const CEX_INTENT = [
    'deposit',
    'withdraw',
    'hot wallet',
    'cold wallet',
    'custody',
    'exchange',
];

// Money layer (token contracts) — identified by nameTag/label fragments
const STABLECOIN_FRAGMENTS = [
    ['tether usd', 'usdt'],
    ['usd coin', 'usdc'],
    ['dai stablecoin', 'dai'],
    ['multi collateral dai', 'dai'],
    ['makerdao dai', 'dai'],
];

const WETH_FRAGMENTS = [
    ['wrapped ether', 'weth'],
    ['weth', 'weth'],
];

// NFT infra
const NFT_MARKET_FRAGMENTS = [
    ['opensea seaport', 'opensea'],
    ['seaport', 'opensea'],
    ['blur exchange', 'blur'],
    ['blur pool', 'blur'],
];

// Noise suppressors for execution entrypoints
const HARD_REJECT = [
    'adapter',
    'registry',
    'oracle',
    'data provider',
    'configurator',
    'admin',
    'reward',
    'govern',
    'deprecated',
    'factory',
    'multicall',
    'multisig',
    'treasury',
    'escrow',
    'impl',
    'blueprint',
    'sampler',
    'relayer',
];

const INTEGRATION_KEYWORDS = [
    'gearbox',
    'zapper',
    'furucombo',
    'looksrare',
    'timeswap',
    'mstable',
    'fei',
    'reflexer',
    'nuo',
    'spool',
    'origin',
];

const TOKEN_SYMBOLS = new Set([
    'eth',
    'weth',
    'usdc',
    'usdt',
    'dai',
    'wbtc',
    'link',
    'snx',
    'mkr',
    'uni',
    'yfi',
    'crv',
    'cvx',
    'bal',
    'comp',
    'aave',
    'sushi',
    'cake',
    'frax',
    'lusd',
    'susd',
    'tusd',
    'busd',
    'gusd',
    'husd',
    'musd',
    'steth',
    'seth',
    'reth',
    'ohm',
    'ren',
]);

// Entrypoint structural patterns — must match to be an ExecutionEntrypoint
const ENTRYPOINT_PATTERNS = [
    /\brouter\b/,
    /\buniversal\s+router\b/,
    /\broute\s+processor\b/,
    /\bsettlement\b/,
    /\baggregat/,
    /\bexchange\s+proxy\b/,
    /\bpool\b/,
    /\blending\s+pool\b/,
    /\bbridge\b/,
    /\bgateway\b/,
    /\bvault\b/,
    /\baugustus\b/, // paraswap
];

// Protocol-specific entrypoint rules (execution entrypoints only).
// NOTE: these run on normalized nameTag.
const protocolRules = {
    // DEX/router class
    uniswap: (name) => /\b(router|universal router)\b/.test(name),
    sushi: (name) => /\b(router|route processor)\b/.test(name),
    pendle: (name) => /\brouter\b/.test(name) && !/\bstatic\b/.test(name),
    fraxswap: (name) =>
        /\bfraxswap\b/.test(name) && /\brouter\b/.test(name) && !/\bv1\b/.test(name),

    // Lending/pool class
    aave: (name) => /\b(pool v3|pool|lending pool)\b/.test(name),
    morpho: (name) =>
        name === 'morpho morpho' ||
        /\bmorpho blue\b/.test(name) ||
        /\bmorpho:\s*morpho\b/.test(name),
    // Spark is ambiguous; require namespaced/canonical SparkLend naming.
    spark: (name) => name.startsWith('spark:') || /\bsparklend\b/.test(name),
    compound: (name) =>
        /\bcomet\b/.test(name) ||
        /\bcompound iii\b/.test(name) ||
        /\bcomptroller\b/.test(name),

    // Aggregators / intent
    cow: (name) => /\bsettlement\b/.test(name),
    '1inch': (name) => /\b(aggregation router|router|settlement)\b/.test(name),
    '0x': (name) => /\bexchange proxy\b/.test(name),
    paraswap: (name) => /\baugustus\b/.test(name) || /\brouter\b/.test(name),
    kyber: (name) => /\brouter\b/.test(name) || /\bexecutor\b/.test(name),
};

// ─────────────────────────────────────────────
// HELPERS
// ─────────────────────────────────────────────

const normalize = (str) =>
    (str || '')
        .toLowerCase()
        .replace(/["']/g, '')
        .replace(/[^a-z0-9\s]/g, ' ')
        .replace(/\s+/g, ' ')
        .trim();

const hasPoolWeights = (t) => /\b\d{1,3}\s+\d{1,3}\b/.test(t || '');

const isLiquidityPair = (nameTag) => {
    const words = (nameTag || '')
        .split(' ')
        .filter((w) => w.length > 0 && w.length <= 6);
    return words.filter((w) => TOKEN_SYMBOLS.has(w)).length >= 2;
};

const getCanonical = (text) => {
    for (const [frag, canonical] of CANONICAL_MAP) {
        if (text.includes(frag)) return canonical;
    }
    return null;
};

const findFirstMatch = (text, fragments) => {
    for (const [frag, canonical] of fragments) {
        if (text.includes(frag)) return canonical;
    }
    return null;
};

const looksLikeCex = (text) =>
    CEX_KEYWORDS.some((k) => text.includes(k)) &&
    CEX_INTENT.some((k) => text.includes(k));

const hasEntrypointStructure = (text) =>
    ENTRYPOINT_PATTERNS.some((p) => p.test(text));

const isIntegration = (text) =>
    INTEGRATION_KEYWORDS.some((k) => text.includes(k));

// ─────────────────────────────────────────────
// PIPELINE
// ─────────────────────────────────────────────

const labelsCsv = fs.readFileSync(path.join(__dirname, '..', 'labels.csv'), 'utf8');
const rows = labelsCsv.split('\n').map((row) => row.split(','));

const parsed = rows.slice(1).map((row) => ({
    address: (row[0] || '').replace(/"/g, ''),
    chainId: row[1] || '',
    label: normalize(row[2] || ''),
    nameTag: normalize(row[3] || ''),
}));

const mainnet = parsed.filter((r) => r.chainId === CHAIN_ID && r.address);

// Dedupe by address (last write wins)
const byAddress = Object.values(
    mainnet.reduce((acc, r) => {
        acc[r.address] = r;
        return acc;
    }, {}),
);

const registry = [];
const seen = new Set();

const push = ({ address, chainId, protocol, category, confidence, nameTag, label }) => {
    const key = `${address}:${category}:${protocol}`;
    if (seen.has(key)) return;
    seen.add(key);
    registry.push({
        address,
        chainId,
        protocol,
        category,
        confidence,
        nameTag,
        ...(label ? { label } : {}),
    });
};

for (const r of byAddress) {
    const text = `${r.label} ${r.nameTag}`.trim();
    if (!text) continue;

    // 1) CEX flows
    if (looksLikeCex(text)) {
        const cex = CEX_KEYWORDS.find((k) => text.includes(k)) || 'cex';
        push({
            address: r.address,
            chainId: r.chainId,
            protocol: cex,
            category: 'CexWallet',
            confidence: 0.9,
            nameTag: r.nameTag,
            label: r.label,
        });
        continue;
    }

    // 2) Stablecoins
    const stable = findFirstMatch(text, STABLECOIN_FRAGMENTS);
    if (stable) {
        push({
            address: r.address,
            chainId: r.chainId,
            protocol: stable,
            category: 'Stablecoin',
            confidence: 0.95,
            nameTag: r.nameTag,
            label: r.label,
        });
        continue;
    }

    // 3) WETH gateway
    const weth = findFirstMatch(text, WETH_FRAGMENTS);
    if (weth) {
        push({
            address: r.address,
            chainId: r.chainId,
            protocol: 'weth',
            category: 'WrapGateway',
            confidence: 0.9,
            nameTag: r.nameTag,
            label: r.label,
        });
        continue;
    }

    // 4) NFT infra
    const nft = findFirstMatch(text, NFT_MARKET_FRAGMENTS);
    if (nft) {
        push({
            address: r.address,
            chainId: r.chainId,
            protocol: nft,
            category: 'NftMarketplace',
            confidence: 0.8,
            nameTag: r.nameTag,
            label: r.label,
        });
        continue;
    }

    // 5) Execution entrypoints
    const canonical = getCanonical(text);
    if (!canonical) continue;

    if (!r.nameTag.startsWith(canonical)) continue;

    if (isIntegration(text)) continue;
    if (HARD_REJECT.some((k) => text.includes(k))) continue;
    if (!hasEntrypointStructure(text)) continue;

    if (hasPoolWeights(r.nameTag)) continue;
    if (isLiquidityPair(r.nameTag)) continue;

    const rule = protocolRules[canonical];
    if (rule && !rule(r.nameTag)) continue;

    push({
        address: r.address,
        chainId: r.chainId,
        protocol: canonical,
        category: 'ExecutionEntrypoint',
        confidence: 0.75,
        nameTag: r.nameTag,
        label: r.label,
    });
}

registry.sort((a, b) =>
    (a.protocol + a.category + a.address).localeCompare(a.protocol + b.category + b.address),
);
//print only unique protocol labels from protocol_registry.json and address count
const protocolRegistry = JSON.parse(fs.readFileSync(path.join(__dirname, 'protocol_registry.json'), 'utf8'));
const uniqueProtocolLabels = [...new Set(protocolRegistry.protocols.map((r) => r.name))];
fs.writeFileSync(path.join(__dirname, 'unique_protocol_labels.txt'), JSON.stringify(uniqueProtocolLabels, null, 2));
console.log(uniqueProtocolLabels);

// fs.writeFileSync(path.join(__dirname, 'registry.json'), JSON.stringify(registry, null, 2));
// console.log(`registry.json written (${registry.length} entries)`);
/*
const fs = require('fs');
const path = require('path');

// Flow-centric, low-noise registry from labels.csv.
// Includes: CEX flows, stablecoins, WETH wrapper, NFT marketplaces, and DeFi execution entrypoints.

// ─────────────────────────────────────────────
// CONFIG
// ─────────────────────────────────────────────

const CHAIN_ID = '1';

// Canonical protocol fragments (evaluated against normalize(text))
const CANONICAL_MAP = [
    ['0x protocol', '0x'],
    ['cowswap', 'cow'],
    ['cow protocol', 'cow'],
    ['curve finance', 'curve'],
    ['convex finance', 'convex'],
    ['sushiswap', 'sushi'],
    ['pancakeswap', 'pancake'],
    ['fraxswap', 'fraxswap'],
    ['frax finance', 'frax'],
    ['morpho blue', 'morpho'],
    ['sparklend', 'spark'],
    ['spark lend', 'spark'],
    ['aave', 'aave'],
    ['compound', 'compound'],
    ['uniswap', 'uniswap'],
    ['pendle', 'pendle'],
    ['paraswap', 'paraswap'],
    ['kyber', 'kyber'],
    ['maker', 'maker'],
    ['yearn', 'yearn'],
];

// CEX “flow” surfaces (wallets, custody, deposit/withdraw)
const CEX_KEYWORDS = [
    'binance',
    'coinbase',
    'kraken',
    'okx',
    'bybit',
    'bitfinex',
    'huobi',
    'gateio',
];
const CEX_INTENT = [
    'deposit',
    'withdraw',
    'hot wallet',
    'cold wallet',
    'custody',
    'exchange',
];

// Money layer (token contracts) — identified by nameTag/label fragments
const STABLECOIN_FRAGMENTS = [
    ['tether usd', 'usdt'],
    ['usd coin', 'usdc'],
    ['dai stablecoin', 'dai'],
    ['multi collateral dai', 'dai'],
    ['makerdao dai', 'dai'],
];

const WETH_FRAGMENTS = [
    ['wrapped ether', 'weth'],
    ['weth', 'weth'],
];

// NFT infra
const NFT_MARKET_FRAGMENTS = [
    ['opensea seaport', 'opensea'],
    ['seaport', 'opensea'],
    ['blur exchange', 'blur'],
    ['blur pool', 'blur'],
];

// Noise suppressors for execution entrypoints
const HARD_REJECT = [
    'adapter',
    'registry',
    'oracle',
    'data provider',
    'configurator',
    'admin',
    'reward',
    'govern',
    'deprecated',
    'factory',
    'multicall',
    'multisig',
    'treasury',
    'escrow',
    'impl',
    'blueprint',
    'sampler',
    'relayer',
];

const INTEGRATION_KEYWORDS = [
    'gearbox',
    'zapper',
    'furucombo',
    'looksrare',
    'timeswap',
    'mstable',
    'fei',
    'reflexer',
    'nuo',
    'spool',
    'origin',
];

const TOKEN_SYMBOLS = new Set([
    'eth',
    'weth',
    'usdc',
    'usdt',
    'dai',
    'wbtc',
    'link',
    'snx',
    'mkr',
    'uni',
    'yfi',
    'crv',
    'cvx',
    'bal',
    'comp',
    'aave',
    'sushi',
    'cake',
    'frax',
    'lusd',
    'susd',
    'tusd',
    'busd',
    'gusd',
    'husd',
    'musd',
    'steth',
    'seth',
    'reth',
    'ohm',
    'ren',
]);

// Entrypoint structural patterns — must match to be an ExecutionEntrypoint
const ENTRYPOINT_PATTERNS = [
    /\brouter\b/,
    /\buniversal\s+router\b/,
    /\broute\s+processor\b/,
    /\bsettlement\b/,
    /\baggregat/,
    /\bexchange\s+proxy\b/,
    /\bpool\b/,
    /\blending\s+pool\b/,
    /\bbridge\b/,
    /\bgateway\b/,
    /\bvault\b/,
    /\baugustus\b/, // paraswap
];

// Protocol-specific entrypoint rules (execution entrypoints only).
// NOTE: these run on normalized nameTag.
const protocolRules = {
    // DEX/router class
    uniswap: (name) => /\b(router|universal router)\b/.test(name),
    sushi: (name) => /\b(router|route processor)\b/.test(name),
    pendle: (name) => /\brouter\b/.test(name) && !/\bstatic\b/.test(name),
    fraxswap: (name) =>
        /\bfraxswap\b/.test(name) && /\brouter\b/.test(name) && !/\bv1\b/.test(name),

    // Lending/pool class
    aave: (name) => /\b(pool v3|pool|lending pool)\b/.test(name),
    morpho: (name) =>
        name === 'morpho morpho' || /\bmorpho blue\b/.test(name) || /\bmorpho:\s*morpho\b/.test(name),
    // Spark is ambiguous; require namespaced/canonical SparkLend naming.
    spark: (name) => name.startsWith('spark:') || /\bsparklend\b/.test(name),
    compound: (name) => /\bcomet\b/.test(name) || /\bcompound iii\b/.test(name) || /\bcomptroller\b/.test(name),

    // Aggregators / intent
    cow: (name) => /\bsettlement\b/.test(name),
    '1inch': (name) => /\b(aggregation router|router|settlement)\b/.test(name),
    '0x': (name) => /\bexchange proxy\b/.test(name),
    paraswap: (name) => /\baugustus\b/.test(name) || /\brouter\b/.test(name),
    kyber: (name) => /\brouter\b/.test(name) || /\bexecutor\b/.test(name),
};

// ─────────────────────────────────────────────
// HELPERS
// ─────────────────────────────────────────────

const normalize = (str) =>
    (str || '')
        .toLowerCase()
        .replace(/["']/g, '')
        .replace(/[^a-z0-9\s]/g, ' ')
        .replace(/\s+/g, ' ')
        .trim();

const hasPoolWeights = (t) => /\b\d{1,3}\s+\d{1,3}\b/.test(t || '');

const isLiquidityPair = (nameTag) => {
    const words = (nameTag || '')
        .split(' ')
        .filter((w) => w.length > 0 && w.length <= 6);
    return words.filter((w) => TOKEN_SYMBOLS.has(w)).length >= 2;
};

const getCanonical = (text) => {
    for (const [frag, canonical] of CANONICAL_MAP) {
        if (text.includes(frag)) return canonical;
    }
    return null;
};

const findFirstMatch = (text, fragments) => {
    for (const [frag, canonical] of fragments) {
        if (text.includes(frag)) return canonical;
    }
    return null;
};

const looksLikeCex = (text) =>
    CEX_KEYWORDS.some((k) => text.includes(k)) &&
    CEX_INTENT.some((k) => text.includes(k));

const hasEntrypointStructure = (text) =>
    ENTRYPOINT_PATTERNS.some((p) => p.test(text));

const isIntegration = (text) =>
    INTEGRATION_KEYWORDS.some((k) => text.includes(k));

// ─────────────────────────────────────────────
// PIPELINE
// ─────────────────────────────────────────────

const labelsCsv = fs.readFileSync(
    path.join(__dirname, '..', 'labels.csv'),
    'utf8',
);
const rows = labelsCsv.split('\n').map((row) => row.split(','));

const parsed = rows.slice(1).map((row) => ({
    address: (row[0] || '').replace(/"/g, ''),
    chainId: row[1] || '',
    label: normalize(row[2] || ''),
    nameTag: normalize(row[3] || ''),
}));

const mainnet = parsed.filter((r) => r.chainId === CHAIN_ID && r.address);

// Dedupe by address (last write wins)
const byAddress = Object.values(
    mainnet.reduce((acc, r) => {
        acc[r.address] = r;
        return acc;
    }, {}),
);

const registry = [];
const seen = new Set();

const push = ({
    address,
    chainId,
    protocol,
    category,
    confidence,
    nameTag,
    label,
}) => {
    const key = `${address}:${category}:${protocol}`;
    if (seen.has(key)) return;
    seen.add(key);
    registry.push({
        address,
        chainId,
        protocol,
        category,
        confidence,
        nameTag,
        ...(label ? { label } : {}),
    });
};

for (const r of byAddress) {
    const text = `${r.label} ${r.nameTag}`.trim();
    if (!text) continue;

    // 1) CEX flows
    if (looksLikeCex(text)) {
        const cex = CEX_KEYWORDS.find((k) => text.includes(k)) || 'cex';
        push({
            address: r.address,
            chainId: r.chainId,
            protocol: cex,
            category: 'CexWallet',
            confidence: 0.9,
            nameTag: r.nameTag,
            label: r.label,
        });
        continue;
    }

    // 2) Stablecoins
    const stable = findFirstMatch(text, STABLECOIN_FRAGMENTS);
    if (stable) {
        push({
            address: r.address,
            chainId: r.chainId,
            protocol: stable,
            category: 'Stablecoin',
            confidence: 0.95,
            nameTag: r.nameTag,
            label: r.label,
        });
        continue;
    }

    // 3) WETH gateway
    const weth = findFirstMatch(text, WETH_FRAGMENTS);
    if (weth) {
        push({
            address: r.address,
            chainId: r.chainId,
            protocol: 'weth',
            category: 'WrapGateway',
            confidence: 0.9,
            nameTag: r.nameTag,
            label: r.label,
        });
        continue;
    }

    // 4) NFT infra
    const nft = findFirstMatch(text, NFT_MARKET_FRAGMENTS);
    if (nft) {
        push({
            address: r.address,
            chainId: r.chainId,
            protocol: nft,
            category: 'NftMarketplace',
            confidence: 0.8,
            nameTag: r.nameTag,
            label: r.label,
        });
        continue;
    }

    // 5) DeFi execution entrypoints
    const canonical = getCanonical(text);
    if (!canonical) continue;

    // Must be “primary owned”: nameTag starts with protocol
    if (!r.nameTag.startsWith(canonical)) continue;

    // Kill integrations + infra noise
    if (isIntegration(text)) continue;
    if (HARD_REJECT.some((k) => text.includes(k))) continue;

    // Structural gate
    if (!hasEntrypointStructure(text)) continue;

    // Kill LP-ish instances
    if (hasPoolWeights(r.nameTag)) continue;
    if (isLiquidityPair(r.nameTag)) continue;

    // Protocol-specific enforcement
    const rule = protocolRules[canonical];
    if (rule && !rule(r.nameTag)) continue;

    push({
        address: r.address,
        chainId: r.chainId,
        protocol: canonical,
        category: 'ExecutionEntrypoint',
        confidence: 0.75,
        nameTag: r.nameTag,
        label: r.label,
    });
}

registry.sort((a, b) =>
    (a.protocol + a.category + a.address).localeCompare(
        b.protocol + b.category + b.address,
    ),
);

fs.writeFileSync(
    path.join(__dirname, 'registry.json'),
    JSON.stringify(registry, null, 2),
);
console.log(`registry.json written (${registry.length} entries)`);

const fs = require('fs');
const path = require('path');

// Flow-centric, low-noise registry from labels.csv.
// Includes: CEX flows, stablecoins, WETH wrapper, NFT marketplaces, and DeFi execution entrypoints.

// ─────────────────────────────────────────────
// CONFIG
// ─────────────────────────────────────────────

const CHAIN_ID = '1';

// Canonical protocol fragments (evaluated against normalize(text))
const CANONICAL_MAP = [
    ['0x protocol', '0x'],
    ['cowswap', 'cow'],
    ['cow protocol', 'cow'],
    ['curve finance', 'curve'],
    ['convex finance', 'convex'],
    ['sushiswap', 'sushi'],
    ['pancakeswap', 'pancake'],
    ['fraxswap', 'fraxswap'],
    ['frax finance', 'frax'],
    ['morpho blue', 'morpho'],
    ['sparklend', 'spark'],
    ['spark lend', 'spark'],
    ['aave', 'aave'],
    ['compound', 'compound'],
    ['uniswap', 'uniswap'],
    ['pendle', 'pendle'],
    ['paraswap', 'paraswap'],
    ['kyber', 'kyber'],
    ['maker', 'maker'],
    ['yearn', 'yearn'],
];

// CEX “flow” surfaces (wallets, custody, deposit/withdraw)
const CEX_KEYWORDS = [
    'binance',
    'coinbase',
    'kraken',
    'okx',
    'bybit',
    'bitfinex',
    'huobi',
    'gateio',
];
const CEX_INTENT = [
    'deposit',
    'withdraw',
    'hot wallet',
    'cold wallet',
    'custody',
    'exchange',
];

// Money layer (token contracts) — identified by nameTag/label fragments
const STABLECOIN_FRAGMENTS = [
    ['tether usd', 'usdt'],
    ['usd coin', 'usdc'],
    ['dai stablecoin', 'dai'],
    ['multi collateral dai', 'dai'],
    ['makerdao dai', 'dai'],
];

const WETH_FRAGMENTS = [
    ['wrapped ether', 'weth'],
    ['weth', 'weth'],
];

// NFT infra
const NFT_MARKET_FRAGMENTS = [
    ['opensea seaport', 'opensea'],
    ['seaport', 'opensea'],
    ['blur exchange', 'blur'],
    ['blur pool', 'blur'],
];

// Noise suppressors
const HARD_REJECT = [
    'adapter',
    'registry',
    'oracle',
    'data provider',
    'configurator',
    'admin',
    'reward',
    'govern',
    'deprecated',
    'factory',
    'multicall',
    'multisig',
    'treasury',
    'escrow',
    'impl',
    'blueprint',
    'sampler',
    'relayer',
];

const INTEGRATION_KEYWORDS = [
    'gearbox',
    'zapper',
    'furucombo',
    'looksrare',
    'timeswap',
    'mstable',
    'fei',
    'reflexer',
    'nuo',
    'spool',
    'origin',
];

const TOKEN_SYMBOLS = new Set([
    'eth',
    'weth',
    'usdc',
    'usdt',
    'dai',
    'wbtc',
    'link',
    'snx',
    'mkr',
    'uni',
    'yfi',
    'crv',
    'cvx',
    'bal',
    'comp',
    'aave',
    'sushi',
    'cake',
    'frax',
    'lusd',
    'susd',
    'tusd',
    'busd',
    'gusd',
    'husd',
    'musd',
    'steth',
    'seth',
    'reth',
    'ohm',
    'ren',
]);

// Entrypoint structural patterns — must match to be an ExecutionEntrypoint
const ENTRYPOINT_PATTERNS = [
    /\brouter\b/,
    /\buniversal\s+router\b/,
    /\broute\s+processor\b/,
    /\bsettlement\b/,
    /\baggregat/,
    /\bexchange\s+proxy\b/,
    /\bpool\b/,
    /\blending\s+pool\b/,
    /\bbridge\b/,
    /\bgateway\b/,
    /\bvault\b/,
    /\baugustus\b/, // paraswap
];

// Protocol-specific entrypoint rules (execution entrypoints only).
// NOTE: these run on normalized nameTag.
const protocolRules = {
    // DEX/router class
    uniswap: (name) => /\b(router|universal router)\b/.test(name),
    sushi: (name) => /\b(router|route processor)\b/.test(name),
    pendle: (name) => /\brouter\b/.test(name) && !/\bstatic\b/.test(name),
    fraxswap: (name) =>
        /\bfraxswap\b/.test(name) && /\brouter\b/.test(name) && !/\bv1\b/.test(name),

    // Lending/pool class
    aave: (name) => /\b(pool v3|pool|lending pool)\b/.test(name),
    morpho: (name) =>
        name === 'morpho morpho' || /\bmorpho blue\b/.test(name) || /\bmorpho:\s*morpho\b/.test(name),
    // Spark is ambiguous; require namespaced/canonical SparkLend naming.
    spark: (name) => name.startsWith('spark:') || /\bsparklend\b/.test(name),
    compound: (name) => /\bcomet\b/.test(name) || /\bcompound iii\b/.test(name) || /\bcomptroller\b/.test(name),

    // Aggregators / intent
    cow: (name) => /\bsettlement\b/.test(name),
    '1inch': (name) => /\b(aggregation router|router|settlement)\b/.test(name),
    '0x': (name) => /\bexchange proxy\b/.test(name),
    paraswap: (name) => /\baugustus\b/.test(name) || /\brouter\b/.test(name),
    kyber: (name) => /\brouter\b/.test(name) || /\bexecutor\b/.test(name),
};

// ─────────────────────────────────────────────
// HELPERS
// ─────────────────────────────────────────────

const normalize = (str) =>
    (str || '')
        .toLowerCase()
        .replace(/["']/g, '')
        .replace(/[^a-z0-9\s]/g, ' ')
        .replace(/\s+/g, ' ')
        .trim();

const hasPoolWeights = (t) => /\b\d{1,3}\s+\d{1,3}\b/.test(t || '');

const isLiquidityPair = (nameTag) => {
    const words = (nameTag || '')
        .split(' ')
        .filter((w) => w.length > 0 && w.length <= 6);
    return words.filter((w) => TOKEN_SYMBOLS.has(w)).length >= 2;
};

const getCanonical = (text) => {
    for (const [frag, canonical] of CANONICAL_MAP) {
        if (text.includes(frag)) return canonical;
    }
    return null;
};

const findFirstMatch = (text, fragments) => {
    for (const [frag, canonical] of fragments) {
        if (text.includes(frag)) return canonical;
    }
    return null;
};

const looksLikeCex = (text) =>
    CEX_KEYWORDS.some((k) => text.includes(k)) &&
    CEX_INTENT.some((k) => text.includes(k));

const hasEntrypointStructure = (text) =>
    ENTRYPOINT_PATTERNS.some((p) => p.test(text));

const isIntegration = (text) =>
    INTEGRATION_KEYWORDS.some((k) => text.includes(k));

// ─────────────────────────────────────────────
// PIPELINE
// ─────────────────────────────────────────────

const labelsCsv = fs.readFileSync(
    path.join(__dirname, '..', 'labels.csv'),
    'utf8',
);
const rows = labelsCsv.split('\n').map((row) => row.split(','));

const parsed = rows.slice(1).map((row) => ({
    address: (row[0] || '').replace(/"/g, ''),
    chainId: row[1] || '',
    label: normalize(row[2] || ''),
    nameTag: normalize(row[3] || ''),
}));

const mainnet = parsed.filter((r) => r.chainId === CHAIN_ID && r.address);

// Dedupe by address (last write wins)
const byAddress = Object.values(
    mainnet.reduce((acc, r) => {
        acc[r.address] = r;
        return acc;
    }, {}),
);

const registry = [];
const seen = new Set();

const push = ({
    address,
    chainId,
    protocol,
    category,
    confidence,
    nameTag,
    label,
}) => {
    const key = `${address}:${category}:${protocol}`;
    if (seen.has(key)) return;
    seen.add(key);
    registry.push({
        address,
        chainId,
        protocol,
        category,
        confidence,
        nameTag,
        ...(label ? { label } : {}),
    });
};

for (const r of byAddress) {
    const text = `${r.label} ${r.nameTag}`.trim();
    if (!text) continue;

    // 1) CEX flows
    if (looksLikeCex(text)) {
        const cex = CEX_KEYWORDS.find((k) => text.includes(k)) || 'cex';
        push({
            address: r.address,
            chainId: r.chainId,
            protocol: cex,
            category: 'CexWallet',
            confidence: 0.9,
            nameTag: r.nameTag,
            label: r.label,
        });
        continue;
    }

    // 2) Stablecoins
    const stable = findFirstMatch(text, STABLECOIN_FRAGMENTS);
    if (stable) {
        push({
            address: r.address,
            chainId: r.chainId,
            protocol: stable,
            category: 'Stablecoin',
            confidence: 0.95,
            nameTag: r.nameTag,
            label: r.label,
        });
        continue;
    }

    // 3) WETH gateway
    const weth = findFirstMatch(text, WETH_FRAGMENTS);
    if (weth) {
        push({
            address: r.address,
            chainId: r.chainId,
            protocol: 'weth',
            category: 'WrapGateway',
            confidence: 0.9,
            nameTag: r.nameTag,
            label: r.label,
        });
        continue;
    }

    // 4) NFT infra
    const nft = findFirstMatch(text, NFT_MARKET_FRAGMENTS);
    if (nft) {
        push({
            address: r.address,
            chainId: r.chainId,
            protocol: nft,
            category: 'NftMarketplace',
            confidence: 0.8,
            nameTag: r.nameTag,
            label: r.label,
        });
        continue;
    }

    // 5) DeFi execution entrypoints
    const canonical = getCanonical(text);
    if (!canonical) continue;

    // Must be “primary owned”: nameTag starts with protocol
    if (!r.nameTag.startsWith(canonical)) continue;

    // Kill integrations + infra noise
    if (isIntegration(text)) continue;
    if (HARD_REJECT.some((k) => text.includes(k))) continue;

    // Structural gate
    if (!hasEntrypointStructure(text)) continue;

    // Kill LP-ish instances
    if (hasPoolWeights(r.nameTag)) continue;
    if (isLiquidityPair(r.nameTag)) continue;

    // Protocol-specific enforcement
    const rule = protocolRules[canonical];
    if (rule && !rule(r.nameTag)) continue;

    push({
        address: r.address,
        chainId: r.chainId,
        protocol: canonical,
        category: 'ExecutionEntrypoint',
        confidence: 0.75,
        nameTag: r.nameTag,
        label: r.label,
    });
}

registry.sort((a, b) =>
    (a.protocol + a.category + a.address).localeCompare(
        b.protocol + b.category + b.address,
    ),
);

fs.writeFileSync(
    path.join(__dirname, 'registry.json'),
    JSON.stringify(registry, null, 2),
);
console.log(`registry.json written (${registry.length} entries)`);

const fs = require('fs');
const path = require('path');

// Build a flow-centric, low-noise registry from labels.csv.
// Focus: money layer (stablecoins/WETH), CEX flows, NFT infra, and execution entrypoints.

// ─────────────────────────────────────────────
// CONFIG
// ─────────────────────────────────────────────

const CHAIN_ID = '1';

// Canonical protocol fragments (evaluated against normalize(text))
const CANONICAL_MAP = [
    ['0x protocol', '0x'],
    ['cowswap', 'cow'],
    ['cow protocol', 'cow'],
    ['curve finance', 'curve'],
    ['convex finance', 'convex'],
    ['sushiswap', 'sushi'],
    ['pancakeswap', 'pancake'],
    ['frax finance', 'frax'],
    ['fraxswap', 'fraxswap'],
    ['spark lend', 'spark'],
    ['sparklend', 'spark'],
    ['morpho blue', 'morpho'],
];

// CEX “flow” surfaces (wallets, custody, deposit/withdraw)
const CEX_KEYWORDS = [
    'binance',
    'coinbase',
    'kraken',
    'okx',
    'bybit',
    'bitfinex',
    'huobi',
    'gateio',
];
const CEX_INTENT = [
    'deposit',
    'withdraw',
    'hot wallet',
    'cold wallet',
    'custody',
    'exchange',
];

// Money layer (token contracts) — identified by nameTag/label fragments
const STABLECOIN_FRAGMENTS = [
    ['tether usd', 'usdt'],
    ['usd coin', 'usdc'],
    ['dai stablecoin', 'dai'],
    ['multi collateral dai', 'dai'],
    ['makerdao dai', 'dai'],
];

const WETH_FRAGMENTS = [
    ['wrapped ether', 'weth'],
    ['weth', 'weth'],
];

// NFT infra
const NFT_MARKET_FRAGMENTS = [
    ['opensea seaport', 'opensea'],
    ['seaport', 'opensea'],
    ['blur exchange', 'blur'],
    ['blur pool', 'blur'],
];

// Execution entrypoint hard rejects (for DeFi entrypoints only)
const HARD_REJECT = [
    'adapter',
    'registry',
    'oracle',
    'data provider',
    'configurator',
    'admin',
    'reward',
    'govern',
    'deprecated',
    'factory',
];

const TOKEN_SYMBOLS = new Set([
    'eth',
    'weth',
    'usdc',
    'usdt',
    'dai',
    'wbtc',
    'link',
    'snx',
    'mkr',
    'uni',
    'yfi',
    'crv',
    'cvx',
    'bal',
    'comp',
    'aave',
    'sushi',
    'cake',
    'frax',
    'lusd',
    'susd',
    'tusd',
    'busd',
    'gusd',
    'husd',
    'musd',
    'steth',
    'seth',
    'reth',
    'ohm',
    'ren',
]);

// Entrypoint structural patterns — must match in nameTag/label for ExecutionEntrypoint
const ENTRYPOINT_PATTERNS = [
    /\brouter\b/,
    /\buniversal\s+router\b/,
    /\broute\s+processor\b/,
    /\bsettlement\b/,
    /\baggregat/,
    /\bpool\b/,
    /\blending\s+pool\b/,
    /\bbridge\b/,
    /\bgateway\b/,
    /\bvault\b/,
    /\bexchange\s+proxy\b/,
];

// Protocol-specific entrypoint rules (execution entrypoints only)
// NOTE: these run on normalized nameTag.
const protocolRules = {
    // DEX/router class
    uniswap: (name) => /\b(router|universal router)\b/.test(name),
    sushi: (name) => /\b(router|route processor)\b/.test(name),
    pendle: (name) => /\brouter\b/.test(name) && !/\bstatic\b/.test(name),
    fraxswap: (name) =>
        /\bfraxswap\b/.test(name) && /\brouter\b/.test(name) && !/\bv1\b/.test(name),

    // Lending/pool class
    aave: (name) => /\b(pool v3|pool|lending pool)\b/.test(name),
    morpho: (name) =>
        name === 'morpho morpho' || /\bmorpho blue\b/.test(name) || /\bmorpho:\s*morpho\b/.test(name),
    // Spark is ambiguous; require namespaced/canonical SparkLend naming.
    spark: (name) => name.startsWith('spark:') || /\bsparklend\b/.test(name),

    // Aggregators / intent
    cow: (name) => /\bsettlement\b/.test(name),
    '1inch': (name) => /\b(aggregation router|router|settlement)\b/.test(name),
    '0x': (name) => /\bexchange proxy\b/.test(name),
};

// ─────────────────────────────────────────────
// HELPERS
// ─────────────────────────────────────────────

const normalize = (str) =>
    (str || '')
        .toLowerCase()
        .replace(/["']/g, '')
        .replace(/[^a-z0-9\s]/g, ' ')
        .replace(/\s+/g, ' ')
        .trim();

const hasPoolWeights = (t) => /\b\d{1,3}\s+\d{1,3}\b/.test(t || '');

const isLiquidityPair = (nameTag) => {
    const words = (nameTag || '')
        .split(' ')
        .filter((w) => w.length > 0 && w.length <= 6);
    return words.filter((w) => TOKEN_SYMBOLS.has(w)).length >= 2;
};

const getCanonical = (text) => {
    for (const [frag, canonical] of CANONICAL_MAP) {
        if (text.includes(frag)) return canonical;
    }
    return null;
};

const findFirstMatch = (text, fragments) => {
    for (const [frag, canonical] of fragments) {
        if (text.includes(frag)) return canonical;
    }
    return null;
};

const looksLikeCex = (text) =>
    CEX_KEYWORDS.some((k) => text.includes(k)) &&
    CEX_INTENT.some((k) => text.includes(k));

const hasEntrypointStructure = (text) =>
    ENTRYPOINT_PATTERNS.some((p) => p.test(text));

// ─────────────────────────────────────────────
// PIPELINE
// ─────────────────────────────────────────────

const labelsCsv = fs.readFileSync(
    path.join(__dirname, '..', 'labels.csv'),
    'utf8',
);
const rows = labelsCsv.split('\n').map((row) => row.split(','));

const parsed = rows.slice(1).map((row) => ({
    address: (row[0] || '').replace(/"/g, ''),
    chainId: row[1] || '',
    label: normalize(row[2] || ''),
    nameTag: normalize(row[3] || ''),
}));

const mainnet = parsed.filter((r) => r.chainId === CHAIN_ID && r.address);

// Dedupe by address (last write wins)
const byAddress = Object.values(
    mainnet.reduce((acc, r) => {
        acc[r.address] = r;
        return acc;
    }, {}),
);

const registry = [];
const seen = new Set();

const push = ({
    address,
    chainId,
    protocol,
    category,
    confidence,
    nameTag,
    label,
}) => {
    const key = `${address}:${category}:${protocol}`;
    if (seen.has(key)) return;
    seen.add(key);
    registry.push({
        address,
        chainId,
        protocol,
        category,
        confidence,
        nameTag,
        ...(label ? { label } : {}),
    });
};

for (const r of byAddress) {
    const text = `${r.label} ${r.nameTag}`.trim();
    if (!text) continue;

    // 1) CEX flows (wallets, custody, deposits/withdrawals)
    if (looksLikeCex(text)) {
        const cex = CEX_KEYWORDS.find((k) => text.includes(k)) || 'cex';
        push({
            address: r.address,
            chainId: r.chainId,
            protocol: cex,
            category: 'CexWallet',
            confidence: 0.9,
            nameTag: r.nameTag,
            label: r.label,
        });
        continue;
    }

    // 2) Stablecoins (token contracts)
    const stable = findFirstMatch(text, STABLECOIN_FRAGMENTS);
    if (stable) {
        push({
            address: r.address,
            chainId: r.chainId,
            protocol: stable,
            category: 'Stablecoin',
            confidence: 0.95,
            nameTag: r.nameTag,
            label: r.label,
        });
        continue;
    }

    // 3) WETH (wrapping gateway)
    const weth = findFirstMatch(text, WETH_FRAGMENTS);
    if (weth) {
        push({
            address: r.address,
            chainId: r.chainId,
            protocol: 'weth',
            category: 'WrapGateway',
            confidence: 0.9,
            nameTag: r.nameTag,
            label: r.label,
        });
        continue;
    }

    // 4) NFT infra
    const nft = findFirstMatch(text, NFT_MARKET_FRAGMENTS);
    if (nft) {
        push({
            address: r.address,
            chainId: r.chainId,
            protocol: nft,
            category: 'NftMarketplace',
            confidence: 0.8,
            nameTag: r.nameTag,
            label: r.label,
        });
        continue;
    }

    // 5) Execution entrypoints (rules-driven)
    const canonical = getCanonical(text);
    if (!canonical) continue;

    // Ownership check: nameTag should start with the canonical protocol key.
    if (!r.nameTag.startsWith(canonical)) continue;

    // Structural + noise suppression
    if (!hasEntrypointStructure(text)) continue;
    if (HARD_REJECT.some((k) => text.includes(k))) continue;
    if (hasPoolWeights(r.nameTag)) continue;
    if (isLiquidityPair(r.nameTag)) continue;

    const rule = protocolRules[canonical];
    if (rule && !rule(r.nameTag)) continue;

    push({
        address: r.address,
        chainId: r.chainId,
        protocol: canonical,
        category: 'ExecutionEntrypoint',
        confidence: 0.75,
        nameTag: r.nameTag,
        label: r.label,
    });
}

registry.sort((a, b) =>
    (a.protocol + a.category + a.address).localeCompare(
        b.protocol + b.category + b.address,
    ),
);

fs.writeFileSync(
    path.join(__dirname, 'registry.json'),
    JSON.stringify(registry, null, 2),
);
console.log(`registry.json written (${registry.length} entries)`);

// (old experimental code removed)

// blacklist of substrings that should cause a label to be removed
const blacklistSubstrings = [
    'airdrop',
    'validated',
    'adidas',
    'adult',
    'advertising',
    'agglayer',
    'research',
    'coin',
    'trader',
    'development',
    'artificial',
    'funder',
    'management',
    'solutions',
    'auction',
    'operator',
    'blocked',
    'builders',
    'charity',
    'users',
    'token',
    'hack',
];

const labelContainsBlacklistedWord = (label) => {
    const lower = (label || '').toLowerCase();
    return blacklistSubstrings.some((word) => lower.includes(word));
};

const normalize = (str) => {
    return (str || '')
        .toLowerCase()
        .replace(/["']/g, '')
        .replace(/[^a-z0-9\s]/g, ' ')
        .replace(/\s+/g, ' ')
        .trim();
};

const protocolKeywords = [
    'uniswap',
    'sushi',
    'curve',
    'balancer',
    'pancake',
    '1inch',
    'paraswap',
    'cow',
    '0x',
    'kyber',
    'aave',
    'compound',
    'maker',
    'morpho',
    'spark',
    'lido',
    'rocketpool',
    'frax',
    'yearn',
    'convex',
    'beefy',
    'gmx',
    'synthetix',
    'dydx',
    'kwenta',
    'stargate',
    'across',
    'layerzero',
    'wormhole',
    'hop',
    'arbitrum',
    'optimism',
    'polygon',
];

const functionKeywords = [
    'router',
    'vault',
    'bridge',
    'gateway',
    'lending',
    'settlement',
    'booster',
    'swap',
    'proxy',
];

const excludeFunctionKeywords = [
    'adapter',
    'oracle',
    'quoter',
    'descriptor',
    'nft',
    'view',
    'price',
    'feed',
    'handler',
    'manager',
    'controller',
    'reward',
    'staking',
    'zap',
    'helper',
    'lens',
    'registry',
    'factory',
    'deployer',
    'pool',
];

const TOKEN_SYMBOLS = new Set([
    'eth',
    'weth',
    'usdc',
    'usdt',
    'dai',
    'wbtc',
    'matic',
    'link',
    'snx',
    'mkr',
    'uni',
    'yfi',
    'crv',
    'cvx',
    'bal',
    'comp',
    'aave',
    'sushi',
    'cake',
    'frax',
    'lusd',
    'susd',
    'tusd',
    'busd',
    'gusd',
    'husd',
    'musd',
    'steth',
    'seth',
    'reth',
    'ohm',
    'ren',
]);

const EXACT_ENTRYPOINT_MATCHES = [
    'uniswap v2 router 2',
    'uniswap v3 router',
    'uniswap universal router',
    'uniswap universal router 2',
    'uniswap v4 universal router',
];

const integrationKeywords = [
    'gearbox',
    'kyber',
    'zapper',
    'furucombo',
    'looksrare',
    'timeswap',
    'mstable',
    'fei',
    'reflexer',
    'nuo',
];

const infraKeywords = [
    'multicall',
    'proxy',
    'admin',
    'permit',
    'migrator',
    'grants',
    'factory',
    'treasury',
    'multisig',
    'escrow',
    'impl',
    'blueprint',
    'sampler',
    'stealth',
    'original',
    'relayer',
];

const isProtocol = (normalizedLabel) =>
    protocolKeywords.some((p) => normalizedLabel.includes(p));

const escapeRegExp = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

// IMPORTANT: function keywords must match whole words.
// This prevents false positives like "swap" inside "sushiswap".
const isFunction = (normalizedText) =>
    functionKeywords.some((f) => new RegExp(`\\b${escapeRegExp(f)}\\b`).test(normalizedText));

const isNotExcluded = (normalizedText) =>
    !excludeFunctionKeywords.some((f) => new RegExp(`\\b${escapeRegExp(f)}\\b`).test(normalizedText));

const allowIfProtocolSpecific = (normalizedText) => {
    if (normalizedText.includes('aave') && normalizedText.includes('pool')) return true;
    if (normalizedText.includes('compound') && normalizedText.includes('comet')) return true;
    if (normalizedText.includes('balancer') && normalizedText.includes('vault')) return true;
    return false;
};

// Reject LP pairs: "sushiswap eth usdc", "curve renbtc wbtc sbtc"
const isLiquidityPair = (nameTag) => {
    const words = (nameTag || '').split(' ').filter((w) => w.length > 0 && w.length <= 6);
    const tokenMatches = words.filter((w) => TOKEN_SYMBOLS.has(w));
    return tokenMatches.length >= 2;
};

// The protocol keyword must be the first word of the nameTag
const isPrimaryOwned = (nameTag, protocol) =>
    (nameTag || '').trim().startsWith(protocol);

const isExactEntrypoint = (normalizedText) =>
    EXACT_ENTRYPOINT_MATCHES.some((m) => normalizedText.includes(m));

const isIntegration = (normalizedText) =>
    integrationKeywords.some((k) => normalizedText.includes(k));

const isInfra = (normalizedText) =>
    infraKeywords.some((k) => normalizedText.includes(k));

// Compound protocol names where the keyword is embedded in the brand word
const PROTOCOL_TO_BRAND = {
    sushi: 'sushiswap',
    pancake: 'pancakeswap',
};

// Strip the full brand compound word before structural analysis.
const stripBrand = (nameTag, protocol) => {
    const brand = PROTOCOL_TO_BRAND[protocol] || protocol;
    return (nameTag || '').replace(new RegExp(`^${brand}\\s*`, 'i'), '').trim();
};

// Positive structural patterns — the nameTag MUST match one of these
// (after brand strip) to be treated as an execution entrypoint.
const STRUCTURAL_PATTERNS = [
    /\bswap\b/,
    /\brouter\b/,
    /route\s+processor/,
    /\bsettlement\b/,
    /\baggregat/,
    /\bbridge\b/,
    /\bgateway\b/,
    /\bvault\b/,
    /\bbooster\b/,
    /\bportal\b/,
    /\binbox\b/,
    /\boutbox\b/,
    /\bendpoint\b/,
    /\bdeposit\b/,
    /universal\s+router/,
];

const hasStructuralName = (nameTag, protocol) => {
    const stripped = stripBrand(nameTag, protocol);
    return STRUCTURAL_PATTERNS.some((p) => p.test(stripped));
};

// "balancer swap eth 80 20 2", "balancer gswap shroom 5 95" → pool AMM instances
const hasPoolWeights = (nameTag) => /\b\d{1,3}\s+\d{1,3}\b/.test(nameTag || '');

// Explicit SushiSwap LP token contracts
const isSushiLP = (nameTag) => /\bslp\b/.test(nameTag || '');

// build cleaned rows
const cleaned = labels
    .slice(1) // skip header
    .map((row) => ({
        address: (row[0] || '').replace(/"/g, ''),
        chainId: row[1] || '',
        label: normalize(row[2] || ''),
        nameTag: normalize(row[3] || ''),
    }))
    // require some naming signal; allow exact known entrypoints even if nameTag is empty
    .filter((row) => row.nameTag || isExactEntrypoint(row.label))
    // mainnet only
    .filter((row) => row.chainId === '1')
    .filter(
        (row) =>
            !labelContainsBlacklistedWord(row.label) &&
            !labelContainsBlacklistedWord(row.nameTag),
    )
    .filter((row) => isProtocol(row.label) || isProtocol(row.nameTag))
    .filter((row) => isFunction(row.label) || isFunction(row.nameTag))
    .filter((row) => {
        const text = `${row.label} ${row.nameTag}`;
        if (allowIfProtocolSpecific(text)) return true;
        return isNotExcluded(text);
    });

// dedupe by address
const uniqueByAddress = Object.values(
    cleaned.reduce((acc, row) => {
        if (!row.address) {
            return acc;
        }
        acc[row.address] = row;
        return acc;
    }, {}),
);

// final structural selection of execution entrypoints
const HARD_REJECT = [
    'token',
    'adapter',
    'factory',
    'registry',
    'oracle',
    'data provider',
    'configurator',
    'admin',
    'reward',
    'govern',
    'v1',
    'deprecated',
];

const protocolRules = {
    // Router-driven protocols
    uniswap: (name) => name.includes('router') || name.includes('universal router'),
    sushi: (name) => name.includes('router') || name.includes('route processor'),
    pendle: (name) => name.includes('router') && !name.includes('static'),
    frax: (name) =>
        name.includes('fraxswap') &&
        name.includes('router') &&
        !name.includes('v1') &&
        !name.includes('factory'),

    // Lending / pool-driven protocols
    aave: (name) =>
        name.includes('pool v3') ||
        name.includes('pool') ||
        name.includes('lending pool'),
    morpho: (name) =>
        name === 'morpho morpho' ||
        name.includes('morpho blue') ||
        name.includes('morpho: morpho'),
    // Spark is an ambiguous word; require canonical "spark:" namespace or SparkLend.
    spark: (name) => name.startsWith('spark ') || name.startsWith('spark:') || name.includes('sparklend'),
};

const finalEntrypoints = uniqueByAddress.filter((row) => {
    // Empty nameTags have no signal
    if (!row.nameTag) return false;

    const text = `${row.label} ${row.nameTag}`;
    const protocol = protocolKeywords.find((p) => text.includes(p));
    if (!protocol) return false;

    // Must be owned by the protocol — nameTag starts with the protocol keyword
    if (!isPrimaryOwned(row.nameTag, protocol)) return false;

    // Hard rejection layer
    if (HARD_REJECT.some((k) => text.includes(k))) return false;

    // Reject pool/AMM instances identified by percentage weight configs
    if (hasPoolWeights(row.nameTag)) return false;

    // Reject SushiSwap LP token contracts
    if (isSushiLP(row.nameTag)) return false;

    // Reject simple LP pairs like "sushiswap eth usdc"
    if (isLiquidityPair(row.nameTag)) return false;

    // Reject third-party integrations (gearbox using uniswap router, etc.)
    if (isIntegration(text)) return false;

    // Reject internal infrastructure
    if (isInfra(text)) return false;

    // Protocol-specific entrypoint rules (critical for lending + ambiguous names)
    const rule = protocolRules[protocol];
    if (rule && !rule(row.nameTag)) return false;

    // Core gate: after stripping the brand compound word, the remaining
    // text must describe a structural function — not a token name or arbitrary word
    if (!hasStructuralName(row.nameTag, protocol)) return false;

    return true;
});

// group by protocol keyword for the final entrypoints only
const groupByProtocol = {};

finalEntrypoints.forEach((row) => {
    const source = `${row.label} ${row.nameTag}`;
    const protocol = protocolKeywords.find((p) => source.includes(p));
    if (!protocol) {
        return;
    }
    if (!groupByProtocol[protocol]) {
        groupByProtocol[protocol] = [];
    }
    groupByProtocol[protocol].push(row);
});

// basic stats for now – this is your high-signal registry input
// console.log('Total rows (including header):', labels.length);
// console.log('Cleaned rows (post protocol+function+blacklist):', cleaned.length);
// console.log('Unique addresses:', uniqueByAddress.length);
// console.log(
//     'Protocols with at least one entry:',
//     Object.keys(groupByProtocol).length,
// );

// uncomment to inspect a specific protocol group, e.g. uniswap
// console.dir(groupByProtocol['uniswap'], { depth: null });
// console.log(groupByProtocol);
// Export flat registry entries for downstream consumption
const flatRegistry = Object.entries(groupByProtocol).flatMap(([protocol, rows]) =>
    rows.map((r) => ({
        address: r.address,
        chainId: r.chainId,
        protocol,
        nameTag: r.nameTag,
        label: r.label,
    })),
);

fs.writeFileSync(
    path.join(__dirname, 'registry.json'),
    JSON.stringify(flatRegistry, null, 2),
);
*/