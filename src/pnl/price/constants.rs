//! Canonical on-chain addresses, init code hashes, fee tiers, and known-token metadata.
//!
//! Stablecoins and their decimals are loaded at init from `config/stablecoins.json`
//! (relative to CWD). If the file is missing or unparseable, a hardcoded fallback set
//! is used so the engine never panics on startup.

use alloy_primitives::Address;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

// ---------------------------------------------------------------------------
// Uniswap factories & init code hashes  (Ethereum mainnet)
// ---------------------------------------------------------------------------

pub const UNISWAP_V2_FACTORY: Address = address("0x5C69bEe701ef814a2B6a3EDD4B1652CB9cc5aA6f");
pub const UNISWAP_V3_FACTORY: Address = address("0x1F98431c8aD98523631AE4a59f267346ea31F984");

/// keccak256(Uniswap V2 Pair bytecode)
pub const UNISWAP_V2_INIT_CODE_HASH: [u8; 32] =
    hex_bytes("96e8ac4277198ff8b6f785478aa9a39f403cb768dd02cbee326c3e7da348845f");

/// keccak256(Uniswap V3 Pool bytecode)
pub const UNISWAP_V3_INIT_CODE_HASH: [u8; 32] =
    hex_bytes("e34f199b19b2b4f47f68442619d555527d244f78a3297ea89325f843f87b8b54");

/// Uniswap V3 fee tiers in hundredths of a basis point.
pub const V3_FEE_TIERS: [u32; 3] = [500, 3000, 10_000];

// ---------------------------------------------------------------------------
// Chainlink feeds  (Ethereum mainnet)
// ---------------------------------------------------------------------------

pub const CHAINLINK_ETH_USD: Address = address("0x5f4eC3Df9cbd43714FE2740f5E3616155c5b8419");

// ---------------------------------------------------------------------------
// Well-known tokens  (Ethereum mainnet)
// ---------------------------------------------------------------------------

pub const WETH: Address = address("0xC02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2");
pub const USDC: Address = address("0xA0b86991c6218b36c1d19D4a2e9Eb0cE3606eB48");
pub const USDT: Address = address("0xdAC17F958D2ee523a2206206994597C13D831ec7");
pub const DAI: Address = address("0x6B175474E89094C44Da98b954EedeAC495271d0F");
pub const LUSD: Address = address("0x5f98805A4E8be255a32880FDeC7F6728C6568bA0");
pub const FRAX: Address = address("0x853d955aCEf822Db058eb8505911ED77F175b99e");
pub const WBTC: Address = address("0x2260FAC5E5542a773Aa44fBCfeDf7C193bc2C599");

/// Quote tokens tried (in priority order) when searching for DEX pools.
pub const QUOTE_TOKENS: [Address; 3] = [USDC, USDT, WETH];

/// Stablecoins pegged 1:1 to USD.
/// Loaded from `config/stablecoins.json` at init; falls back to hardcoded set.
pub static STABLECOINS: LazyLock<HashSet<Address>> = LazyLock::new(|| {
    let (addrs, _) = load_stablecoins_json();
    addrs
});

/// Decimals for stablecoins loaded from JSON (merged into KNOWN_DECIMALS).
static STABLECOIN_DECIMALS: LazyLock<HashMap<Address, u8>> = LazyLock::new(|| {
    let (_, decimals) = load_stablecoins_json();
    decimals
});

/// Liquid staking tokens pegged to ETH (for peg-pair detection).
pub static LST_ETH: LazyLock<HashSet<Address>> = LazyLock::new(|| {
    [
        address("0xae7ab96520DE3A18E5e111B5EaAb095312D7fE84"), // stETH
        address("0x7f39C581F595B53c5cb19bD0b3f8dA6c935E2Ca0"), // wstETH
        address("0xae78736Cd615f374D3085123A210448E74Fc6393"), // rETH
        address("0xBe9895146f7AF43049ca1c1AE358B0541Ea49704"), // cbETH
    ]
    .into_iter()
    .collect()
});

/// Wrapped-asset parity map: wrapped -> underlying `AssetId` equivalent.
/// For pricing, these resolve to the underlying asset's price.
pub static WRAPPED_PARITY: LazyLock<HashMap<Address, WrappedMapping>> = LazyLock::new(|| {
    let mut m = HashMap::new();
    m.insert(WETH, WrappedMapping::NativeEth);
    // stETH treated as 1:1 ETH
    m.insert(
        address("0xae7ab96520DE3A18E5e111B5EaAb095312D7fE84"),
        WrappedMapping::NativeEth,
    );
    // wstETH (wrapped stETH) treated as 1:1 ETH
    m.insert(
        address("0x7f39C581F595B53c5cb19bD0b3f8dA6c935E2Ca0"),
        WrappedMapping::NativeEth,
    );
    m
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WrappedMapping {
    NativeEth,
}

/// Known token decimals (avoids on-chain call for common tokens).
/// Merges hardcoded well-known tokens with stablecoin decimals from JSON.
pub static KNOWN_DECIMALS: LazyLock<HashMap<Address, u8>> = LazyLock::new(|| {
    let mut m = HashMap::new();
    m.insert(WETH, 18);
    m.insert(USDC, 6);
    m.insert(USDT, 6);
    m.insert(DAI, 18);
    m.insert(LUSD, 18);
    m.insert(FRAX, 18);
    m.insert(WBTC, 8);
    m.insert(address("0x514910771AF9Ca656af840dff83E8264EcF986CA"), 18); // LINK
    m.insert(address("0x1f9840a85d5aF5bf1D1762F925BDADdC4201F984"), 18); // UNI
    m.insert(address("0x7Fc66500c84A76Ad7e9c93437bFc5Ac33E2DDaE9"), 18); // AAVE
    m.insert(address("0x9f8F72aA9304c8B593d555F12eF6589cC3A579A2"), 18); // MKR
    m.insert(address("0xC011a73ee8576Fb46F5E1c5751cA3B9Fe0af2a6F"), 18); // SNX
    m.insert(address("0x6B3595068778DD592e39A122f4f5a5cF09C90fE2"), 18); // SUSHI
    m.insert(address("0xD533a949740bb3306d119CC777fa900bA034cd52"), 18); // CRV
    m.insert(address("0x4e3FBD56CD56c3e72c1403e103b45Db9da5B9D2B"), 18); // CVX
    m.insert(address("0xba100000625a3754423978a60c9317c58a424e3D"), 18); // BAL
    m.insert(address("0x111111111117dC0aa78b770fA6A738034120C302"), 18); // 1INCH
    m.insert(address("0xc00e94Cb662C3520282E6f5717214004A7f26888"), 18); // COMP
                                                                         // Merge stablecoin decimals from JSON (JSON wins on conflict).
    for (addr, dec) in STABLECOIN_DECIMALS.iter() {
        m.insert(*addr, *dec);
    }
    m
});

// ---------------------------------------------------------------------------
// Function selectors
// ---------------------------------------------------------------------------

pub const SEL_GET_RESERVES: [u8; 4] = [0x09, 0x02, 0xf1, 0xac]; // getReserves()
pub const SEL_TOKEN0: [u8; 4] = [0x0d, 0xfe, 0x16, 0x81]; // token0()
pub const SEL_TOKEN1: [u8; 4] = [0xd2, 0x12, 0x20, 0xa7]; // token1()
pub const SEL_SLOT0: [u8; 4] = [0x38, 0x50, 0xc7, 0xbd]; // slot0()
pub const SEL_OBSERVE: [u8; 4] = [0x88, 0x3b, 0xde, 0xf5]; // observe(uint32[])
pub const SEL_DECIMALS: [u8; 4] = [0x31, 0x3c, 0xe5, 0x67]; // decimals()
pub const SEL_LIQUIDITY: [u8; 4] = [0x1a, 0x68, 0x65, 0x02]; // liquidity()
pub const SEL_LATEST_ROUND_DATA: [u8; 4] = [0xfe, 0xaf, 0x96, 0x8c]; // latestRoundData()

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Compile-time–friendly hex-to-address helper.
const fn address(hex_str: &str) -> Address {
    Address::new(hex_to_20(hex_str))
}

const fn hex_to_20(s: &str) -> [u8; 20] {
    let b = s.as_bytes();
    let start = if b.len() > 2 && b[0] == b'0' && b[1] == b'x' {
        2
    } else {
        0
    };
    let mut out = [0u8; 20];
    let mut i = 0;
    while i < 20 {
        out[i] = (hex_nibble(b[start + i * 2]) << 4) | hex_nibble(b[start + i * 2 + 1]);
        i += 1;
    }
    out
}

const fn hex_bytes(s: &str) -> [u8; 32] {
    let b = s.as_bytes();
    let mut out = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        out[i] = (hex_nibble(b[i * 2]) << 4) | hex_nibble(b[i * 2 + 1]);
        i += 1;
    }
    out
}

const fn hex_nibble(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        b'A'..=b'F' => c - b'A' + 10,
        _ => panic!("invalid hex"),
    }
}

// ---------------------------------------------------------------------------
// Stablecoins JSON loader
// ---------------------------------------------------------------------------

/// Stablecoin confidence: slightly below 1.0 because depegs are possible.
pub const STABLECOIN_CONFIDENCE: f64 = 0.95;

#[derive(serde::Deserialize)]
struct StablecoinsFile {
    stablecoins: Vec<StablecoinEntry>,
}

#[derive(serde::Deserialize)]
struct StablecoinEntry {
    contract_address: String,
    #[allow(dead_code)]
    symbol: String,
    decimals: u8,
}

/// Load stablecoins from `config/stablecoins.json` (relative to CWD).
/// Returns `(address_set, decimals_map)`.
/// Falls back to hardcoded set if the file is missing or malformed.
fn load_stablecoins_json() -> (HashSet<Address>, HashMap<Address, u8>) {
    let fallback = || -> (HashSet<Address>, HashMap<Address, u8>) {
        let addrs: HashSet<Address> = [USDC, USDT, DAI, LUSD, FRAX].into_iter().collect();
        let decs: HashMap<Address, u8> = [(USDC, 6), (USDT, 6), (DAI, 18), (LUSD, 18), (FRAX, 18)]
            .into_iter()
            .collect();
        (addrs, decs)
    };

    let data = match std::fs::read_to_string("config/stablecoins.json") {
        Ok(d) => d,
        Err(_) => return fallback(),
    };
    let parsed: StablecoinsFile = match serde_json::from_str(&data) {
        Ok(p) => p,
        Err(e) => {
            eprintln!(
                "warning: config/stablecoins.json parse error: {e}; using hardcoded fallback"
            );
            return fallback();
        }
    };

    let mut addrs = HashSet::new();
    let mut decs = HashMap::new();
    for entry in &parsed.stablecoins {
        if let Ok(addr) = entry.contract_address.parse::<Address>() {
            addrs.insert(addr);
            decs.insert(addr, entry.decimals);
        }
    }

    if addrs.is_empty() {
        return fallback();
    }
    (addrs, decs)
}
