Changed

- **A peer that delivers a transaction no longer waits for the orphans other
  peers parked on it.** Its next messages, blocks included, were held until
  every one of them was verified. They are now verified afterwards, one at a
  time across the node (#1346).
