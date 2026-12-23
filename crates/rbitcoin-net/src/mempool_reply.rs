//! Reply to a peer's BIP35 `mempool` request.
//!
//! Only a peer with the `mempool` permission (`--net-permission mempool@…`)
//! is answered. `NODE_BLOOM` is never advertised, so any other requester is
//! disconnected unless it has `noban` (Core `net_processing.cpp`, v31.1,
//! `NetMsgType::MEMPOOL`).
//!
//! The request is only noted when it arrives. The session heartbeat lists the
//! pool once and queues the `inv` messages, best chunk first with parents
//! before children, so a request that arrives while a reply is still being
//! sent adds at most one more reply. A reply larger than the send budget
//! waits in `MempoolReply::tail` until the writer drains.
//!
//! Memory: the tail holds one [`Inventory`] per live transaction, for the
//! time the writer needs.

use crate::chain::ChainHub;
use crate::codec::TX_INV_BATCH;
use crate::error::NetError;
use crate::net_permissions::NetPermissionFlags;
use crate::peer::PeerFollowState;
use crate::peers::{LivePeer, PeerConnType};
use crate::send_queue::PeerOutTx;
use bitcoin::p2p::message::NetworkMessage;
use bitcoin::p2p::message_blockdata::Inventory;

/// Per-session state of the reply.
#[derive(Default)]
pub struct MempoolReply {
    requested: bool,
    tail: std::vec::IntoIter<Inventory>,
}

/// Note a `mempool` request. `false` when this peer may not ask.
pub(crate) fn note_request(follow: &mut PeerFollowState, session: Option<&LivePeer>) -> bool {
    if !session.is_some_and(|s| s.has_net_perm(NetPermissionFlags::MEMPOOL)) {
        return false;
    }
    follow.mempool_reply.requested = true;
    true
}

/// Queue the noted reply, up to the send budget. A pool still waiting for
/// its purge after initial block download can hold confirmed transactions,
/// so the request waits for that. A block-relay-only session gets no reply.
pub(crate) async fn queue_reply(
    hub: &ChainHub,
    out_tx: &PeerOutTx,
    follow: &mut PeerFollowState,
    s: &LivePeer,
) -> Result<(), NetError> {
    let reply = &mut follow.mempool_reply;
    if s.send_over_budget() {
        return Ok(());
    }
    if reply.tail.len() == 0 {
        if !reply.requested || hub.in_ibd() || hub.mempool().is_none_or(|m| !m.pool_maintained()) {
            return Ok(());
        }
        reply.requested = false;
        if s.conn_type == PeerConnType::BlockRelay {
            return Ok(());
        }
        reply.tail = crate::mempool_sync::off_reactor(hub, s, list_pool)
            .await?
            .into_iter();
        rbitcoin_log::info!(
            "p2p: mempool request from peer={} answered with {} transactions",
            s.id,
            reply.tail.len()
        );
    }
    while reply.tail.len() > 0 && !s.send_over_budget() {
        let batch = reply.tail.by_ref().take(TX_INV_BATCH).collect();
        out_tx.send(NetworkMessage::Inv(batch))?;
    }
    if reply.tail.len() == 0 {
        reply.tail = Vec::new().into_iter();
    }
    Ok(())
}

/// Announce every live transaction the peer's `feefilter` lets through, and
/// raise the session's INV sequence over all of them so that `getdata` is
/// served for each, however many there are.
fn list_pool(hub: &ChainHub, s: &LivePeer) -> Vec<Inventory> {
    let Some(mp) = hub.mempool() else {
        return Vec::new();
    };
    let (rows, last_seq) = mp.relay_rows_in_mining_order();
    #[cfg(debug_assertions)]
    {
        let hook = mp.after_reply_rows.lock().unwrap().take();
        if let Some(hook) = hook {
            hook();
        }
    }
    let peer_min = s.minfeefilter_sat_kvb();
    let reply = rows
        .into_iter()
        .filter(|row| row.rate_sat_kvb >= peer_min)
        .map(|row| {
            s.note_announced_tx(row.txid, row.wtxid);
            s.tx_announcement(row.txid, row.wtxid)
        })
        .collect();
    s.note_tx_inv_seq_at_least(last_seq.saturating_add(1));
    reply
}
