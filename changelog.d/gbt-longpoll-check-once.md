Fixed

- **A `getblocktemplate` longpoll that fails the mainnet peer or IBD
  check returns that error.** If a peer connected or IBD ended while the
  call waited for an RPC work slot, the node ran the check again, then
  held a blocking thread and the work slot for up to 120 s while it
  waited. The call now returns the `-9` or `-10` error it first hit, as
  Core does, since Core checks once before the wait.
