Fixed

- **A prioritised low-fee transaction can enter a full mempool.** The
  admission floor counted its `prioritisetransaction` delta, but the trim
  that follows ranked by base fee and dropped it as `mempool full`. A full
  pool now evicts by the modified fee, as Core does, so a prioritised
  transaction already in the pool is not the first to leave either (#2786).
- **An old fee spike does not come back when the mempool refills.** The
  minimum fee an eviction set decays while the pool has room, but the
  decayed value was not kept: a nearly full pool returned to the spike and
  refused ordinary transactions (#2826).
