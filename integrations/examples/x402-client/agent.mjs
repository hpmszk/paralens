// An agent buying ParaLens answers with x402, from discovery to result.
//
//   PAYER_PRIVATE_KEY=0x... node agent.mjs tx       [chain] [tx_hash]
//   PAYER_PRIVATE_KEY=0x... node agent.mjs contract [chain] [address]
//   PAYER_PRIVATE_KEY=0x... node agent.mjs batch    [chain] [address,address,...]
//
// PARALENS_URL overrides https://api.paralens.ai. The key must hold USDC on a
// network ParaLens accepts (see /v1/pricing). Use a wallet that holds only the
// few cents these calls cost.
import { wrapFetchWithPaymentFromConfig, decodePaymentResponseHeader } from "@x402/fetch";
import { ExactEvmScheme } from "@x402/evm";
import { privateKeyToAccount } from "viem/accounts";

const base = process.env.PARALENS_URL ?? "https://api.paralens.ai";
const kind = process.argv[2] ?? "tx";
const chain = process.argv[3] ?? "1";
const arg = process.argv[4];
const WETH = "0xC02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2";

const ROUTES = {
  tx: {
    operation: "analyze_transaction",
    request: () => [`${base}/v1/transactions/${chain}/${arg ?? "0x782479bf5fdf18b4fb66f1d388a4f814130a054764b40658387e9247a42ca4db"}`],
  },
  contract: {
    operation: "explain_contract",
    request: () => [`${base}/v1/contracts/${chain}/${arg ?? WETH}`],
  },
  batch: {
    operation: "explain_contracts_batch",
    request: () => [
      `${base}/v1/contracts/batch`,
      {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ chain_id: Number(chain), addresses: (arg ?? WETH).split(",") }),
      },
    ],
  },
};
const route = ROUTES[kind];
if (!route) {
  console.error(`unknown kind ${kind}: use tx, contract or batch`);
  process.exit(2);
}
if (!process.env.PAYER_PRIVATE_KEY) {
  console.error("set PAYER_PRIVATE_KEY");
  process.exit(2);
}

// 1. Discover.
const root = await (await fetch(`${base}/`)).json();
console.log(`service: ${root.service} ${root.server_version}, payments ${root.payments.enabled}`);

// 2. Check the chain supports the operation before paying.
const caps = await (await fetch(root.links.capabilities)).json();
const row = caps.chains.find((c) => String(c.chain_id) === chain);
const status = row?.operations?.[route.operation]?.status;
console.log(`${route.operation} on chain ${chain}: ${status}`);
if (status !== "supported" && status !== "partial") process.exit(2);

// 3. Read the price.
const pricing = await (await fetch(root.links.pricing)).json();
const price = pricing.operations.find((o) => o.operation === route.operation);
const networks = pricing.networks.map((n) => n.network);
console.log(`price: $${price?.unit_price_usd} per ${price?.unit ?? "request"} on ${networks.join(", ") || "(payments off)"}`);

// 4-9. Request, receive 402, pay, retry: the x402 client does this.
const account = privateKeyToAccount(process.env.PAYER_PRIVATE_KEY);
const pay = wrapFetchWithPaymentFromConfig(fetch, {
  schemes: networks.map((network) => ({ network, client: new ExactEvmScheme(account) })),
});
const resp = await pay(...route.request());
const body = await resp.json();
console.log(`HTTP ${resp.status} request ${resp.headers.get("x-request-id")}`);
const settlement = resp.headers.get("PAYMENT-RESPONSE");
if (settlement) console.log("settlement:", decodePaymentResponseHeader(settlement));
if (!resp.ok) {
  console.log("not served:", JSON.stringify(body.error ?? body).slice(0, 300));
  process.exit(1);
}

// 10-11. Interpret, and use the result in the next step.
if (kind === "tx") {
  const r = body.report;
  console.log(`intent: ${r.classification.intent_label} (confidence ${r.classification.confidence})`);
  for (const s of r.steps.slice(0, 5)) console.log(`  - ${s.narrative}`);
  console.log(`limitations: ${body.meta.limitations.length}; seal ${r.seal?.output_hash?.slice(0, 18)}…`);
} else {
  console.log(JSON.stringify(body, null, 2).slice(0, 1500));
}
