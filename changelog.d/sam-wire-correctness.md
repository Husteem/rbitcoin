Fixed

- **Native incoming P2P I2P.** Accept SAM streams without a Bitcoin TCP callback listener, including with `listen=0`. Use logical I2P endpoints and announce the persistent destination only while incoming acceptance is ready. Preserve the existing key and wallet forwarding.
- **Outgoing I2P identity ownership.** Give each outgoing-only connection its own transient SAM session for the connection lifetime. Release it on failure or cancellation, and leave ordinary RPC available while SAM is unavailable. Incoming-enabled ordinary outgoing peers keep using the persistent destination.
- **SAM reply and keepalive handling.** Validate reply types, result fields and the negotiated 3.1–3.3 version. Preserve keepalive payloads during setup and session use, and limit raw message size. Report result codes without exposing router-supplied destination keys or messages.
