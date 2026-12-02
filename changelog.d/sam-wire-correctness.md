Fixed

- **SAM reply and keepalive handling.** Validate reply types, result fields and the negotiated 3.1–3.3 version. Preserve keepalive payloads during setup and session use, and limit raw message size. Report result codes without exposing router-supplied destination keys or messages.
