Fixed

- **`submitblock` finishes after its client disconnects.** The block was decoded, checked and connected inside the HTTP request, so a client that closed the connection or timed out before connect began lost the block without an error. The submit now runs to the end on its own task, as `sendrawtransaction` does.
