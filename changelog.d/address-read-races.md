Fixed

- **An address read no longer misses a payment while its block connects.**
  Electrum `get_history`, and empty `get_balance`, `listunspent`, Esplora
  `/utxo` and address stats, could answer without a transaction that had just
  left the mempool for a block. They now wait for the block, up to 5 s, then
  answer or return `chain view moved` (#2832).
- **`GET /address/:a/txs` and `/scripthash/:h/txs` list a transaction once**
  when a block confirms it during the read (#2832).
- **Esplora does not reuse a scripthash read it answered with 503** (#2832).
- **A scripthash read no longer picks a height one block off** during a reorg
  or while the index catches up with a new block (#2253).
- **`--max-sh-creates` also covers the first look at a script.** A transaction
  with more outputs than the cap was decoded before it was refused (#2791).
