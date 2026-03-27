//! Receipt token detection — identifies tokens that represent protocol positions
//! (stETH, cTokens, aTokens, LP tokens) rather than independent economic value.
//!
//! When a receipt token is involved in a round-trip, it should NOT trigger
//! flash loan classification — it's a deposit/withdraw cycle, not a flash loan.

use alloy_primitives::Address;
use std::collections::HashSet;
use std::sync::LazyLock;

/// Mutable registry for receipt tokens.
#[derive(Clone, Debug, Default)]
pub struct ReceiptTokenRegistry {
    tokens: HashSet<Address>,
}

impl ReceiptTokenRegistry {
    pub fn new() -> Self {
        Self {
            tokens: KNOWN_RECEIPT_TOKENS.clone(),
        }
    }

    pub fn register(&mut self, addr: Address) {
        self.tokens.insert(addr);
    }

    pub fn is_receipt_token(&self, addr: &Address) -> bool {
        self.tokens.contains(addr)
    }

    pub fn len(&self) -> usize {
        self.tokens.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }
}

/// Check if an address is a known receipt token using the built-in static registry.
pub fn is_receipt_token(addr: &Address) -> bool {
    KNOWN_RECEIPT_TOKENS.contains(addr)
}

fn parse_addr(hex: &str) -> Address {
    hex.parse::<Address>().expect("invalid hardcoded address")
}

static KNOWN_RECEIPT_TOKENS: LazyLock<HashSet<Address>> = LazyLock::new(|| {
    let mut s = HashSet::new();

    // === Lido ===
    // stETH
    s.insert(parse_addr("0xae7ab96520DE3A18E5e111B5EaAb095312D7fE84"));
    // wstETH
    s.insert(parse_addr("0x7f39C581F595B53c5cb19bD0b3f8dA6c935E2Ca0"));

    // === Rocket Pool ===
    // rETH
    s.insert(parse_addr("0xae78736Cd615f374D3085123A210448E74Fc6393"));

    // === Compound V2 cTokens (major markets) ===
    // cETH
    s.insert(parse_addr("0x4Ddc2D193948926D02f9B1fE9e1daa0718270ED5"));
    // cDAI
    s.insert(parse_addr("0x5d3a536E4D6DbD6114cc1Ead35777bAB948E3643"));
    // cUSDC
    s.insert(parse_addr("0x39AA39c021dfbaE8faC545936693aC917d5E7563"));
    // cUSDT
    s.insert(parse_addr("0xf650C3d88D12dB855b8bf7D11Be6C55A4e07dCC9"));
    // cWBTC
    s.insert(parse_addr("0xccF4429DB6322D5C611ee964527D42E5d685DD6a"));

    // === Aave V2 aTokens (major markets) ===
    // aWETH
    s.insert(parse_addr("0x030bA81f1c18d280636F32af80b9AAd02Cf0854e"));
    // aDAI
    s.insert(parse_addr("0x028171bCA77440897B824Ca71d1c56caC55b68A3"));
    // aUSDC
    s.insert(parse_addr("0xBcca60bB61934080951369a648Fb03DF4F96263C"));
    // aUSDT
    s.insert(parse_addr("0x3Ed3B47Dd13EC9a98b44e6204A523E766B225811"));

    // === Aave V3 aTokens (Ethereum, major markets) ===
    // aEthWETH
    s.insert(parse_addr("0x4d5F47FA6A74757f35C14fD3a6Ef8E3C9BC514E8"));
    // aEthDAI
    s.insert(parse_addr("0x018008bfb33d285247A21d44E50697654f754e63"));
    // aEthUSDC
    s.insert(parse_addr("0x98C23E9d8f34FEFb1B7BD6a91B7FF122F4e16F5c"));

    // === Maker / sDAI ===
    // sDAI (savings DAI)
    s.insert(parse_addr("0x83F20F44975D03b1b09e64809B757c47f942BEeA"));

    // === Frax ===
    // sfrxETH
    s.insert(parse_addr("0xac3E018457B222d93114458476f3E3416Abbe38F"));

    // === cbETH (Coinbase staked ETH) ===
    s.insert(parse_addr("0xBe9895146f7AF43049ca1c1AE358B0541Ea49704"));

    s
});
