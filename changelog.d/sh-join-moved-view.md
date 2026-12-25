Fixed

- **An Electrum or Esplora connection no longer keeps a balance read while
  the tip block was off the chain.** When a block was disconnected during the
  read and then came back, the connection went on showing the balance without
  that block until the next one. Such a read is no longer kept, and the next
  one joins again.
