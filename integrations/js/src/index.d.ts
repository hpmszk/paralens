export interface Signer {
  address: string;
  signTypedData(args: any): Promise<string>;
}
export interface Payment {
  usd: number;
  success: boolean;
  transaction: string;
  network: string;
  payer?: string;
}
export interface Options {
  baseUrl?: string;
  /** Any viem account. Without it only free calls work. */
  signer?: Signer | null;
  /** Default 0.25. */
  maxPerCallUsd?: number;
  /** Default 1. */
  maxTotalUsd?: number;
  testnet?: boolean;
  onPayment?: ((payment: Payment) => void) | null;
  fetch?: typeof fetch;
}
export type Verdict = "planted_twin" | "genuine_but_copied" | "lookalike" | "not_flagged";
export interface RecipientCheck {
  chain_id: number;
  wallet: string;
  recipient: string;
  verdict: Verdict;
  summary: string;
  basis: "observed";
  evidence: Array<{
    twin: string;
    imitates: string;
    real_payment: { tx: string; time: number; usd: string };
    forged_transfer: { tx: string; time: number; method: string };
  }>;
  lookalikes_aimed_at_wallet: number;
  coverage: { as_of_block: number; as_of_time: number; window_hours: number; payments: string };
}
export declare class ParaLensError extends Error {
  code: string;
  status: number;
  requestId: string | null;
  body: any;
}
export declare class PaymentRequiredError extends ParaLensError {}
export declare function signerFromPrivateKey(privateKey: string): Promise<Signer>;
export declare class ParaLens {
  constructor(options?: Options);
  readonly spentUsd: number;
  explainContract(chain: number | string, address: string): Promise<any>;
  analyzeTransaction(chain: number | string, hash: string): Promise<any>;
  explainContracts(chain: number | string, addresses: string[]): Promise<any>;
  checkRecipient(wallet: string, recipient: string, chain?: number): Promise<RecipientCheck>;
  capabilities(): Promise<any>;
  pricing(): Promise<any>;
}
export default ParaLens;
