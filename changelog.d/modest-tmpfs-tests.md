Changed

- **Tests fit a small tmpfs.** `block_filter::a_rolled_index_stays_behind_the_other_tables_index`
  no longer fills a ~4.5 GiB file on tmpfs. It leaves sparse room past the
  offset limit, so its write needs no grow. The whole suite now passes
  one test at a time on a 512 MiB tmpfs.
