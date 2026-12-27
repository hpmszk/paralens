#!/usr/bin/env node
import { ParaLens, ParaLensError, signerFromPrivateKey } from "./index.js";
import { serveMcp } from "./mcp.js";

const USAGE = `paralens: what a contract is, what a transaction did, and whether an address is a fake

  paralens check <wallet> <recipient>      is the recipient a planted lookalike? free
  paralens contract <chain> <address>      what a contract is and can do, $0.01
  paralens tx <chain> <hash>               what a transaction did, $0.02
  paralens pricing                         prices, free
  paralens mcp                             run as a local MCP server that can pay

Chains: 1 (Ethereum), 8453 (Base).

Paid calls use USDC on Base from PAYER_PRIVATE_KEY. Use a wallet that holds only
what you are ready to spend.
  PARALENS_MAX_USD   most this process may spend (default 1)
  PARALENS_URL       another server
`;

const [command, ...args] = process.argv.slice(2);
const env = process.env;

async function client() {
  return new ParaLens({
    baseUrl: env.PARALENS_URL,
    signer: env.PAYER_PRIVATE_KEY ? await signerFromPrivateKey(env.PAYER_PRIVATE_KEY) : null,
    maxTotalUsd: env.PARALENS_MAX_USD ?? 1,
    testnet: env.PARALENS_TESTNET === "1",
    onPayment: (p) => console.error(`paid $${p.usd} on ${p.network}, transaction ${p.transaction}`),
  });
}

const COMMANDS = {
  check: [2, (c, wallet, recipient) => c.checkRecipient(wallet, recipient)],
  contract: [2, (c, chain, address) => c.explainContract(chain, address)],
  tx: [2, (c, chain, hash) => c.analyzeTransaction(chain, hash)],
  pricing: [0, (c) => c.pricing()],
};

try {
  if (command === "mcp") {
    await serveMcp(await client());
  } else if (COMMANDS[command]?.[0] === args.length) {
    console.log(JSON.stringify(await COMMANDS[command][1](await client(), ...args), null, 2));
  } else {
    const help = !command || ["help", "--help", "-h"].includes(command);
    (help ? console.log : console.error)(USAGE);
    process.exitCode = help ? 0 : 2;
  }
} catch (error) {
  // Only known errors are printed whole: anything else could quote its input.
  console.error(error instanceof ParaLensError ? `${error.code}: ${error.message}` : `error: ${error.name}`);
  if (!(error instanceof ParaLensError)) console.error("check PAYER_PRIVATE_KEY (0x + 64 hex digits), PARALENS_URL and your connection");
  process.exitCode = 1;
}
