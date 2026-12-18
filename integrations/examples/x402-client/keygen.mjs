import { generatePrivateKey, privateKeyToAccount } from "viem/accounts";
const k = generatePrivateKey();
console.log(`${k} ${privateKeyToAccount(k).address}`);
