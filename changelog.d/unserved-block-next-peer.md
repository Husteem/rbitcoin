Fixed

- **A block whose peer never sends it is asked of the other peers that
  announced it.** After that peer left or timed out, the node stayed one block
  behind until the next block was announced (#2350).
- **A late `blocktxn` the node asked for no longer counts against the peer**
  (#2833).
- **The P2P, health, Electrum and Esplora listeners retry every `accept()`
  error but a dead socket.** A network that went down for a moment could end a
  listener until restart (#2833).
