"""``paralens check|contract|tx|pricing`` on the command line."""

import json
import os
import sys

from . import ParaLens, ParaLensError

USAGE = """paralens: what a contract is, what a transaction did, and whether an address is a fake

  paralens check <wallet> <recipient>      is the recipient a planted lookalike? free
  paralens contract <chain> <address>      what a contract is and can do, $0.01
  paralens tx <chain> <hash>               what a transaction did, $0.02
  paralens pricing                         prices, free

Chains: 1 (Ethereum), 8453 (Base). Paid calls use USDC on Base from
PAYER_PRIVATE_KEY, at most PARALENS_MAX_USD (default 1) per run.
"""


def main() -> int:
    args = sys.argv[1:]
    commands = {
        "check": (2, lambda c, wallet, to: c.check_recipient(wallet, to)),
        "contract": (2, lambda c, chain, address: c.explain_contract(chain, address)),
        "tx": (2, lambda c, chain, tx_hash: c.analyze_transaction(chain, tx_hash)),
        "pricing": (0, lambda c: c.pricing()),
    }
    if not args or args[0] in ("help", "-h", "--help"):
        print(USAGE)
        return 0
    count, run = commands.get(args[0], (-1, None))
    if count != len(args) - 1:
        print(USAGE, file=sys.stderr)
        return 2
    env = os.environ
    try:
        client = ParaLens(
            env.get("PAYER_PRIVATE_KEY"),
            base_url=env.get("PARALENS_URL", "https://api.paralens.ai"),
            max_total_usd=env.get("PARALENS_MAX_USD", "1"),
            testnet=env.get("PARALENS_TESTNET") == "1",
            on_payment=lambda p: print(f"paid ${p['usd']} on {p['network']}, transaction {p['transaction']}", file=sys.stderr),
        )
        print(json.dumps(run(client, *args[1:]), indent=2))
    except ParaLensError as e:
        print(f"{e.code}: {e}", file=sys.stderr)
        return 1
    except ImportError as e:
        print(e, file=sys.stderr)
        return 1
    except Exception as e:  # Never print it whole: it could quote the key.
        print(f"error: {type(e).__name__}; check PAYER_PRIVATE_KEY (0x + 64 hex digits)", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
