Fixed

- **An Electrum request sent during a `blockchain.tweaks.subscribe` stream is
  answered once the stream ends.** It got no reply at all, unless it was
  `server.ping` (#2830).
- **`rbitcoin-bench` matches each Electrum reply to its request.** A
  notification between two replies was taken for a reply (#2830).
