Fixed

- **Unknown compact `getdata` no longer holds the block-decode permit.** Sixteen misses in one message score the peer once and the rest of that message is dropped. Full-block and `getblocktxn` reconstruction share that permit, and `getblocktxn` decides the depth before it copies the requested transactions.
