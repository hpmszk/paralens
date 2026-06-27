export type ExampleCategory =
  | "trading"
  | "defi"
  | "movement"
  | "deploy"
  | "approval"
  | "market"
  | "failed"
  | "complex";

export type ExampleTx = {
  label: string;
  description: string;
  hash: string;
  category: ExampleCategory;
  featured?: boolean;
};

const CATEGORY_LABEL: Record<ExampleCategory, string> = {
  trading: "Trading",
  defi: "DeFi",
  movement: "Movement",
  deploy: "Deploy",
  approval: "Approval",
  market: "Market",
  failed: "Failed",
  complex: "Complex",
};

export function exampleCategoryLabel(category: ExampleCategory) {
  return CATEGORY_LABEL[category];
}

export const examples: ExampleTx[] = [
  {
    label: "Aggregated swap",
    description: "MEV searcher triple aggregated swap via Uniswap V3/WETH",
    hash: "0x80cca5d01e0be7e7a40d392ea24d07ec6c20671438d51c50840689f49a589159",
    category: "trading",
    featured: true,
  },
  {
    label: "Contract interaction",
    description: "Flagged exploiter, 44-pool dust churn (receive-only)",
    hash: "0x464c8431499634cddc9c2aad20190448ba3a7ffb93d537089f154086cb6b09da",
    category: "complex",
    featured: true,
  },
  {
    label: "Contract deployment",
    description: "CREATE2 ring-pair deployment, zero value",
    hash: "0x356ffba4ae1b847bf3244d147c8496c2dac691e1198ae91eca46625be3e2a7d6",
    category: "deploy",
  },
  {
    label: "Simple transfer",
    description: "Plain ETH transfer",
    hash: "0x38621119164f6adff4fa4d3e3dc98704c0e8e0deb685c7edc799eec6a8e4a316",
    category: "movement",
  },
  {
    label: "Non-economic",
    description: "Contract call with no value movement",
    hash: "0xbb426e9b398f03fe1ca205fa360256cac89d5adc7f1766db253d84530b178b2e",
    category: "movement",
  },
  {
    label: "Arbitrage",
    description: "WETH cyclic arb bot (Uniswap V2/V3)",
    hash: "0x26120e441b1d75fdfd45e1fe28cbd0f081b5b99d5dd68b3f75cf82419cb7021e",
    category: "trading",
    featured: true,
  },
  {
    label: "DEX swap",
    description: "Multi-hop swap via WETH",
    hash: "0xde2fdf059ba7b5a5d135f771622e87b986c906bedf255befa415eb2a6228f99c",
    category: "trading",
  },
  {
    label: "Approval only",
    description: "Token allowance setup, no swap",
    hash: "0x8906e9f2aff653fd8de90995fdf4142c567d8415a420aca9c16263d1e8cc4d07",
    category: "approval",
  },
  {
    label: "NFT purchase",
    description: "BAYC #6105 purchase via Safe",
    hash: "0x3b58e50caebe8bd0ef485cf2050963aa01b3605b7a96ef13584de5b3b6701b22",
    category: "market",
  },
  {
    label: "NFT sale",
    description: "BAYC sale via Seaport + WETH unwrap",
    hash: "0xc66a6e9e3dcbcd513ca3f1c06d38cd241ff532cc3570b5ca2cc02471396c9cad",
    category: "market",
  },
  {
    label: "Bridge",
    description: "ETH bridge out via Across",
    hash: "0xff491c4f1d01b4497f816b92dd69257b98f1c6e4c256a0b31ce0fdfe3256da32",
    category: "movement",
  },
  {
    label: "Borrow",
    description: "Aave V3 USDT borrow",
    hash: "0x11a462f6a9dc752a1aa9307f43237a19627c6218aea92bc22c20f405cbd55cb8",
    category: "defi",
  },
  {
    label: "Lending deposit",
    description: "Aave deposit/withdraw cycle",
    hash: "0x18883f05a81ca8932cb1db025b0b66f226359ed0bf4b1431664ae98de8503739",
    category: "defi",
  },
  {
    label: "Lending withdraw",
    description: "Compound V3 withdraw",
    hash: "0x11027d5693c9913bb1dd034e285dad4d8622698b19a7c4f9193b427b8ba6ffed",
    category: "defi",
  },
  {
    label: "Repay",
    description: "Aave V3 loan repayment",
    hash: "0x4b5f2ef537bb3325222a9294ebe691330d6514c329800852f05700fcc1971b8b",
    category: "defi",
  },
  {
    label: "LP add",
    description: "Uniswap V3 liquidity provision (NFT position)",
    hash: "0x729be0e656a73f927f7c3f65d7bf2f2c178e7d3d5800be529f47719441ccbf9f",
    category: "defi",
  },
  {
    label: "LP remove",
    description: "Uniswap V3 liquidity removal",
    hash: "0xdf7366b4acf55e5b526d8e743558a216667a42eaed3b1546f72aec0505732e9c",
    category: "defi",
  },
  {
    label: "Reverted",
    description: "Failed tx, gas spent only",
    hash: "0x3dbf8c2d0affea00dc8619190ef0b35cceebd222a5aae6c6d29d59a3330600cd",
    category: "failed",
    featured: true,
  },
  {
    label: "Flash-funded arbitrage",
    description: "Balancer flash loan + WETH arb",
    hash: "0x9ab93c1ccb106185038ad69556a3dd6e5bfe2e9ab6d5e0956526e864712fad5d",
    category: "trading",
    featured: true,
  },
  {
    label: "CoW limit order",
    description: "CoW Protocol limit order placement",
    hash: "0x54a16e7a6b41842a8d64dbcec72e8f8fdac5d19fc93471f2f6f2ee1ebeed34da",
    category: "trading",
  },
];

const ROW_COUNT = 3;

export function exampleRows(items: ExampleTx[] = examples, rows = ROW_COUNT): ExampleTx[][] {
  const chunkSize = Math.ceil(items.length / rows);
  return Array.from({ length: rows }, (_, index) => {
    const start = index * chunkSize;
    return items.slice(start, start + chunkSize);
  }).filter((row) => row.length > 0);
}
