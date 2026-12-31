Fixed

- **Electrum `blockchain.transaction.broadcast_package` accepts a package
  whose parent is already in the mempool.** The reply was
  `txn-already-in-mempool` and the child was not admitted, so a fee bump failed
  when the parent had already arrived. Such members are now set aside and the
  new ones enter, as in `submitpackage` (#3150).
