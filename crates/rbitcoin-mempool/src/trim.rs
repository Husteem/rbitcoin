//! Bring clusters that are over the limits back within them.
//!
//! Admission refuses a tx that would overfill its cluster, so only two events
//! leave one: a tx that returns from a disconnected block joins the clusters
//! its outputs fund, and an operator lowers the limits of a saved pool.

use bitcoin::Txid;
use std::cmp::Ordering;
use std::collections::{BTreeSet, BinaryHeap, HashMap, HashSet};

use crate::graph::TxGraph;
use crate::linearize::FeeFrac;

/// The clusters the kept txs form, as each one is taken.
#[derive(Default)]
struct Kept {
    /// Union-find parent of each kept tx.
    up: HashMap<Txid, Txid>,
    /// Member count and raw weight, by root.
    size: HashMap<Txid, (usize, u64)>,
}

impl Kept {
    fn root(&mut self, mut t: Txid) -> Option<Txid> {
        let mut up = *self.up.get(&t)?;
        while up != t {
            let next = self.up[&up];
            self.up.insert(t, next);
            t = up;
            up = next;
        }
        Some(t)
    }

    /// Keep `t` if all of `needs` are kept and the cluster it joins them into
    /// is within the limits of `g`.
    fn take(&mut self, g: &TxGraph, t: Txid, needs: impl IntoIterator<Item = Txid>) -> bool {
        let Some(roots) = needs
            .into_iter()
            .map(|n| self.root(n))
            .collect::<Option<BTreeSet<Txid>>>()
        else {
            return false;
        };
        let own = g.get(&t).map_or(0, |e| e.weight);
        let (count, weight) = roots.iter().fold((1, own), |(n, w), r| {
            let (rn, rw) = self.size[r];
            (n + rn, w + rw)
        });
        if g.over_cluster_limits(count, weight) {
            return false;
        }
        // The larger side stays the root, so a walk up is short.
        let root = roots
            .iter()
            .copied()
            .max_by_key(|r| self.size[r].0)
            .unwrap_or(t);
        for r in roots.into_iter().chain([t]) {
            self.up.insert(r, root);
        }
        self.size.insert(root, (count, weight));
        true
    }
}

/// A tx whose needs are all kept, ranked by the feerate of its chunk.
struct Ready {
    rate: FeeFrac,
    txid: Txid,
}

impl Ord for Ready {
    fn cmp(&self, other: &Self) -> Ordering {
        self.rate
            .rank(&other.rate)
            .then_with(|| other.txid.cmp(&self.txid))
    }
}

impl PartialOrd for Ready {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Ready {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Ready {}

impl TxGraph {
    /// Core `TxGraph::Trim`: what to drop from the clusters that returning
    /// txs joined past the limits, children first. The clusters from before
    /// the join are merged best chunk first, each in its own mining order, so
    /// the joined cluster is never linearized. Forgets the joins.
    pub(crate) fn trim_joined(&mut self) -> Vec<Txid> {
        let seeds = std::mem::take(&mut self.over_limit);
        let mut seen = HashSet::new();
        let mut drop = HashSet::new();
        for seed in seeds {
            if seen.contains(&seed) {
                continue;
            }
            let Some((members, weight)) = self.component_members(&seed) else {
                continue;
            };
            seen.extend(members.iter().copied());
            if self.over_cluster_limits(members.len(), weight) {
                drop.extend(self.joined_excess(&members));
            }
        }
        self.joins.clear();
        self.children_first(&drop)
    }

    fn joined_excess(&self, members: &BTreeSet<Txid>) -> Vec<Txid> {
        let delta = |t: Txid| self.fee_delta(t);
        let mut rate = HashMap::new();
        let mut needs: HashMap<Txid, Vec<Txid>> = HashMap::new();
        let mut then: HashMap<Txid, Vec<Txid>> = HashMap::new();
        let mut need = |parent: Txid, child: Txid| {
            needs.entry(child).or_default().push(parent);
            then.entry(parent).or_default().push(child);
        };
        for t in members {
            if rate.contains_key(t) {
                continue;
            }
            let part = self.unjoined_members(t);
            let order = self.linearize_delta(&part, &delta);
            for w in order.windows(2) {
                need(w[0], w[1]);
            }
            for ch in self.chunkify_delta(&order, &delta) {
                let ids = ch.txids.iter().copied().collect();
                let fee = self.set_modified_fee(&ids, &delta);
                rate.extend(ids.into_iter().map(|t| (t, FeeFrac::new(fee, ch.weight))));
            }
        }
        for (parent, child) in &self.joins {
            if members.contains(parent) && members.contains(child) {
                need(*parent, *child);
            }
        }
        let mut left: HashMap<Txid, usize> = needs.iter().map(|(t, n)| (*t, n.len())).collect();
        let ready = |t: &Txid| Ready {
            rate: rate[t],
            txid: *t,
        };
        let mut heap: BinaryHeap<Ready> = members
            .iter()
            .filter(|t| !needs.contains_key(*t))
            .map(ready)
            .collect();
        let mut kept = Kept::default();
        while let Some(Ready { txid, .. }) = heap.pop() {
            let its = needs.get(&txid).into_iter().flatten().copied();
            if !kept.take(self, txid, its) {
                continue;
            }
            for child in then.get(&txid).into_iter().flatten() {
                let n = left.entry(*child).or_default();
                *n = n.saturating_sub(1);
                if *n == 0 {
                    heap.push(ready(child));
                }
            }
        }
        members
            .iter()
            .filter(|t| !kept.up.contains_key(*t))
            .copied()
            .collect()
    }

    /// What Core's `mempool.dat` load would refuse under the limits set now,
    /// children first: each cluster is taken in mining order, and a tx that
    /// does not fit is left out alone, with what spends it.
    pub(crate) fn trim_reloaded(&mut self) -> Vec<Txid> {
        let mut seen = HashSet::new();
        let mut drop = HashSet::new();
        for t in self.entries.keys() {
            if seen.contains(t) {
                continue;
            }
            let Some((members, weight)) = self.component_members(t) else {
                continue;
            };
            seen.extend(members.iter().copied());
            if !self.over_cluster_limits(members.len(), weight) {
                continue;
            }
            let mut kept = Kept::default();
            for t in self.linearize_delta(&members, &|t| self.fee_delta(t)) {
                let parents = self.get(&t).map(|e| e.parents.clone());
                if !kept.take(self, t, parents.unwrap_or_default()) {
                    drop.insert(t);
                }
            }
        }
        // A cluster too large for the limits before can fit the new ones.
        for t in std::mem::take(&mut self.over_limit) {
            self.index_cluster_of(&t);
        }
        self.children_first(&drop)
    }

    /// `set`, which holds every descendant of its members, children first.
    fn children_first(&self, set: &HashSet<Txid>) -> Vec<Txid> {
        let mut out = Vec::with_capacity(set.len());
        let mut seen = HashSet::new();
        for root in set {
            let mut stack = vec![(*root, false)];
            while let Some((t, done)) = stack.pop() {
                if done {
                    out.push(t);
                } else if seen.insert(t) {
                    stack.push((t, true));
                    let kids = self.get(&t).into_iter().flat_map(|e| &e.children);
                    stack.extend(kids.map(|c| (*c, false)));
                }
            }
        }
        out
    }
}
