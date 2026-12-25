Fixed

- **Windows: a finished batch of table reads or writes no longer waits 100 ms.**
  Each batch ended by waiting on the completion port, even with nothing left
  in flight.
