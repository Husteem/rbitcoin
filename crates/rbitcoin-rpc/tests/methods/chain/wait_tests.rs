use rbitcoin_rpc::methods::chain::*;
use rbitcoin_rpc::methods::*;
use serde_json::json;

#[test]
fn wait_timeout_ms_caps_at_two_minutes() {
    let huge = RpcParams::positional(vec![json!(500_000)]);
    assert_eq!(wait_timeout_ms(&huge, 0, "timeout").unwrap(), 120_000);
    let absent = RpcParams::positional(vec![]);
    assert_eq!(wait_timeout_ms(&absent, 0, "timeout").unwrap(), 30_000);
    // Core waits without end at 0. Here that is the cap, not no wait.
    let endless = RpcParams::positional(vec![json!(0)]);
    assert_eq!(wait_timeout_ms(&endless, 0, "timeout").unwrap(), 120_000);
    let short = RpcParams::positional(vec![json!(50)]);
    assert_eq!(wait_timeout_ms(&short, 0, "timeout").unwrap(), 50);
}
