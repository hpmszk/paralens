import assert from "node:assert/strict";
import { test } from "node:test";
import { recoverTypedDataAddress } from "viem";
import { generatePrivateKey, privateKeyToAccount } from "viem/accounts";
import { ParaLens, PaymentRequiredError, ParaLensError } from "../src/index.js";
import { handle } from "../src/mcp.js";

const PAY_TO = "0x65051460826932BF712A804f04254e4b5032A2d7";
const USDC = "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913";
const accept = (over = {}) => ({ scheme: "exact", network: "eip155:8453", amount: "10000", asset: USDC, payTo: PAY_TO, maxTimeoutSeconds: 60, extra: { name: "USD Coin", version: "2" }, ...over });
const json = (status, body, headers = {}) => new Response(JSON.stringify(body), { status, headers });
const b64 = (v) => Buffer.from(JSON.stringify(v)).toString("base64");

/** A server that wants payment, then answers `then`. Records what it was sent. */
function server(accepts, then = () => json(200, { ok: 1 }, { "PAYMENT-RESPONSE": b64({ success: true, transaction: "0xabc", network: "eip155:8453" }) })) {
  const seen = [];
  const fetch = async (url, init) => {
    const paid = init.headers["PAYMENT-SIGNATURE"];
    if (!paid) return json(402, { x402Version: 2, resource: { url }, accepts });
    seen.push(JSON.parse(Buffer.from(paid, "base64").toString()));
    return then();
  };
  return { seen, fetch };
}
const signer = () => privateKeyToAccount(generatePrivateKey());

test("signs exactly what was asked, and the signature recovers to the payer", async () => {
  const s = server([accept()]);
  const account = signer();
  const payments = [];
  const c = new ParaLens({ fetch: s.fetch, signer: account, onPayment: (p) => payments.push(p) });
  assert.deepEqual(await c.explainContract(1, PAY_TO), { ok: 1 });
  const [{ x402Version, accepted, payload }] = s.seen;
  assert.equal(x402Version, 2);
  assert.deepEqual(accepted, accept());
  assert.equal(payload.authorization.to, PAY_TO);
  assert.equal(payload.authorization.value, "10000");
  const a = payload.authorization;
  const who = await recoverTypedDataAddress({
    domain: { name: "USD Coin", version: "2", chainId: 8453, verifyingContract: USDC },
    types: { TransferWithAuthorization: ["from:address", "to:address", "value:uint256", "validAfter:uint256", "validBefore:uint256", "nonce:bytes32"].map((x) => ({ name: x.split(":")[0], type: x.split(":")[1] })) },
    primaryType: "TransferWithAuthorization",
    message: { ...a, value: BigInt(a.value), validAfter: BigInt(a.validAfter), validBefore: BigInt(a.validBefore) },
    signature: payload.signature,
  });
  assert.equal(who, account.address);
  assert.equal(c.spentUsd, 0.01);
  assert.equal(payments[0].transaction, "0xabc");
});

test("never signs without a signer, over a cap, or for another asset or network", async () => {
  const refuse = async (accepts, options, code) => {
    const s = server(accepts);
    await assert.rejects(new ParaLens({ fetch: s.fetch, ...options }).explainContract(1, PAY_TO), (e) => e instanceof PaymentRequiredError && e.code === code);
    assert.equal(s.seen.length, 0);
  };
  await refuse([accept()], {}, "payment_required");
  await refuse([accept({ amount: "300000" })], { signer: signer() }, "over_call_cap");
  await refuse([accept({ asset: PAY_TO })], { signer: signer() }, "unsupported_payment");
  await refuse([accept({ network: "eip155:1" })], { signer: signer() }, "unsupported_payment");
  await refuse([accept({ network: "eip155:84532", asset: "0x036CbD53842c5426634e7929541eC2318f3dCF7e" })], { signer: signer() }, "unsupported_payment");
});

test("the total cap holds for calls made at the same time", async () => {
  const s = server([accept()]);
  const c = new ParaLens({ fetch: s.fetch, signer: signer(), maxTotalUsd: 0.02 });
  const done = await Promise.allSettled(Array.from({ length: 5 }, () => c.explainContract(1, PAY_TO)));
  assert.equal(done.filter((d) => d.status === "fulfilled").length, 2);
  assert.equal(s.seen.length, 2);
  assert.equal(c.spentUsd, 0.02);
});

test("a failed call is not counted; a lost connection after paying is, and is not retried", async () => {
  const failed = server([accept()], () => json(502, { error: { code: "chain_unavailable", message: "try later" } }));
  const c = new ParaLens({ fetch: failed.fetch, signer: signer() });
  await assert.rejects(c.explainContract(1, PAY_TO), (e) => e instanceof ParaLensError && e.code === "chain_unavailable" && e.status === 502);
  assert.equal(c.spentUsd, 0);
  const lost = server([accept()], () => { throw new Error("reset"); });
  const d = new ParaLens({ fetch: lost.fetch, signer: signer() });
  await assert.rejects(d.explainContract(1, PAY_TO), { code: "payment_unknown" });
  assert.equal(lost.seen.length, 1);
  assert.equal(d.spentUsd, 0.01);
});

test("the MCP bridge pays for paid tools and forwards the rest", async () => {
  const s = server([accept()]);
  const fetch = (url, init) => (url.endsWith("/mcp") ? json(200, { result: { tools: [], echoed: JSON.parse(init.body).params.name } }) : s.fetch(url, init));
  const c = new ParaLens({ fetch, signer: signer() });
  const init = await handle(c, { id: 0, method: "initialize", params: { protocolVersion: "2025-06-18" } });
  assert.equal(init.result.protocolVersion, "2025-06-18");
  assert.equal(await handle(c, { method: "notifications/initialized" }), null);
  const paid = await handle(c, { id: 1, method: "tools/call", params: { name: "explain_contract", arguments: { chain_id: 1, address: PAY_TO } } });
  assert.deepEqual(paid.result.structuredContent, { ok: 1 });
  const free = await handle(c, { id: 2, method: "tools/call", params: { name: "check_recipient", arguments: {} } });
  assert.equal(free.result.echoed, "check_recipient");
  const unpaid = await handle(new ParaLens({ fetch }), { id: 3, method: "tools/call", params: { name: "explain_contract", arguments: { chain_id: 1, address: PAY_TO } } });
  assert.equal(unpaid.result.isError, true);
  assert.match(unpaid.result.content[0].text, /costs \$0\.01/);
  assert.equal((await handle(c, { id: 4, method: "nope" })).error.code, -32601);
});
