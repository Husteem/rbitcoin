Fixed

- **An Electrum or Esplora connection no longer keeps a balance that lacks
  the spends of the tip block.** A connection keeps the scripthash join of
  its last script until the tip moves. A confirm write publishes a block
  before it writes the spend slots of the outputs the block spends, and a
  join read in between showed those outputs as unspent until the next
  block. Such a join now answers its own request only, and the next read
  joins again.
