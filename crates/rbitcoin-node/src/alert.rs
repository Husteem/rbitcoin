//! `--alert-notify`: run a command when the chain first gives a warning.

use rbitcoin_log::warn;
use rbitcoin_net::ChainHub;
use rbitcoin_primitives::Network;
use std::sync::Arc;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinHandle;

/// Check for an unknown-rules warning now and after each new tip. The first
/// one runs `cmd` and ends the task, so a command runs once per start. With
/// `--trust-peer` its standing line in the RPC warnings is not an alert.
pub fn spawn_alert_notify(cmd: String, hub: Arc<ChainHub>, network: Network) -> JoinHandle<()> {
    let mut tips = hub.subscribe_tips();
    tokio::spawn(async move {
        loop {
            // The check reads the current tip, so it covers every queued one.
            while tips.try_recv().is_ok() {}
            let h = Arc::clone(&hub);
            let warnings = rbitcoin_net::off_pool_budgeted(move || {
                rbitcoin_net::versionbit_warning_strings(&h.query, network, &h.params)
            })
            .await;
            if !warnings.is_empty() {
                run_detached(alert_command(&cmd, &warnings.join(", ")));
                return;
            }
            if let Err(RecvError::Closed) = tips.recv().await {
                return;
            }
        }
    })
}

/// `cmd` with `%s` as `message` in single quotes (Core `ShellEscape`), so
/// `(versionbit N)` is not a subshell.
fn alert_command(cmd: &str, message: &str) -> String {
    let quoted = format!("'{}'", message.replace('\'', "'\\''"));
    cmd.replace("%s", &quoted)
}

fn run_detached(cmd: String) {
    let spawned = std::thread::Builder::new()
        .name("alert-notify".into())
        .spawn(move || {
            match std::process::Command::new("sh")
                .arg("-c")
                .arg(&cmd)
                .status()
            {
                Ok(st) if st.success() => {}
                Ok(st) => warn!("alert-notify exited {st}: {cmd}"),
                Err(e) => warn!("alert-notify failed: {e}: {cmd}"),
            }
        });
    if let Err(e) = spawned {
        warn!("alert-notify thread failed: {e}");
    }
}
