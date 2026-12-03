Added

- **Pruned blocks can be pinned.** `listseqsigwitpins` lists them. `unpinseqsigwit` drops one. `getblockchaininfo` reports `seqsigwit_pins`. A pin lasts until unpin. The keep file is `store/seqsigwit.keep/{height}.ssw`. An older `seqsigwit.window/{height}.bin` directory is migrated once at open. A window written before the store secret is re-encoded. A file whose encoding cannot be checked fails that open. Do not downgrade a migrated datadir: an older binary cannot rebuild witness from `.ssw` and will not treat a pin as kept. A pin is not a silent-payment recovery path.
