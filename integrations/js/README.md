# paralens (JavaScript)

Client for the [ParaLens](https://paralens.ai) API: what a contract is, what a transaction did, and whether an address you are about to pay is a fake. Runs in Node 20+, Deno, Bun, workers and browsers.

```bash
npm install https://paralens.ai/sdk/paralens-0.1.0.tgz
```

```js
import { ParaLens, signerFromPrivateKey } from "paralens";

// Free: nothing to set up.
const free = new ParaLens();
const check = await free.checkRecipient("0xYourWallet", "0xAddressYouAreAboutToPay");
console.log(check.verdict, check.summary);

// Paid: USDC on Base, never more than the caps you set.
const paralens = new ParaLens({
  signer: await signerFromPrivateKey(process.env.PAYER_PRIVATE_KEY),
  maxPerCallUsd: 0.05,
  maxTotalUsd: 1,
});
const contract = await paralens.explainContract(8453, "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913");
const tx = await paralens.analyzeTransaction(1, "0x…");
console.log(paralens.spentUsd);
```

`signer` can be any viem account. The client only ever signs USDC transfers on Base, for the exact price, inside the caps. Use a wallet that holds only what you are ready to spend. You are not charged for calls that fail.

## Command line

```bash
npx -y https://paralens.ai/sdk/paralens-0.1.0.tgz check <wallet> <recipient>
```

## In a chat app (MCP)

`https://api.paralens.ai/mcp` works in any MCP client, but most chat apps can't attach a payment. This local bridge can:

```json
{
  "mcpServers": {
    "paralens": {
      "command": "npx",
      "args": ["-y", "https://paralens.ai/sdk/paralens-0.1.0.tgz", "mcp"],
      "env": { "PAYER_PRIVATE_KEY": "0x…", "PARALENS_MAX_USD": "1" }
    }
  }
}
```

Leave out `PAYER_PRIVATE_KEY` to use only the free tools.
