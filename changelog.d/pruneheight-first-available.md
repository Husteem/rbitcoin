Fixed

- **`getblockchaininfo` `pruneheight` is the last pruned height plus one, as
  in Core.** Under `--prune-seqsigwit` it reported the last pruned height,
  so `getblock` at `pruneheight` failed with `Block not available (pruned
  data)`. Every block from `pruneheight` up is now available. Older pinned
  blocks can be available too (#3159).
