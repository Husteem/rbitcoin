Changed

- **Hash heads keep their reserved slot table.** Creating `header.head`, a
  replacement head on resize, or the scripthash ingest head reserved the
  slot table with `fallocate` and then punched it back out. On mainnet
  scale that was 768 MiB reserved and freed on every scripthash ingest
  create, and on macOS and Windows, which have no hole punching, 768 MiB
  of zeros written. The table now stays reserved: a slot write cannot hit
  a full disk, and macOS and Windows write nothing up front.
  `TableFile::zero_range` and the hole-punch path are gone.
