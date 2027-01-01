Fixed

- On SIGTERM, SIGINT and SIGHUP, waiting RPC calls such as `waitfornewblock` now get their reply, as after the `stop` call. Before, their connections closed with no answer.
