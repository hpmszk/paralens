# paralens (Python)

Client for the [ParaLens](https://paralens.ai) API: what a contract is, what a transaction did, and whether an address you are about to pay is a fake. Python 3.10+. Free calls use only the standard library.

```bash
pip install "paralens[pay] @ https://paralens.ai/sdk/paralens-0.1.0-py3-none-any.whl"
```

```python
import os
from paralens import ParaLens

# Free: nothing to set up.
check = ParaLens().check_recipient("0xYourWallet", "0xAddressYouAreAboutToPay")
print(check["verdict"], check["summary"])

# Paid: USDC on Base, never more than the caps you set.
paralens = ParaLens(os.environ["PAYER_PRIVATE_KEY"], max_per_call_usd="0.05", max_total_usd="1")
contract = paralens.explain_contract(8453, "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913")
print(paralens.spent_usd)
```

The client only ever signs USDC transfers on Base, for the exact price, inside the caps. Use a wallet that holds only what you are ready to spend. You are not charged for calls that fail.

`paralens check <wallet> <recipient>` does the same from a terminal.
