Fixed

- **A bad or taken Electrum, Esplora, or SV2 TCP address stops the start.** These
  ports were bound only after catch-up, so a node could sync for hours and
  then exit with `Address already in use`. They are now bound before catch-up,
  and refuse clients until their server starts. No outbound connection is given
  the port in the meantime. Two of these servers on one address are refused
  too. An Esplora unix socket is still bound after catch-up. A `--max-run-secs`
  run with a taken SV2 port now exits with an error (#3162).
