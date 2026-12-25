Added

- **`getblockfrompeer "blockhash" peer_id` asks one peer for a block body.**
  The header must be known and the body missing. The call returns `{}` once
  the ask is queued, and that session's heartbeat sends the `getdata`. The
  body takes the normal receive path, so the block still goes through the
  usual checks and is not marked valid because it was requested. The errors
  are Core's: `Block header missing`, `Block already downloaded`, `Peer does
  not exist`, `Pre-SegWit peer`, and `Peer not fully connected`. At most 16
  asks wait on one session. `rbitcoin-cli` parses `peer_id` as an integer.
- **Under `--prune-seqsigwit`, `getblockfrompeer` pins a height's witness
  until `unpinseqsigwit`.** In the keep window the first call pins the
  height's keep file and sends no `getdata`. Below it, the body is fetched,
  checked against the stored block, and its scriptSig and witness are kept
  and pinned; the tip and the prune height do not move. A pinned block is
  `Block already downloaded`, and a block no longer on the active chain is
  `-8` `Block is not on the active chain`.
