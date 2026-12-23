Fixed

- **A slow I2P peer no longer holds up initial sync.** Peers were dialed in waves, and a wave ended only when its slowest dial did. An I2P dial may take seven minutes, so one unreachable I2P peer kept ready peers waiting that long, both at startup and when replacing a lost peer. Sync now starts from the peers that are ready once the ordinary connect timeout passes, and an I2P peer joins when its dial completes.
