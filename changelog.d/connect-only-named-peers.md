Changed

- **`--connect` syncs only with the peers it names, during catch-up too.**
  Catch-up filled its free slots from the peers file, and a sole name that did
  not resolve at start-up sent every dial there. The node now waits for such a
  name. Behind `--proxy`, catch-up dials a name through the proxy; it left
  names out before (#2827).
