Changed

- **A network marker longer than 64 bytes is refused, and an armed mempool failure fires once.**
  The exact-length marker is kept. A skip of one lets the next call through and fails the one after.
