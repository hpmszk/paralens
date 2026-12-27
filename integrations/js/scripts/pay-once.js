// One real $0.01 call, run by the wallet's owner through scripts/pay-test.sh.
import { createInterface } from "node:readline/promises";
import { mnemonicToAccount, privateKeyToAccount } from "viem/accounts";
import { ParaLens } from "../src/index.js";

const USDC = "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913";
const { PAYER_PRIVATE_KEY: key, WALLET_REC_PHASE: phrase, BASE_PUBLIC_RPC = "https://mainnet.base.org" } = process.env;

let account;
try {
  account = key ? privateKeyToAccount(key) : mnemonicToAccount(phrase.trim().replace(/\s+/g, " "));
} catch {
  // The library's own message could quote the secret, so it is not shown.
  console.error("No usable wallet: set PAYER_PRIVATE_KEY, or WALLET_REC_PHASE with a 12 or 24 word phrase.");
  process.exit(1);
}

const res = await fetch(BASE_PUBLIC_RPC, {
  method: "POST",
  headers: { "content-type": "application/json" },
  body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "eth_call", params: [{ to: USDC, data: "0x70a08231" + account.address.slice(2).padStart(64, "0") }, "latest"] }),
});
const balance = Number(BigInt((await res.json()).result)) / 1e6;
console.log(`Wallet  ${account.address}\nBalance $${balance} USDC on Base`);
if (balance < 0.01) {
  console.error("This wallet needs at least $0.01 of USDC on Base. USDC on other chains doesn't count.");
  process.exit(1);
}

const rl = createInterface({ input: process.stdin, output: process.stdout });
const answer = await rl.question("Pay $0.01 for one contract explanation? Type yes: ");
rl.close();
if (answer.trim().toLowerCase() !== "yes") {
  console.log("Nothing was signed or paid.");
  process.exit(0);
}

let payment = null;
const client = new ParaLens({ signer: account, maxPerCallUsd: 0.02, maxTotalUsd: 0.02, onPayment: (p) => (payment = p) });
try {
  const answered = await client.explainContract(8453, USDC);
  console.log(`\nAnswer   ${answered.summary}`);
  const tx = payment?.transaction;
  console.log(tx ? `Payment  https://basescan.org/tx/${tx}` : "Paid, but the receipt carried no transaction id.");
} catch (err) {
  console.error(`\nThe call failed: ${err.message}`);
  process.exit(1);
}
