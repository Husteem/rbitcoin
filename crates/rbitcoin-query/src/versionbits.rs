//! Core BIP9 deployment states over the stored header chain
//! ([`ChainParams::deployments`]).

use std::collections::HashMap;
use std::sync::Mutex;

use rbitcoin_consensus::versionbits::{
    next_state, signals, Deployment, DeploymentId, DeploymentStart, PeriodEnd, ThresholdState,
    VERSIONBITS_TOP_BITS,
};
use rbitcoin_consensus::ChainParams;
use rbitcoin_primitives::{median_time_past_times, Height, MedianWindow};
use rbitcoin_store::{HeaderRecord, StoreError};

use crate::{Query, QueryError};

/// A deployment's bit and its state for one block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeploymentState {
    pub id: DeploymentId,
    pub bit: u8,
    pub state: ThresholdState,
}

/// A stored header and its height.
#[derive(Clone, Debug)]
pub struct ChainHeader {
    pub height: u32,
    pub rec: HeaderRecord,
}

/// Core `BIP9Stats`: signalling in the period that holds a block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignalStats {
    pub period: u32,
    /// Zero once LOCKED_IN (Core).
    pub threshold: u32,
    pub elapsed: u32,
    pub count: u32,
    pub possible: bool,
    /// Whether each block of the period so far signals, oldest first.
    pub signalling: Vec<bool>,
}

/// Core `BIP9Info` of one deployment at one block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeploymentInfo {
    /// First height of the run of periods that share `current`.
    pub since: u32,
    /// State of the block itself.
    pub current: ThresholdState,
    /// State of the block after it.
    pub next: ThresholdState,
    /// Present while `current` is STARTED or LOCKED_IN.
    pub stats: Option<SignalStats>,
    /// Height at which the deployment is, or will next be, active.
    pub active_since: Option<u32>,
}

/// Core `ComputeBlockVersion`: each bit is set while STARTED or LOCKED_IN.
pub fn compute_block_version(deployments: &[DeploymentState]) -> i32 {
    deployments
        .iter()
        .filter(|d| matches!(d.state, ThresholdState::Started | ThresholdState::LockedIn))
        .fold(VERSIONBITS_TOP_BITS, |version, d| version | (1 << d.bit))
}

/// Core `ThresholdConditionCache`: state of the period after each period-end
/// block hash. Keyed by hash, so a reorg reads the new chain's entries. Only a
/// deployment that can signal inserts, one entry per period end evaluated.
#[derive(Default)]
pub struct VersionBitsCache(Mutex<HashMap<(DeploymentId, [u8; 32]), ThresholdState>>);

impl VersionBitsCache {
    fn get(&self, id: DeploymentId, hash: &[u8; 32]) -> Option<ThresholdState> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&(id, *hash))
            .copied()
    }

    fn insert(&self, id: DeploymentId, hash: [u8; 32], state: ThresholdState) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((id, hash), state);
    }
}

impl Query {
    /// Core `GetStateFor` of every deployment for the block after `tip`.
    pub fn deployment_states(
        &self,
        params: &ChainParams,
        tip: Height,
    ) -> Result<Vec<DeploymentState>, QueryError> {
        let (_, rec) = self.header_at_height(tip)?.ok_or(StoreError::NotFound)?;
        let tip = ChainHeader { height: tip.0, rec };
        DeploymentId::ALL
            .into_iter()
            .map(|id| {
                let dep = params.deployments.get(id);
                Ok(DeploymentState {
                    id,
                    bit: dep.bit,
                    state: self.state_after(id, dep, Some(&tip))?,
                })
            })
            .collect()
    }

    /// Core `VersionBitsCache::Info` of `id` at `block`, which may be off the
    /// active chain.
    pub fn deployment_info(
        &self,
        params: &ChainParams,
        id: DeploymentId,
        block: &ChainHeader,
    ) -> Result<DeploymentInfo, QueryError> {
        let dep = params.deployments.get(id);
        let parent = self.parent_of(block)?;
        let current = self.state_after(id, dep, parent.as_ref())?;
        let next = self.state_after(id, dep, Some(block))?;
        let since = self.state_since(id, dep, parent.as_ref(), current)?;
        let stats = match current {
            ThresholdState::Started => Some(self.signal_stats(dep, block)?),
            ThresholdState::LockedIn => Some(SignalStats {
                threshold: 0,
                possible: false,
                ..self.signal_stats(dep, block)?
            }),
            _ => None,
        };
        let active_since = match (current, next) {
            (ThresholdState::Active, _) => Some(since),
            (_, ThresholdState::Active) => Some(block.height + 1),
            _ => None,
        };
        Ok(DeploymentInfo {
            since,
            current,
            next,
            stats,
            active_since,
        })
    }

    fn parent_of(&self, block: &ChainHeader) -> Result<Option<ChainHeader>, QueryError> {
        if block.height == 0 {
            return Ok(None);
        }
        Ok(Some(ChainHeader {
            height: block.height - 1,
            rec: self.store.get_header(block.rec.prev_fk)?,
        }))
    }

    /// Core `GetStateFor(parent)`: the state of the block after `parent`.
    fn state_after(
        &self,
        id: DeploymentId,
        dep: &Deployment,
        parent: Option<&ChainHeader>,
    ) -> Result<ThresholdState, QueryError> {
        let DeploymentStart::Time(start) = dep.start else {
            return Ok(ThresholdState::Failed);
        };
        let Some(first_end) = parent
            .map(|p| self.period_end_at_or_below(dep, p))
            .transpose()?
            .flatten()
        else {
            return Ok(ThresholdState::Defined);
        };
        let mut end_height = first_end.height;
        let mut end = first_end.rec;
        let mut state = ThresholdState::Defined;
        let mut uncached = Vec::new();
        loop {
            if let Some(known) = self.versionbits.get(id, &end.hash) {
                state = known;
                break;
            }
            let median_time_past = self.median_time_past_through(&end, end_height)?;
            if median_time_past < start {
                self.versionbits
                    .insert(id, end.hash, ThresholdState::Defined);
                break;
            }
            let (signals, prev_end) = self.period_signals(dep, &end, end_height)?;
            uncached.push((
                end.hash,
                PeriodEnd {
                    height: end_height,
                    median_time_past,
                    signals,
                },
            ));
            match prev_end {
                Some(prev) => {
                    end = prev;
                    end_height -= dep.period;
                }
                None => break,
            }
        }
        for (hash, end) in uncached.into_iter().rev() {
            state = next_state(dep, start, state, &end);
            self.versionbits.insert(id, hash, state);
        }
        Ok(state)
    }

    /// Core `GetStateSinceHeightFor(parent)`: the first height of the run of
    /// periods whose state is `current`.
    fn state_since(
        &self,
        id: DeploymentId,
        dep: &Deployment,
        parent: Option<&ChainHeader>,
        current: ThresholdState,
    ) -> Result<u32, QueryError> {
        let (DeploymentStart::Time(_), Some(parent)) = (dep.start, parent) else {
            return Ok(0);
        };
        if current == ThresholdState::Defined {
            return Ok(0);
        }
        let mut end = self
            .period_end_at_or_below(dep, parent)?
            .ok_or(StoreError::NotFound)?;
        while end.height >= dep.period {
            let prev = self.ancestor(&end, end.height - dep.period)?;
            if self.state_after(id, dep, Some(&prev))? != current {
                break;
            }
            end = prev;
        }
        Ok(end.height + 1)
    }

    /// Core `GetStateStatisticsFor(block)`: signalling from the first block of
    /// `block`'s period through `block`.
    fn signal_stats(
        &self,
        dep: &Deployment,
        block: &ChainHeader,
    ) -> Result<SignalStats, QueryError> {
        let elapsed = 1 + block.height % dep.period;
        let mut signalling = Vec::with_capacity(elapsed as usize);
        let mut rec = block.rec.clone();
        signalling.push(signals(rec.version, dep.bit));
        for _ in 1..elapsed {
            rec = self.store.get_header(rec.prev_fk)?;
            signalling.push(signals(rec.version, dep.bit));
        }
        signalling.reverse();
        let count = signalling.iter().filter(|s| **s).count() as u32;
        Ok(SignalStats {
            period: dep.period,
            threshold: dep.threshold,
            elapsed,
            count,
            possible: dep.period - dep.threshold >= elapsed - count,
            signalling,
        })
    }

    /// Core `GetAncestor(h - (h + 1) % period)` of `at`: the last block of the
    /// period before the block after `at`. `None` inside the first period.
    fn period_end_at_or_below(
        &self,
        dep: &Deployment,
        at: &ChainHeader,
    ) -> Result<Option<ChainHeader>, QueryError> {
        let next = at.height.saturating_add(1);
        if next < dep.period {
            return Ok(None);
        }
        self.ancestor(at, next - next % dep.period - 1).map(Some)
    }

    /// `from`'s ancestor at `height`. Reads `prev_fk` until the walk meets the
    /// active chain, then the height index.
    fn ancestor(&self, from: &ChainHeader, height: u32) -> Result<ChainHeader, QueryError> {
        let mut cur = from.clone();
        while cur.height > height {
            let active = self.header_at_height(Height(cur.height))?;
            if active.is_some_and(|(_, rec)| rec.hash == cur.rec.hash) {
                let (_, rec) = self
                    .header_at_height(Height(height))?
                    .ok_or(StoreError::NotFound)?;
                return Ok(ChainHeader { height, rec });
            }
            cur = ChainHeader {
                height: cur.height - 1,
                rec: self.store.get_header(cur.rec.prev_fk)?,
            };
        }
        Ok(cur)
    }

    /// Core `GetMedianTimePast` of `end`, read through `prev_fk` like
    /// [`Self::period_signals`].
    fn median_time_past_through(
        &self,
        end: &HeaderRecord,
        end_height: u32,
    ) -> Result<i64, QueryError> {
        let mut times = vec![end.timestamp];
        let mut rec = end.clone();
        for _ in 0..end_height.min(10) {
            rec = self.store.get_header(rec.prev_fk)?;
            times.push(rec.timestamp);
        }
        let window = MedianWindow::new(&times).map_err(StoreError::Corrupt)?;
        Ok(i64::from(median_time_past_times(window)))
    }

    /// Core `VersionBitsConditionChecker::Condition` count over the period
    /// ending at `end`, read through `prev_fk` so a reorg cannot mix chains.
    /// Also returns the previous period's last header, `None` before genesis.
    fn period_signals(
        &self,
        dep: &Deployment,
        end: &HeaderRecord,
        end_height: u32,
    ) -> Result<(u32, Option<HeaderRecord>), QueryError> {
        let mut rec = end.clone();
        let mut n = u32::from(signals(rec.version, dep.bit));
        for _ in 1..dep.period {
            rec = self.store.get_header(rec.prev_fk)?;
            n += u32::from(signals(rec.version, dep.bit));
        }
        let prev_end = if end_height < dep.period {
            None
        } else {
            Some(self.store.get_header(rec.prev_fk)?)
        };
        Ok((n, prev_end))
    }
}
