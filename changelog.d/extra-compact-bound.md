Fixed

- **An unsolicited `blocktxn` is not stored for compact reconstruction.** The extra-compact pool also drops the oldest bodies once their serialized size passes 4,000,000 bytes. A single body larger than that cap is ignored.
