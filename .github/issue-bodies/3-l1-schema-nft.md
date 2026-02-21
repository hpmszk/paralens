## Goal
Support NFT + ERC20 hybrid txs: NFT outflow and token inflow must be representable so L4 can classify both (e.g. SingleAssetOutflow for NFT, SingleAssetInflow for tokens). Currently only NativeEth and Erc20(addr) exist.

## Tasks
- [ ] Extend `AssetId` (or equivalent) to include NFT: e.g. `Nft(collection: Address, token_id: U256)` or similar canonical form.
- [ ] In reconstruction, parse ERC721/ERC1155 Transfer events and emit movements with NFT asset id.
- [ ] Ensure flow (L3) and L4 primitives can key on (address, AssetId) including NFT (gross in/out, net).
- [ ] Define how Mint/Burn apply to NFT (e.g. mint = from ZERO to non-zero for that token_id).
- [ ] Add tests: NFT transfer + ERC20 transfer in one tx produce correct transfers and primitives.

## Acceptance
- Swaps involving NFT vs fungible can be described by existing (or extended) primitives without confusion; no "fungible-only" schema limitation for hybrid txs.

## Labels
`layer-1`, `schema`, `reconstruction`, `engine`
