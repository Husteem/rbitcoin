Fixed

- **A node whose peers are all down can extend its own chain.** While the
  startup catch-up dialed for a first peer, `submitblock` answered `-28`
  and blocks from inbound peers were not requested. On a private chain, a
  block producer restarted on a tip over a day old while its `--connect`
  peer was gone could not mine again (#2788). Tip connects now run until
  catch-up has a peer. Once the tip is above genesis, recent, and at
  `--min-chain-work`, and no heavier header chain is stored, the node
  leaves catch-up and enters tip follow without one.
