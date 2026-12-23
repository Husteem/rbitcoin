Fixed

- **Catch-up ends after a reorg to a heavier chain with a lower tip.** When
  the node moved to a chain with more work but fewer blocks while it still
  held downloaded blocks of the old one, it kept waiting for the old chain's
  height. It followed new blocks, but Electrum, Esplora, and transaction
  relay did not start, and `submitblock` answered `RPC_IN_WARMUP` (-28),
  until the new chain passed that height. The rewind now lowers the ready
  mark to the fork.
