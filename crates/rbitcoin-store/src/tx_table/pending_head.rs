//! Unflushed `tx.head` insert list (write-local drain).
//!
//! Sole Class A appender notes txid→fk after body/idx publish. Drain uses
//! [`crate::tx_table::TxTable::head_insert_many`]. Leftover identity is
//! **not** here — confirm identity is in-flight until drain+fence after pin.

use rbitcoin_primitives::Fk;
use std::sync::Mutex;

/// Soft cap on queued inserts. Writer must drain before enqueueing more.
pub const PENDING_HEAD_CAP: usize = 262_144;

pub struct PendingHeadInserts {
    pub queued: Mutex<Vec<([u8; 32], Fk)>>,
    /// Test hook: inserts of a taken list left to fail.
    #[cfg(debug_assertions)]
    pub fail_inserts: std::sync::atomic::AtomicU32,
}

impl PendingHeadInserts {
    pub fn new() -> Self {
        Self {
            queued: Mutex::new(Vec::new()),
            #[cfg(debug_assertions)]
            fail_inserts: std::sync::atomic::AtomicU32::new(0),
        }
    }

    /// The next `n` inserts of a taken list fail before any row is placed.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn fail_next_inserts(&self, n: u32) {
        self.fail_inserts
            .store(n, std::sync::atomic::Ordering::SeqCst);
    }

    #[cfg(debug_assertions)]
    pub fn take_insert_fault(&self) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        self.fail_inserts
            .try_update(SeqCst, SeqCst, |n| n.checked_sub(1))
            .is_ok()
    }

    pub fn len(&self) -> usize {
        self.queued.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn note(&self, entries: &[([u8; 32], Fk)]) {
        if entries.is_empty() {
            return;
        }
        let mut q = self.queued.lock().unwrap_or_else(|e| e.into_inner());
        q.extend_from_slice(entries);
    }

    /// Write-local: same-batch `put_spend` before drain (not leftover).
    pub fn queued_fk(&self, txid: &[u8; 32]) -> Option<Fk> {
        let q = self.queued.lock().unwrap_or_else(|e| e.into_inner());
        q.iter().rev().find(|(t, _)| t == txid).map(|(_, fk)| *fk)
    }

    /// Take queued inserts for drain (write thread, before spawn).
    pub fn take_queued(&self) -> Vec<([u8; 32], Fk)> {
        let mut q = self.queued.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *q)
    }
}

impl Default for PendingHeadInserts {
    fn default() -> Self {
        Self::new()
    }
}
