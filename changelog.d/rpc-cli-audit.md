Fixed

- **`waitforblock` accepts a hash in either hex case and refuses one that is not a
  hash.** Both used to wait out the timeout (#2828).
- **A timeout of 0 in `waitforblock`, `waitforblockheight` and `waitfornewblock`
  waits.** Core waits without end; the node waits its cap of 120 seconds. It
  returned at once (#2828).
- **`/rest/block/HASH.json` includes each input's `prevout`,** as Core does (#2828).
- **`getnodeaddresses` returns a random sample.** It returned the first rows of the
  book each time. `services` is now 0, because the book does not store it. It
  used to be this node's own services (#2828).
- **`testmempoolaccept` names the input that failed** in `reject-details`. It always
  said input 0 (#2828).
- **`getblockstats` fee rate percentiles no longer round a weight threshold down**
  (#2828).
- **`rbitcoin-cli` prints the RPC error of a reply with an HTTP error status**
  instead of the raw JSON (#2828).
