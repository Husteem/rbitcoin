Changed

- **Core's tests now run from Bitcoin Core master `f9e4b897`.** It is the
  merge of bitcoin/bitcoin#36853 and includes bitcoin/bitcoin#36931.
  `tx_invalid.json` gains a negative output after a positive one, now 98
  rows. The `tx_invalid` harness runs `CheckTransaction` through the
  shipped block checks instead of its own copy, and both negative-output
  rows must reject as `bad-txns-vout-negative` (#2385).
  `p2p_invalid_messages.py` gains a CompactSize past `MAX_SIZE`. rbitcoin
  refuses that count as an oversize message and disconnects the peer, and
  the codec test now covers it. The script stays skip.
