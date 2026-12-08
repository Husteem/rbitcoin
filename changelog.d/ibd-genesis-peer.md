Fixed

- **A node whose peer has only the genesis block leaves IBD.** On a fresh
  regtest chain the header walk ended at genesis, but IBD never counted
  height 0 as caught up, so it re-asked for headers every stall interval and
  Esplora never opened until the peer mined a block. A live peer that
  advertises height 0 and answers headers empty, with the proven walk at
  genesis, now ends IBD. IBD reports that it caught up, so the node enters
  tip mode whether the peer came from `--connect` or the address book. Peer
  death at height 0 still does not end IBD, and neither does genesis below
  the network's `-minimumchainwork` floor (Testnet4).
