Changed

- **IBD starts a tip barrier at most once every 2 s.** A write batch that
  commits inside that period leaves its Class C barrier owed, and the next
  barrier covers every batch since. The confirm writer runs an owed barrier
  when it idles or exits. A disconnect, a rewind, and shutdown seal first.
  A kill during IBD loses up to 2 s of confirmed blocks, and restart
  downloads them again. `--prune-seqsigwit` keeps one barrier per batch.
