Changed

- **The pages a person reads first are split into short sentences.**
  README, the security policy, architecture, compatibility, fee estimation,
  and the operator guides for setup, operations, storage, and client
  interfaces keep the same flags, numbers, and limits. The long
  Electrum and Esplora notes in `COMPAT.md` are subsections, including
  Electrum `testmempoolaccept`. An Esplora
  as-of response stamps the requested hash, and an empty chain omits
  the chain-tip headers. A fee target whose history is still loading
  has no historical rate; flow can still answer at α = 1. Schema, crash
  recovery, and the agent contracts are unchanged.
