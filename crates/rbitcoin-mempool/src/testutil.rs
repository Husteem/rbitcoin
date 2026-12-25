//! Test-only mempool hooks. Not an operator API.

#[cfg(debug_assertions)]
use crate::store::Mempool;

/// Pretend the pool holds as many txs as the slot table allows, so a trim
/// drops one for each that enters.
#[cfg(debug_assertions)]
pub fn pin_live_limit(pool: &mut Mempool) {
    pool.live_limit = pool.live_count();
}
