Fixed

- **A `getaddr` with nothing to send gets no reply, as in Core.** The node
  answered with an empty `addr` or `addrv2`. btcd treats that as invalid
  and disconnects, so it could not sync from a node with an empty address
  book. A v1 peer also gets no reply when every address is one v1 cannot
  carry, such as onion or I2P (#3157).
