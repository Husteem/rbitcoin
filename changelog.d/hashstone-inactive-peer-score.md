Fixed

- **Peers are no longer penalised for draft-only hashstone failures where the network gives `hashstone` no height.** Mempool script checks now leave the P2MR and leaf version `0xc2` drafts off on mainnet, testnet, signet and other networks without a `hashstone` height, so unknown witness and leaf versions keep their anyone-can-spend behavior and the P-521 C code does not run. Regtest and `hashstone@H` overlays keep enforcing the drafts at every mempool height; enabling a height drops saved pool transactions that were admitted without them, so a block never skips their checks.
