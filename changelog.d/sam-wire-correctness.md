Fixed

- **Native incoming P2P I2P.** Accept SAM streams without a Bitcoin TCP callback listener, including with `listen=0`. Use logical I2P endpoints and announce the persistent destination only while incoming acceptance is ready. Preserve the existing key and wallet forwarding.
- **SAM reply and keepalive handling.** Validate reply types, result fields and the negotiated 3.1–3.3 version. Preserve keepalive payloads during setup and session use, and limit raw message size. Report result codes without exposing router-supplied destination keys or messages.
