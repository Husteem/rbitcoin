Fixed

- **Catch-up leaves a losing chain when the better one wins late.** When a chain that forks below the confirmed tip had less work in its first 2,000 headers and more in a later batch, catch-up switched its header walk to it but never asked again for the headers it had skipped. It stayed on the losing chain. A first peer serving a cheap chain could hold a new node there. The skipped headers are now asked for from the fork point. Also, a peer's headers message now waits when the header thread is busy. Before, it could be dropped. It still is when more than 512 are waiting.
