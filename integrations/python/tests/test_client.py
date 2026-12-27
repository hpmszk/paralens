import base64
import json
import unittest
from concurrent.futures import ThreadPoolExecutor

from eth_account import Account
from eth_account.messages import encode_typed_data

import paralens
from paralens import ParaLens, ParaLensError, PaymentRequiredError

PAY_TO = "0x65051460826932BF712A804f04254e4b5032A2d7"
USDC = "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913"


def accept(**over):
    return {"scheme": "exact", "network": "eip155:8453", "amount": "10000", "asset": USDC, "payTo": PAY_TO, "maxTimeoutSeconds": 60, "extra": {"name": "USD Coin", "version": "2"}, **over}


class Server:
    def __init__(self, accepts, then=None):
        self.accepts, self.then, self.seen = accepts, then, []

    def __call__(self, url, data, headers, timeout):
        paid = headers.get("PAYMENT-SIGNATURE")
        if not paid:
            return 402, {}, json.dumps({"x402Version": 2, "resource": {"url": url}, "accepts": self.accepts}).encode()
        self.seen.append(json.loads(base64.b64decode(paid)))
        if self.then:
            return self.then()
        receipt = base64.b64encode(json.dumps({"success": True, "transaction": "0xabc", "network": "eip155:8453"}).encode()).decode()
        return 200, {"payment-response": receipt}, b'{"ok": 1}'


class Client(unittest.TestCase):
    def setUp(self):
        self.account = Account.create()
        self.key = self.account.key.hex()

    def test_signs_exactly_what_was_asked(self):
        s, payments = Server([accept()]), []
        c = ParaLens(self.key, transport=s, on_payment=payments.append)
        self.assertEqual(c.explain_contract(1, PAY_TO), {"ok": 1})
        sent = s.seen[0]
        self.assertEqual((sent["x402Version"], sent["accepted"]), (2, accept()))
        a = sent["payload"]["authorization"]
        self.assertEqual((a["to"], a["value"], a["from"]), (PAY_TO, "10000", self.account.address))
        message = {**a, "value": int(a["value"]), "validAfter": int(a["validAfter"]), "validBefore": int(a["validBefore"]), "nonce": bytes.fromhex(a["nonce"][2:])}
        signed = encode_typed_data({"name": "USD Coin", "version": "2", "chainId": 8453, "verifyingContract": USDC}, paralens._TYPES, message)
        self.assertEqual(Account.recover_message(signed, signature=sent["payload"]["signature"]), self.account.address)
        self.assertEqual((c.spent_usd, payments[0]["transaction"]), ("0.01", "0xabc"))

    def test_never_signs_when_it_should_not(self):
        cases = [
            (accept(), {}, "payment_required"),
            (accept(amount="300000"), {"private_key": self.key}, "over_call_cap"),
            (accept(asset=PAY_TO), {"private_key": self.key}, "unsupported_payment"),
            (accept(network="eip155:1"), {"private_key": self.key}, "unsupported_payment"),
        ]
        for terms, options, code in cases:
            s = Server([terms])
            with self.assertRaises(PaymentRequiredError) as caught:
                ParaLens(transport=s, **options).explain_contract(1, PAY_TO)
            self.assertEqual((caught.exception.code, s.seen), (code, []))

    def test_total_cap_holds_in_parallel(self):
        s = Server([accept()])
        c = ParaLens(self.key, transport=s, max_total_usd="0.02")

        def call(_):
            try:
                return c.explain_contract(1, PAY_TO)
            except PaymentRequiredError:
                return None

        with ThreadPoolExecutor(5) as pool:
            done = [r for r in pool.map(call, range(5)) if r]
        self.assertEqual((len(done), len(s.seen), c.spent_usd), (2, 2, "0.02"))

    def test_failures(self):
        s = Server([accept()], lambda: (502, {}, b'{"error": {"code": "chain_unavailable", "message": "later"}}'))
        c = ParaLens(self.key, transport=s)
        with self.assertRaises(ParaLensError) as caught:
            c.explain_contract(1, PAY_TO)
        self.assertEqual((caught.exception.code, c.spent_usd), ("chain_unavailable", "0"))

        def lost():
            raise ConnectionResetError("reset")

        s = Server([accept()], lost)
        c = ParaLens(self.key, transport=s)
        with self.assertRaises(ParaLensError) as caught:
            c.explain_contract(1, PAY_TO)
        self.assertEqual((caught.exception.code, len(s.seen), c.spent_usd), ("payment_unknown", 1, "0.01"))


if __name__ == "__main__":
    unittest.main()
