Fixed

- **A block template no longer mixes two tips.** When a block connected while
  `getblocktemplate` was being built, the reply named the old previous block
  with transactions chosen for the new one. It is now built again on the new
  tip (#2828). Esplora `/block-template` could also answer a request made
  after a block with a template still being built for the tip before it
  (#2792).
- **A `--blocksonly` node keeps no stale template tip.** After a disconnect,
  its mempool named that tip until the next one, however far the chain had
  moved on (#2728).
