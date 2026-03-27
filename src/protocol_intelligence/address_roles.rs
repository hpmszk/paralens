//! Address role classification — maps known addresses to their protocol roles.
//!
//! The registry is intentionally small and high-impact. Unknown addresses fall through
//! to structural inference. This is NOT a replacement for the scoring system.

use alloy_primitives::Address;
use std::collections::HashMap;
use std::sync::LazyLock;

/// Protocol-level role of an address in the EVM ecosystem.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AddressRole {
    /// DEX automated market maker pool (Uniswap, Sushi, Curve, etc.)
    DexPool,
    /// Lending protocol pool (Aave, Compound, Morpho, etc.)
    LendingPool,
    /// Aggregator/router that is NOT an economic actor (1inch, Paraswap, CoW, etc.)
    Router,
    /// Vault / yield aggregator (Yearn, ERC-4626 vaults, etc.)
    Vault,
    /// Token contract (WETH, stablecoins, etc.)
    Token,
    /// Staking contract (Lido, Rocket Pool, etc.)
    Staking,
    /// Unknown — not in registry, use structural inference.
    Unknown,
}

impl AddressRole {
    pub fn is_passthrough(&self) -> bool {
        matches!(self, AddressRole::Router)
    }
}

/// Mutable registry that can be extended at runtime.
#[derive(Clone, Debug, Default)]
pub struct AddressRoleRegistry {
    entries: HashMap<Address, AddressRole>,
}

impl AddressRoleRegistry {
    pub fn new() -> Self {
        Self {
            entries: KNOWN_ADDRESSES.clone(),
        }
    }

    pub fn with_capacity(cap: usize) -> Self {
        let mut entries = HashMap::with_capacity(cap + KNOWN_ADDRESSES.len());
        entries.extend(KNOWN_ADDRESSES.iter());
        Self { entries }
    }

    pub fn register(&mut self, addr: Address, role: AddressRole) {
        self.entries.insert(addr, role);
    }

    pub fn classify(&self, addr: &Address) -> AddressRole {
        self.entries.get(addr).copied().unwrap_or(AddressRole::Unknown)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Classify an address using the built-in static registry.
pub fn classify_address(addr: &Address) -> AddressRole {
    KNOWN_ADDRESSES.get(addr).copied().unwrap_or(AddressRole::Unknown)
}

fn parse_addr(hex: &str) -> Address {
    hex.parse::<Address>().expect("invalid hardcoded address")
}

// Ethereum mainnet known addresses — high-impact, curated set.
static KNOWN_ADDRESSES: LazyLock<HashMap<Address, AddressRole>> = LazyLock::new(|| {
    let mut m = HashMap::new();

    // === Routers / Aggregators ===
    // 1inch v5 Router
    m.insert(parse_addr("0x1111111254EEB25477B68fb85Ed929f73A960582"), AddressRole::Router);
    // 1inch v6 Router
    m.insert(parse_addr("0x111111125421cA6dc452d289314280a0f8842A65"), AddressRole::Router);
    // Paraswap Augustus v5
    m.insert(parse_addr("0xDEF171Fe48CF0115B1d80b88dc8eAB59176FEe57"), AddressRole::Router);
    // CoW Protocol Settlement
    m.insert(parse_addr("0x9008D19f58AAbD9eD0D60971565AA8510560ab41"), AddressRole::Router);
    // 0x Exchange Proxy
    m.insert(parse_addr("0xDef1C0ded9bec7F1a1670819833240f027b25EfF"), AddressRole::Router);
    // Uniswap Universal Router
    m.insert(parse_addr("0x3fC91A3afd70395Cd496C647d5a6CC9D4B2b7FAD"), AddressRole::Router);
    // Uniswap Universal Router (V2)
    m.insert(parse_addr("0xEf1c6E67703c7BD7107eed8303Fbe6EC2554BF6B"), AddressRole::Router);
    // Uniswap V2 Router 02
    m.insert(parse_addr("0x7a250d5630B4cF539739dF2C5dAcb4c659F2488D"), AddressRole::Router);
    // Uniswap V3 SwapRouter
    m.insert(parse_addr("0xE592427A0AEce92De3Edee1F18E0157C05861564"), AddressRole::Router);
    // Uniswap V3 SwapRouter02
    m.insert(parse_addr("0x68b3465833fb72A70ecDF485E0e4C7bD8665Fc45"), AddressRole::Router);
    // SushiSwap Router
    m.insert(parse_addr("0xd9e1cE17f2641f24aE83637ab66a2cca9C378B9F"), AddressRole::Router);

    // === Lending Pools ===
    // Aave V2 LendingPool
    m.insert(parse_addr("0x7d2768dE32b0b80b7a3454c06BdAc94A69DDc7A9"), AddressRole::LendingPool);
    // Aave V3 Pool (Ethereum)
    m.insert(parse_addr("0x87870Bca3F3fD6335C3F4ce8392D69350B4fA4E2"), AddressRole::LendingPool);
    // Compound V2 Comptroller
    m.insert(parse_addr("0x3d9819210A31b4961b30EF54bE2aeD79B9c9Cd3B"), AddressRole::LendingPool);
    // Compound V3 (cUSDCv3)
    m.insert(parse_addr("0xc3d688B66703497DAA19211EEdff47f25384cdc3"), AddressRole::LendingPool);
    // Compound V3 (cWETHv3)
    m.insert(parse_addr("0xA17581A9E3356d9A858b789D68B4d866e593aE94"), AddressRole::LendingPool);
    // Morpho Blue
    m.insert(parse_addr("0xBBBBBbbBBb9cC5e90e3b3Af64bdAF62C37EEFFCb"), AddressRole::LendingPool);
    // Spark (Aave V3 fork) Pool
    m.insert(parse_addr("0xC13e21B648A5Ee794902342038FF3aDAB66BE987"), AddressRole::LendingPool);

    // === Staking ===
    // Lido stETH
    m.insert(parse_addr("0xae7ab96520DE3A18E5e111B5EaAb095312D7fE84"), AddressRole::Staking);
    // Lido wstETH
    m.insert(parse_addr("0x7f39C581F595B53c5cb19bD0b3f8dA6c935E2Ca0"), AddressRole::Staking);
    // Rocket Pool rETH
    m.insert(parse_addr("0xae78736Cd615f374D3085123A210448E74Fc6393"), AddressRole::Staking);

    // === Vaults ===
    // Yearn V2 USDC Vault
    m.insert(parse_addr("0xa354F35829Ae975e850e23e9615b11Da1B3dC4DE"), AddressRole::Vault);

    // === Tokens ===
    // WETH
    m.insert(parse_addr("0xC02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2"), AddressRole::Token);

    m
});
