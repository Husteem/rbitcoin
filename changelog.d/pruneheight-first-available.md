Fixed

- **`getblockchaininfo` `pruneheight` is the first block still stored, as
  in Core.** Under `--prune-seqsigwit` it reported the last pruned height,
  so `getblock` at `pruneheight` failed with `Block not available (pruned
  data)` and a client scanning from there had to skip one block. It now
  reports that height plus one (#3159).
