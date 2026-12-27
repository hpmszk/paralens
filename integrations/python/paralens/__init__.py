"""ParaLens API client. Free calls need nothing but the standard library;
paid calls need ``pip install "paralens[pay]"``."""

from __future__ import annotations

import base64
import json
import secrets
import threading
import time
import urllib.error
import urllib.request
from decimal import Decimal
from typing import Any, Callable, Sequence
from urllib.parse import quote

__version__ = "0.1.0"
__all__ = ["ParaLens", "ParaLensError", "PaymentRequiredError"]

# USDC, the only asset this client will ever sign for.
_USDC = {
    "eip155:8453": "0x833589fcd6edb6e08f4c7c32d4f71b54bda02913",
    "eip155:84532": "0x036cbd53842c5426634e7929541ec2318f3dcf7e",
}
_TYPES = {
    "TransferWithAuthorization": [
        {"name": "from", "type": "address"},
        {"name": "to", "type": "address"},
        {"name": "value", "type": "uint256"},
        {"name": "validAfter", "type": "uint256"},
        {"name": "validBefore", "type": "uint256"},
        {"name": "nonce", "type": "bytes32"},
    ]
}


class ParaLensError(Exception):
    """The API refused or failed. ``code`` is stable, ``status`` is HTTP."""

    def __init__(self, message: str, *, code: str = "error", status: int = 0, request_id: str | None = None, body: Any = None):
        super().__init__(message)
        self.code, self.status, self.request_id, self.body = code, status, request_id, body


class PaymentRequiredError(ParaLensError):
    """The call costs money and was not paid: no key, or over a cap."""


def _atomic(usd: float | str | Decimal) -> int:
    value = Decimal(str(usd))
    if not value.is_finite() or value < 0:
        raise ValueError("not a USD amount")
    return int(value * 1_000_000)


def _usd(atomic: int) -> str:
    text = f"{Decimal(atomic) / 1_000_000:f}"
    return text.rstrip("0").rstrip(".") if "." in text else text


def _send(url: str, data: bytes | None, headers: dict[str, str], timeout: float) -> tuple[int, dict[str, str], bytes]:
    request = urllib.request.Request(url, data=data, headers=headers)
    try:
        with urllib.request.urlopen(request, timeout=timeout) as r:
            return r.status, {k.lower(): v for k, v in r.headers.items()}, r.read()
    except urllib.error.HTTPError as e:
        with e:
            return e.code, {k.lower(): v for k, v in e.headers.items()}, e.read()


class ParaLens:
    """``private_key`` pays for paid calls, in USDC on Base. Use a wallet that
    holds only what you are ready to spend. Without it only free calls work."""

    def __init__(
        self,
        private_key: str | None = None,
        *,
        base_url: str = "https://api.paralens.ai",
        max_per_call_usd: float | str = "0.25",
        max_total_usd: float | str = "1",
        testnet: bool = False,
        on_payment: Callable[[dict], None] | None = None,
        timeout: float = 150,
        transport: Callable[..., tuple[int, dict[str, str], bytes]] = _send,
    ):
        self._account = None
        if private_key:
            try:
                from eth_account import Account
            except ImportError:
                raise ImportError('paid calls need: pip install "paralens[pay]"') from None
            self._account = Account.from_key(private_key)
        self.base_url = base_url.rstrip("/")
        self._max_call, self._max_total = _atomic(max_per_call_usd), _atomic(max_total_usd)
        self._networks = set(_USDC) if testnet else {"eip155:8453"}
        self._on_payment, self._timeout, self._transport = on_payment, timeout, transport
        self._spent, self._lock = 0, threading.Lock()

    @property
    def spent_usd(self) -> str:
        """USD this client has paid."""
        return _usd(self._spent)

    def explain_contract(self, chain: int, address: str) -> dict:
        """What a contract is and can do. $0.01."""
        return self._request(f"/v1/contracts/{quote(str(chain), safe='')}/{quote(address, safe='')}")

    def analyze_transaction(self, chain: int, tx_hash: str) -> dict:
        """What a transaction did. $0.02."""
        return self._request(f"/v1/transactions/{quote(str(chain), safe='')}/{quote(tx_hash, safe='')}")

    def explain_contracts(self, chain: int, addresses: Sequence[str]) -> dict:
        """Up to 25 contracts in one call. $0.008 each."""
        return self._request("/v1/contracts/batch", {"chain_id": int(chain), "addresses": list(addresses)})

    def check_recipient(self, wallet: str, recipient: str, chain: int = 1) -> dict:
        """Is ``recipient`` a lookalike planted in ``wallet``'s history? Free."""
        return self._request(f"/v1/recipients/{quote(str(chain), safe='')}/{quote(wallet, safe='')}/{quote(recipient, safe='')}")

    def capabilities(self) -> dict:
        """Operations and per-chain support. Free."""
        return self._request("/v1/capabilities")

    def pricing(self) -> dict:
        """Prices and payment networks. Free."""
        return self._request("/v1/pricing")

    def _request(self, path: str, body: dict | None = None) -> dict:
        headers = {"accept": "application/json", "user-agent": f"paralens-python/{__version__}"}
        data = None
        if body is not None:
            data, headers["content-type"] = json.dumps(body).encode(), "application/json"
        url = self.base_url + path
        try:
            status, got, raw = self._transport(url, data, headers, self._timeout)
        except OSError as e:
            raise ParaLensError(f"could not reach the API: {e}", code="unreachable") from e
        if status != 402:
            return self._read(status, got, raw)

        terms = json.loads(raw)
        accept, amount = self._choose(terms)
        try:
            payment = self._payment(terms, accept, amount)
        except BaseException:
            with self._lock:
                self._spent -= amount
            raise
        headers["PAYMENT-SIGNATURE"] = base64.b64encode(json.dumps(payment).encode()).decode()
        try:
            status, got, raw = self._transport(url, data, headers, self._timeout)
        except OSError as e:
            # The payment may have settled: keep it counted, and never pay twice.
            raise ParaLensError(f"the connection failed after paying; check before retrying: {e}", code="payment_unknown") from e
        if not 200 <= status < 300:
            with self._lock:
                self._spent -= amount
        result = self._read(status, got, raw)
        receipt = got.get("payment-response")
        if receipt and self._on_payment:
            self._on_payment({"usd": _usd(amount), **json.loads(base64.b64decode(receipt))})
        return result

    def _choose(self, terms: dict) -> tuple[dict, int]:
        def refuse(message: str, code: str) -> PaymentRequiredError:
            return PaymentRequiredError(message, code=code, status=402, body=terms)

        accept = next(
            (
                a
                for a in terms.get("accepts") or []
                if a.get("scheme") == "exact" and a.get("network") in self._networks and str(a.get("asset", "")).lower() == _USDC[a["network"]]
            ),
            None,
        )
        if accept is None:
            raise refuse("no payment option this client supports (USDC on Base)", "unsupported_payment")
        amount = int(accept["amount"])
        if self._account is None:
            raise refuse(f"this call costs ${_usd(amount)} in USDC on Base; pass private_key to pay for it", "payment_required")
        if amount > self._max_call:
            raise refuse(f"${_usd(amount)} is over the per-call cap of ${_usd(self._max_call)}", "over_call_cap")
        # Counted before signing, so parallel calls can't pass the cap together.
        with self._lock:
            if self._spent + amount > self._max_total:
                raise refuse(f"${_usd(amount)} would pass the total cap of ${_usd(self._max_total)}", "over_total_cap")
            self._spent += amount
        return accept, amount

    def _payment(self, terms: dict, accept: dict, amount: int) -> dict:
        now, nonce = int(time.time()), secrets.token_bytes(32)
        message = {
            "from": self._account.address,
            "to": accept["payTo"],
            "value": amount,
            "validAfter": now - 600,
            "validBefore": now + int(accept["maxTimeoutSeconds"]),
            "nonce": nonce,
        }
        domain = {
            "name": accept["extra"]["name"],
            "version": accept["extra"]["version"],
            "chainId": int(accept["network"].split(":")[1]),
            "verifyingContract": accept["asset"],
        }
        signature = self._account.sign_typed_data(domain, _TYPES, message).signature.hex()
        authorization = {**{k: str(v) for k, v in message.items()}, "nonce": "0x" + nonce.hex()}
        payload = {"signature": "0x" + signature.removeprefix("0x"), "authorization": authorization}
        return {"x402Version": 2, "resource": terms.get("resource"), "accepted": accept, "payload": payload}

    @staticmethod
    def _read(status: int, headers: dict[str, str], raw: bytes) -> dict:
        request_id = headers.get("x-request-id")
        try:
            body = json.loads(raw)
        except ValueError:
            raise ParaLensError(f"unreadable answer (HTTP {status})", status=status, request_id=request_id) from None
        if 200 <= status < 300:
            return body
        if status == 402:
            reason = str(body.get("error") or "payment refused")
            raise PaymentRequiredError(f"payment refused: {reason}", code=reason.split(":")[0], status=402, request_id=request_id, body=body)
        error = body.get("error") or {}
        raise ParaLensError(error.get("message", f"HTTP {status}"), code=error.get("code", "error"), status=status, request_id=request_id, body=body)
