Fixed

- **A block that spends output `0xffffffff` of an existing transaction is
  rejected as invalid.** Such an input was planned as a coinbase, so the
  block failed as a store fault instead of
  `bad-txns-inputs-missingorspent`. It was never marked invalid, and
  initial block download halted on it, again after each restart.
- **A `getdata` for a pool transaction the peer may not have is refused
  before the transaction is copied.** One message could make the node copy
  and hash a large transaction 50,000 times.
- **`getaddr` is answered on inbound connections only,** as in Bitcoin
  Core. A peer the node dialed could plant addresses and read them back to
  recognize the node.
- **Electrum mempool rows follow the protocol 1.6 order.**
  `blockchain.scripthash.get_history` and `get_mempool` list transactions
  with confirmed inputs first, then by txid as displayed, and the status
  hash uses the same order. Clients that check it could reject the history
  of a script with several unconfirmed transactions.
- **A silent-payment tweak is no longer computed from a txid that could not
  be read.** The request fails instead of returning a wrong tweak.
- **An address relay to a peer whose connection has closed no longer
  disconnects the peer that sent the address.**
