# Live signature check

Every rule in `classify.rules` 0.2.0 was run with `paralens inspect` against contracts whose
role is public and not in dispute, on 2026-12-13 (Ethereum block 26621747, Base block 69897269).
This is a sanity check of the rules, **not** the evaluation set: these contracts are
not labels, and the precision that counts is measured by `paralens eval run` on
hand-labelled contracts (`eval/README.md`).

The first run found two scanner bugs, both fixed and covered by unit tests:

- Selectors with a leading zero byte (`0x00fdd58e`, ERC-1155 `balanceOf(address,uint256)`;
  `0x00a718a9`, Aave `liquidationCall`) are pushed with `PUSH3`, not `PUSH4`. The scanner
  only read `PUSH4`, so the OpenSea storefront and the Aave V3 pool abstained.
- The Safe 1.3.0 proxy pushes the `masterCopy()` selector with `PUSH4`, not as a
  left-aligned `PUSH32`. Three live Safes abstained.

| Chain | Contract | Address | Expected | Result | Code |
| --- | --- | --- | --- | --- | --- |
| 1 | WETH9 | `0xC02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2` | `erc20_token` | `erc20_token` ✓ | 3124 bytes, 11 selectors, interfaces ['erc20'], proxy - |
| 1 | USDC proxy (ZeppelinOS slot) | `0xA0b86991c6218b36c1d19D4a2e9Eb0cE3606eB48` | `upgradeable_proxy` | `upgradeable_proxy` ✓ | 2186 bytes, 6 selectors, interfaces -, proxy storage_slot |
| 1 | Uniswap V2 USDC/WETH pair | `0xB4e16d0168e52d35CaCD2c6185b44281Ec28C9Dc` | `dex_pool` | `dex_pool` ✓ | 11293 bytes, 28 selectors, interfaces ['erc20', 'uniswap_v2_pair'], proxy - |
| 1 | Uniswap V3 USDC/WETH 0.05% pool | `0x88e6A0c2dDD26FEEb64F039a2c41296FcB3f5640` | `dex_pool` | `dex_pool` ✓ | 22142 bytes, 27 selectors, interfaces ['uniswap_v3_pool'], proxy - |
| 1 | Uniswap V2 Router02 | `0x7a250d5630B4cF539739dF2C5dAcb4c659F2488D` | `dex_router` | `dex_router` ✓ | 21943 bytes, 25 selectors, interfaces ['uniswap_v2_router'], proxy - |
| 1 | Uniswap V3 SwapRouter | `0xE592427A0AEce92De3Edee1F18E0157C05861564` | `dex_router` | `dex_router` ✓ | 12070 bytes, 18 selectors, interfaces ['uniswap_v3_router'], proxy - |
| 1 | Tornado Cash 0.1 ETH pool | `0x12D66f87A04A9E220743712cE6d9bB1B5616B8Fc` | `zk_privacy_pool` | `zk_privacy_pool` ✓ | 6615 bytes, 28 selectors, interfaces ['tornado_pool'], proxy - |
| 1 | Compound cUSDC | `0x39AA39c021dfbaE8faC545936693aC917d5E7563` | `lending_market` | `lending_market` ✓ | 18970 bytes, 48 selectors, interfaces ['erc20', 'compound_market'], proxy - |
| 1 | Aave V3 Pool proxy (EIP-1967) | `0x87870Bca3F3fD6335C3F4ce8392D69350B4fA4E2` | `upgradeable_proxy` | `upgradeable_proxy` ✓ | 2400 bytes, 6 selectors, interfaces -, proxy storage_slot |
| 1 | Aave V3 Pool implementation (read from the proxy's slot) | `0x4295fe69b3e978eb511e4558b4407ad871612fcb` | `lending_market` | `lending_market` ✓ | 21814 bytes, 70 selectors, interfaces ['aave_v3_pool'], proxy - |
| 1 | OpenSea Shared Storefront (ERC-1155) | `0x495f947276749Ce646f68AC8c248420045cb7b5e` | `erc1155_collection` | `erc1155_collection` ✓ | 17141 bytes, 30 selectors, interfaces ['erc1155'], proxy - |
| 1 | BAYC (ERC-721) | `0xBC4CA0EdA7647A8aB7C2061c2E118A18a936f13D` | `erc721_collection` | `erc721_collection` ✓ | 16790 bytes, 38 selectors, interfaces ['erc721'], proxy - |
| 1 | Safe singleton 1.3.0 | `0xd9Db270c1B5E3Bd161E8c8503c55cEABeE709552` | `smart_wallet` | `smart_wallet` ✓ | 22958 bytes, 33 selectors, interfaces ['safe'], proxy - |
| 8453 | Base USDC proxy | `0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913` | `upgradeable_proxy` | `upgradeable_proxy` ✓ | 1852 bytes, 6 selectors, interfaces -, proxy storage_slot |
| 8453 | Base WETH (predeploy) | `0x4200000000000000000000000000000000000006` | `erc20_token` | `erc20_token` ✓ | 2041 bytes, 11 selectors, interfaces ['erc20'], proxy - |
| 8453 | Base Uniswap V3 WETH/USDC 0.05% pool | `0xd0b53D9277642d899DF5C87A3966A349A798F224` | `dex_pool` | `dex_pool` ✓ | 22142 bytes, 27 selectors, interfaces ['uniswap_v3_pool'], proxy - |
| 1 | Safe wallet (callee of a live execTransaction) | `0x88b3059db1c297f7ac7156fb2ddb9c1571ddc61f` | `smart_wallet` | `smart_wallet` ✓ | 123 bytes, 0 selectors, interfaces -, proxy safe (after the PUSH4 fix) |
| 1 | Safe wallet (callee of a live execTransaction) | `0xf3ca978112d96b29f32bbb0d4013711a320258a1` | `smart_wallet` | `smart_wallet` ✓ | 171 bytes, 0 selectors, interfaces -, proxy safe |
| 1 | Safe wallet (callee of a live execTransaction) | `0x365bd6fb4200e422a2b1f7b9dfb1c00471e6d089` | `smart_wallet` | `smart_wallet` ✓ | 171 bytes, 0 selectors, interfaces -, proxy safe |
| 8453 | Safe wallet (callee of a live execTransaction) | `0xc93c6a8a7b1259ae889e5df614c5a4862927ad32` | `smart_wallet` | `smart_wallet` ✓ | 123 bytes, 0 selectors, interfaces -, proxy safe (after the PUSH4 fix) |
| 8453 | Safe wallet (callee of a live execTransaction) | `0x32e52896663de88a65c2d94917b006404415a89f` | `smart_wallet` | `smart_wallet` ✓ | 171 bytes, 0 selectors, interfaces -, proxy safe |
| 8453 | Safe wallet (callee of a live execTransaction) | `0x9969fee951e8c7a837442206f7eee144fdb362b1` | `smart_wallet` | `smart_wallet` ✓ | 123 bytes, 0 selectors, interfaces -, proxy safe (after the PUSH4 fix) |

22 of 22 as expected.

Re-run after changing a rule: build the CLI and `paralens inspect <address> --chain-id <id>`
for each row. The Safe rows were found from recent `execTransaction` (`0x6a761202`) calls,
so different Safes will turn up on a re-run.
