Changed

- **Open syncs the Class A lengths it cuts.** After a crash, open cuts each
  Class A file back to the creates a durable record names. It now syncs
  those shorter lengths before the first append, so that append writes past
  the durable end like any other. An open that cuts nothing syncs nothing
  extra.
