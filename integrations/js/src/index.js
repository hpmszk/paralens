// ParaLens API client. Works in Node 20+, Deno, Bun, workers and browsers.

/** USDC, the only asset this client will ever sign for. */
const USDC = {
  "eip155:8453": "0x833589fcd6edb6e08f4c7c32d4f71b54bda02913",
  "eip155:84532": "0x036cbd53842c5426634e7929541ec2318f3dcf7e",
};
const TYPES = {
  TransferWithAuthorization: [
    { name: "from", type: "address" },
    { name: "to", type: "address" },
    { name: "value", type: "uint256" },
    { name: "validAfter", type: "uint256" },
    { name: "validBefore", type: "uint256" },
    { name: "nonce", type: "bytes32" },
  ],
};

/** The API refused or failed. `code` is stable; `status` is the HTTP status. */
export class ParaLensError extends Error {
  constructor(message, { code = "error", status = 0, requestId = null, body = null } = {}) {
    super(message);
    this.name = "ParaLensError";
    Object.assign(this, { code, status, requestId, body });
  }
}

/** The call costs money and was not paid: no signer, or over a cap. */
export class PaymentRequiredError extends ParaLensError {
  constructor(message, details) {
    super(message, { status: 402, ...details });
    this.name = "PaymentRequiredError";
  }
}

const usdToAtomic = (usd) => {
  const n = Number(usd);
  if (!Number.isFinite(n) || n < 0) throw new TypeError(`not a USD amount: ${usd}`);
  return BigInt(Math.round(n * 1e6));
};
const atomicToUsd = (atomic) => Number(atomic) / 1e6;
const b64encode = (value) => btoa(String.fromCharCode(...new TextEncoder().encode(JSON.stringify(value))));
const b64decode = (text) => JSON.parse(new TextDecoder().decode(Uint8Array.from(atob(text), (c) => c.charCodeAt(0))));

/** A signer from a private key, for servers and scripts. Never use it in a web page. */
export async function signerFromPrivateKey(privateKey) {
  const { privateKeyToAccount } = await import("viem/accounts");
  return privateKeyToAccount(privateKey);
}

export class ParaLens {
  #spent = 0n;

  /**
   * @param {object} [options]
   * @param {string} [options.baseUrl]
   * @param {{address: string, signTypedData: Function}} [options.signer] Any viem account or wallet client account. Without it only free calls work.
   * @param {number} [options.maxPerCallUsd] Refuse to sign for more than this per call. Default 0.25.
   * @param {number} [options.maxTotalUsd] Refuse to sign once this client has spent this much. Default 1.
   * @param {boolean} [options.testnet] Also allow Base Sepolia.
   * @param {(payment: object) => void} [options.onPayment] Called after each settled payment.
   * @param {typeof fetch} [options.fetch]
   */
  constructor({ baseUrl = "https://api.paralens.ai", signer = null, maxPerCallUsd = 0.25, maxTotalUsd = 1, testnet = false, onPayment = null, fetch: f } = {}) {
    this.baseUrl = baseUrl.replace(/\/+$/, "");
    this.signer = signer;
    this.maxPerCall = usdToAtomic(maxPerCallUsd);
    this.maxTotal = usdToAtomic(maxTotalUsd);
    this.networks = testnet ? Object.keys(USDC) : ["eip155:8453"];
    this.onPayment = onPayment;
    this.fetch = f ?? ((...args) => globalThis.fetch(...args));
  }

  /** USD this client has paid. */
  get spentUsd() {
    return atomicToUsd(this.#spent);
  }

  /** What a contract is and can do. $0.01. */
  explainContract(chain, address) {
    return this.request(`/v1/contracts/${encodeURIComponent(chain)}/${encodeURIComponent(address)}`);
  }

  /** What a transaction did. $0.02. */
  analyzeTransaction(chain, hash) {
    return this.request(`/v1/transactions/${encodeURIComponent(chain)}/${encodeURIComponent(hash)}`);
  }

  /** Up to 25 contracts in one call. $0.008 each. */
  explainContracts(chain, addresses) {
    return this.request("/v1/contracts/batch", { chain_id: Number(chain), addresses });
  }

  /** Is `recipient` a lookalike planted in `wallet`'s history? Free. */
  checkRecipient(wallet, recipient, chain = 1) {
    return this.request(`/v1/recipients/${encodeURIComponent(chain)}/${encodeURIComponent(wallet)}/${encodeURIComponent(recipient)}`);
  }

  /** Operations and per-chain support. Free. */
  capabilities() {
    return this.request("/v1/capabilities");
  }

  /** Prices and payment networks. Free. */
  pricing() {
    return this.request("/v1/pricing");
  }

  async request(path, body) {
    const send = (payment) =>
      this.fetch(this.baseUrl + path, {
        method: body ? "POST" : "GET",
        headers: {
          accept: "application/json",
          ...(body && { "content-type": "application/json" }),
          ...(payment && { "PAYMENT-SIGNATURE": b64encode(payment) }),
        },
        ...(body && { body: JSON.stringify(body) }),
      });
    let response = await send();
    if (response.status !== 402) return this.#read(response);

    const terms = await response.json();
    const { accept, amount } = this.#choose(terms);
    // Counted before signing, so parallel calls can't pass the cap together.
    this.#spent += amount;
    let payment;
    try {
      payment = await this.#sign(terms, accept, amount);
    } catch (error) {
      this.#spent -= amount;
      throw error;
    }
    try {
      response = await send(payment);
    } catch (error) {
      // The payment may have settled: keep it counted, and never pay twice.
      throw new ParaLensError(`the connection failed after paying; check before retrying: ${error.message}`, { code: "payment_unknown" });
    }
    const receipt = response.headers.get("PAYMENT-RESPONSE");
    if (!response.ok) this.#spent -= amount;
    const result = await this.#read(response);
    if (receipt) this.onPayment?.({ usd: atomicToUsd(amount), ...b64decode(receipt) });
    return result;
  }

  #choose(terms) {
    const known = (terms.accepts ?? []).filter(
      (a) => a.scheme === "exact" && this.networks.includes(a.network) && a.asset?.toLowerCase() === USDC[a.network],
    );
    const accept = known[0];
    if (!accept) throw new PaymentRequiredError("no payment option this client supports (USDC on Base)", { code: "unsupported_payment", body: terms });
    const amount = BigInt(accept.amount);
    const price = `$${atomicToUsd(amount)}`;
    if (!this.signer) throw new PaymentRequiredError(`this call costs ${price} in USDC on Base; pass a signer to pay for it`, { code: "payment_required", body: terms });
    if (amount > this.maxPerCall) throw new PaymentRequiredError(`${price} is over the per-call cap of $${atomicToUsd(this.maxPerCall)}`, { code: "over_call_cap", body: terms });
    if (this.#spent + amount > this.maxTotal) throw new PaymentRequiredError(`${price} would pass the total cap of $${atomicToUsd(this.maxTotal)}`, { code: "over_total_cap", body: terms });
    return { accept, amount };
  }

  async #sign(terms, accept, amount) {
    const now = Math.floor(Date.now() / 1000);
    const nonce = `0x${Array.from(crypto.getRandomValues(new Uint8Array(32)), (b) => b.toString(16).padStart(2, "0")).join("")}`;
    const authorization = {
      from: this.signer.address,
      to: accept.payTo,
      value: accept.amount,
      validAfter: String(now - 600),
      validBefore: String(now + accept.maxTimeoutSeconds),
      nonce,
    };
    const signature = await this.signer.signTypedData({
      domain: { name: accept.extra.name, version: accept.extra.version, chainId: Number(accept.network.split(":")[1]), verifyingContract: accept.asset },
      types: TYPES,
      primaryType: "TransferWithAuthorization",
      message: { ...authorization, value: amount, validAfter: BigInt(authorization.validAfter), validBefore: BigInt(authorization.validBefore) },
    });
    return { x402Version: 2, resource: terms.resource, accepted: accept, payload: { signature, authorization } };
  }

  async #read(response) {
    const requestId = response.headers.get("x-request-id");
    let body = null;
    try {
      body = await response.json();
    } catch {
      throw new ParaLensError(`unreadable answer (HTTP ${response.status})`, { status: response.status, requestId });
    }
    if (response.ok) return body;
    if (response.status === 402) {
      const reason = body.error ?? "payment refused";
      throw new PaymentRequiredError(`payment refused: ${reason}`, { code: String(reason).split(":")[0], requestId, body });
    }
    const { code = "error", message = `HTTP ${response.status}` } = body.error ?? {};
    throw new ParaLensError(message, { code, status: response.status, requestId, body });
  }
}

export default ParaLens;
