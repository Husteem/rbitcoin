Security

- **A restart no longer ends a private broadcast.** With `--proxy` or
  `--onion`, a local transaction is kept from standing peers until a peer sends
  it back. The node kept that list only in memory, so after a restart it
  announced the transaction to every standing peer 10 to 15 minutes later. The
  list is now saved in the mempool directory. A transaction submitted under an
  older version is not in it, so its first restart into this version still
  announces it.
