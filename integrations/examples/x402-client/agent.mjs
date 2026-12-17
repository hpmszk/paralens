// An agent buying one ParaLens answer with x402, from discovery to result.
//
//   PAYER_PRIVATE_KEY=0x... node agent.mjs [base_url] [chain] [tx_hash]
//
// The key must hold USDC on a network ParaLens accepts (see /v1/pricing).
// Never use a key that holds real funds for testing.
import { wrapFetchWithPaymentFromConfig, decodePaymentResponseHeader } from "@x402/fetch";
import { ExactEvmScheme } from "@x402/evm";
import { privateKeyToAccount } from "viem/accounts";

const base = process.argv[2] ?? "https://api.paralens.ai";
const chain = process.argv[3] ?? "1";
const hash = process.argv[4] ?? "0x782479bf5fdf18b4fb66f1d388a4f814130a054764b40658387e9247a42ca4db";

// 1. Discover.
const root = await (await fetch(`${base}/`)).json();
console.log(`service: ${root.service} ${root.server_version}, payments ${root.payments.enabled}`);

// 2. Check the chain supports the operation before paying.
const caps = await (await fetch(root.links.capabilities)).json();
const row = caps.chains.find((c) => String(c.chain_id) === chain);
const status = row?.operations?.analyze_transaction?.status;
console.log(`analyze_transaction on chain ${chain}: ${status}`);
if (status !== "supported" && status !== "partial") process.exit(2);

// 3. Read the price.
const pricing = await (await fetch(root.links.pricing)).json();
const price = pricing.operations.find((o) => o.operation === "analyze_transaction");
const networks = pricing.networks.map((n) => n.network);
console.log(`price: $${price.unit_price_usd} on ${networks.join(", ") || "(payments off)"}`);

// 4-9. Request, receive 402, pay, retry: the x402 client does this.
const account = privateKeyToAccount(process.env.PAYER_PRIVATE_KEY);
const pay = wrapFetchWithPaymentFromConfig(fetch, {
  schemes: networks.map((network) => ({ network, client: new ExactEvmScheme(account) })),
});
const resp = await pay(`${base}/v1/transactions/${chain}/${hash}`);
const body = await resp.json();
console.log(`HTTP ${resp.status} request ${resp.headers.get("x-request-id")}`);
const settlement = resp.headers.get("PAYMENT-RESPONSE");
if (settlement) console.log("settlement:", decodePaymentResponseHeader(settlement));
if (!resp.ok) {
  console.log("not served:", JSON.stringify(body.error ?? body).slice(0, 300));
  process.exit(1);
}

// 10-11. Interpret, and use the result in the next step.
const r = body.report;
console.log(`intent: ${r.classification.intent_label} (confidence ${r.classification.confidence})`);
for (const s of r.steps.slice(0, 5)) console.log(`  - ${s.narrative}`);
console.log(`limitations: ${body.meta.limitations.length}; seal ${r.seal?.output_hash?.slice(0, 18)}…`);
