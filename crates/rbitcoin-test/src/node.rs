//! Shared `run_p2p` spawn/stop helpers for `rbitcoin-test` journeys.

use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use rbitcoin_node::{NodeConfig, NodeError};
use rbitcoin_primitives::Network;
use serde_json::json;
use tokio::task::JoinHandle;

use crate::jsonrpc::try_jsonrpc;
use crate::listeners::any_port;

/// Captured `(level, line)` entries from one `run_p2p` run.
pub type RunLogs = Vec<(rbitcoin_log::Level, String)>;

/// Default tiny-head regtest [`NodeConfig`] with ephemeral P2P bind and seeds off.
pub fn regtest_node_cfg(datadir: &Path) -> NodeConfig {
    let mut cfg = NodeConfig::default()
        .with_datadir(datadir)
        .with_network(Network::Regtest)
        .with_tiny_heads()
        .with_p2p_listen(any_port());
    cfg.listen.use_seeds = false;
    cfg.listen.connect.clear();
    cfg
}

fn clear_run_dir(datadir: &Path) {
    let run_dir = datadir.join("run");
    if run_dir.exists() {
        let _ = std::fs::remove_dir_all(&run_dir);
    }
}

/// Spawn `run_p2p` on a blocking worker thread inside a [`rbitcoin_net::BlockingRegion`].
pub fn spawn_run_p2p(cfg: NodeConfig) -> JoinHandle<Result<(), NodeError>> {
    clear_run_dir(cfg.datadir.path());
    tokio::task::spawn_blocking(move || {
        let _block = rbitcoin_net::BlockingRegion::enter();
        tokio::runtime::Handle::current().block_on(rbitcoin_node::run_p2p(cfg))
    })
}

/// Like [`spawn_run_p2p`], also capturing process log lines for the run.
pub fn spawn_run_p2p_logs(cfg: NodeConfig) -> JoinHandle<(Result<(), NodeError>, RunLogs)> {
    clear_run_dir(cfg.datadir.path());
    tokio::task::spawn_blocking(move || {
        struct LogGuard;
        impl Drop for LogGuard {
            fn drop(&mut self) {
                rbitcoin_log::capture_logs(false);
            }
        }
        let _block = rbitcoin_net::BlockingRegion::enter();
        rbitcoin_log::capture_logs(true);
        let _guard = LogGuard;
        let out = tokio::runtime::Handle::current().block_on(rbitcoin_node::run_p2p(cfg));
        let logs = rbitcoin_log::take_logs();
        (out, logs)
    })
}

/// Ask `rpc` to stop and wait up to 20s for `run_p2p` to exit cleanly.
pub async fn stop_run_p2p(rpc: SocketAddr, node: JoinHandle<Result<(), NodeError>>) {
    let _ = try_jsonrpc(rpc, "stop", json!([])).await;
    tokio::time::timeout(Duration::from_secs(20), node)
        .await
        .expect("run_p2p stop timeout")
        .expect("run_p2p join")
        .expect("run_p2p exit ok");
}

/// Ask `rpc` to stop, wait up to 30s for `run_p2p`, and return captured logs.
pub async fn stop_run_p2p_logs(
    rpc: SocketAddr,
    node: JoinHandle<(Result<(), NodeError>, RunLogs)>,
) -> RunLogs {
    let _ = try_jsonrpc(rpc, "stop", json!([])).await;
    let (res, logs) = tokio::time::timeout(Duration::from_secs(30), node)
        .await
        .expect("run_p2p stop timeout")
        .expect("run_p2p join");
    res.expect("run_p2p exit ok");
    logs
}
