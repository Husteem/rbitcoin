Fixed

- **A tx in the mempool is no longer answered `notfound` while the pool is being written.**
  A peer's `getdata` that arrived during a mempool write, such as the 5 s
  persist, was answered `notfound` for every item left in the message. Bitcoin
  Core then drops the announcement and does not ask that peer again, so on a
  node with few peers a local transaction could stay unbroadcast. The lookup
  now waits for the write on the blocking pool.
