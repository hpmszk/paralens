# Evaluation set

The labelled contracts every classifier is measured against. The design doc
treats this as the first piece of infrastructure, ahead of the archive node:
a finding is only worth selling with a measured precision.

- `labels/*.jsonl`: hand labels, one JSON object per line.
- `bytecode/<chain_id>/<address>.json`: each labelled contract's runtime code,
  pinned to a block, so the gate runs offline and gives the same answer every time.
- `baseline.json`: the last approved classifier's predictions on the labelled
  contracts. A missing file means no approved version yet.

## Adding a label

1. Store the code (needs `ETH_RPC_URL` or `BASE_RPC_URL` in `.env`):

   ```bash
   cargo run -p paralens -- fetch-code 0x… --chain-id 1
   ```

2. Append a line to a file in `labels/`. Group files however is convenient
   (by family, by batch, by labeller); every subject may appear once across all files.

   ```json
   {"chain_id":1,"address":"0x…","family":"erc20_token","labeller":"praveen","note":"verified source on Etherscan; standard OpenZeppelin ERC20"}
   ```

3. Run the gate: `cargo run -p paralens -- eval run`.

Commit the label and its bytecode file together. CI fails if a label has no stored code.

## Rules for labels

- **The note is required and must say how you know.** Verified source, a
  transaction that shows the behaviour, a public incident report. "Looks like
  a token" is not a note.
- **Label what the contract does, never who is behind it.** There is no family
  for a person or an intent, and there will not be one.
- **Label from evidence a classifier could, in principle, find.** If only an
  off-chain report tells you a contract is a drainer, say so in the note: that
  label measures recall on something the bytecode may not show.
- **Unsure means `unknown`, with a note describing the behaviour.** Do not guess.
- **Every miss gets explained.** When the gate lists a miss, either the label
  is wrong (fix it, say why in the commit) or the classifier is (that is the
  next piece of work).

## Families

| Family | Label it when |
| --- | --- |
| `erc20_token` | Fungible token implementing ERC-20 |
| `erc721_collection` | NFT collection implementing ERC-721 |
| `erc1155_collection` | Multi-token contract implementing ERC-1155 |
| `minimal_proxy` | Runtime code is the EIP-1167 clone template |
| `upgradeable_proxy` | Proxy whose implementation is read from storage (EIP-1967 or another scheme) |
| `dex_pool` | AMM pool holding reserves and executing swaps |
| `dex_router` | Router or aggregator that routes swaps across pools |
| `lending_market` | Deposit, borrow and liquidate against collateral |
| `zk_privacy_pool` | Commitments, nullifiers and an on-chain proof verifier |
| `smart_wallet` | Multisig or smart account holding funds for its owners (a Safe proxy is labelled `smart_wallet`, not `upgradeable_proxy`) |
| `drainer` | Built to pull approved assets from users who interact with it |
| `honeypot` | Lets users buy or deposit but blocks selling or withdrawing |
| `tokenized_vault` | ERC-4626 vault: shares for a deposited asset |
| `timelock` | Runs queued calls only after a delay (OpenZeppelin or Compound-style) |
| `governance` | On-chain governor: proposals and votes |
| `price_feed` | Answers Chainlink-style `latestRoundData()` (the interface, not who publishes) |
| `entry_point` | ERC-4337 entry point |
| `wallet_module` | Zodiac-style module or modifier acting through a smart wallet |
| `deposit_forwarder` | Deposit address that forwards what it receives to a parent |
| `escrow` | Hashed-timelock escrow (released with a secret before a deadline) |
| `data_store` | Code that halts at byte 0: the bytes are data, not a program |
| `delegated_account` | Account whose code is an EIP-7702 delegation designator |
| `unknown` | None of the above, or not sure |

An upgradeable proxy is labelled `upgradeable_proxy`: its implementation can
change, so label the implementation separately. A clone (EIP-1167 or the
44-byte forwarder) runs one fixed implementation forever, so it is labelled as
what that implementation does (a clone of a token is `erc20_token`), except a
clone its own implementation created, which is a helper and stays
`minimal_proxy`. This matches `classify.rules` 0.4.0 and later.

`drainer` and `honeypot` describe behaviour, not code (`Family::dimension`).
A contract can be both an `erc20_token` and a honeypot, but a subject has one
label: until labels carry both dimensions (open in ADR 0006), label the code.

Capabilities (`has_owner`, `mint`, `pause`, `blocklist`, …) are not labelled:
they are read from the bytes and say only that an entry point exists. Adding a family is a schema change (see
`docs/adr/0002-findings-schema.md`).

## Targets

Gate 1 in the roadmap needs **500 labels across at least 10 families and 90%
precision**. `eval run` reports progress on every pull request.
