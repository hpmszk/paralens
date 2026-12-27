// A local MCP server (stdio) in front of the remote one. Chat apps can't attach
// an x402 payment; this pays for them, inside the client's caps.
import { createInterface } from "node:readline";

const VERSIONS = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const PAID = {
  explain_contract: (c, a) => c.explainContract(a.chain_id, a.address),
  analyze_transaction: (c, a) => c.analyzeTransaction(a.chain_id, a.tx_hash),
};

async function remote(client, method, params) {
  const response = await client.fetch(`${client.baseUrl}/mcp`, {
    method: "POST",
    headers: { "content-type": "application/json", accept: "application/json, text/event-stream", "MCP-Protocol-Version": "2025-06-18" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
  });
  const reply = await response.json();
  if (!reply.result) throw Object.assign(new Error(reply.error?.message ?? `HTTP ${response.status}`), { rpc: reply.error?.code });
  return reply.result;
}

/** The reply to one message, or null for a notification. */
export async function handle(client, message) {
  const { id, method, params = {} } = message;
  if (id === undefined || id === null) return null;
  const ok = (result) => ({ jsonrpc: "2.0", id, result });
  const fail = (code, text) => ({ jsonrpc: "2.0", id, error: { code, message: text } });
  try {
    switch (method) {
      case "initialize":
        return ok({
          protocolVersion: VERSIONS.includes(params.protocolVersion) ? params.protocolVersion : VERSIONS[0],
          capabilities: { tools: {} },
          serverInfo: { name: "paralens", version: "0.1.0" },
          instructions: `ParaLens explains Ethereum (chain 1) and Base (chain 8453) contracts and transactions with evidence, and checks an address before you pay it. ${
            client.signer ? `Paid tools spend USDC on Base, at most $${Number(client.maxTotal) / 1e6} in this session.` : "No wallet is configured, so only free tools work."
          }`,
        });
      case "ping":
        return ok({});
      case "tools/list":
        return ok({ tools: (await remote(client, "tools/list", {})).tools });
      case "tools/call": {
        const paid = Object.hasOwn(PAID, params.name) ? PAID[params.name] : null;
        if (!paid) return ok(await remote(client, "tools/call", { name: params.name, arguments: params.arguments ?? {} }));
        try {
          const value = await paid(client, params.arguments ?? {});
          return ok({ content: [{ type: "text", text: JSON.stringify(value) }], structuredContent: value, isError: false });
        } catch (error) {
          return ok({ content: [{ type: "text", text: `${error.code ?? "error"}: ${error.message}` }], isError: true });
        }
      }
      default:
        return fail(-32601, "method not found");
    }
  } catch (error) {
    return fail(error.rpc ?? -32603, error.message);
  }
}

export async function serveMcp(client, input = process.stdin, output = process.stdout) {
  const pending = new Set();
  for await (const line of createInterface({ input })) {
    if (!line.trim()) continue;
    let message;
    try {
      message = JSON.parse(line);
    } catch {
      output.write(`${JSON.stringify({ jsonrpc: "2.0", id: null, error: { code: -32700, message: "parse error" } })}\n`);
      continue;
    }
    const work = handle(client, message).then((reply) => reply && output.write(`${JSON.stringify(reply)}\n`));
    pending.add(work);
    work.finally(() => pending.delete(work));
  }
  await Promise.all(pending);
}
