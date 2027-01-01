Added

- **`setnetworkactive` RPC.** `setnetworkactive false` disconnects every
  peer and opens no new session, inbound or outbound, until
  `setnetworkactive true`; RPC, the store and the mempool stay up, so
  `importmempool` can run without announcing the restored pool. Isolated
  broadcasts wait and resume when the network is back.
  `getnetworkinfo.networkactive` now reports the real state instead of
  always `true`. The setting is not saved: a restart turns the network on
  again.
