Fixed

- **Electrum `blockchain.scripthash.listunspent` reports height `0` for every
  mempool output.** An output with an unconfirmed parent had height `-1`, which
  the protocol keeps for history. The mempool.space backend answered 500 for an
  address that held one (#3151).
