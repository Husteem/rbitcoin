Fixed

- **A full mempool evicts a cluster's last chunk, as Core does.** The
  worst-chunk index kept the chunk with the lowest whole-vbyte feerate,
  which picked an equal-feerate parent, or an earlier chunk whose rounded
  rate was lower, and evicting it removed every chunk after it too. The
  index now keeps each cluster's last chunk, so an equal-feerate chain
  loses only its tail (#1923).
- **A restored conflict and a replacement are spared by their own trim.**
  The trim drops other chunks instead, including an earlier chunk of the
  spared tx's own cluster, and removes the spared tx only when nothing
  else is left and the pool is still over the cap, so the pool always ends
  within `maxmempool`.
