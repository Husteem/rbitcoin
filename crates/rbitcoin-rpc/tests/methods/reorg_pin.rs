use super::{ctx_regtest_hub, ctx_shared, dispatch, rest_text};
use axum::http::StatusCode;
use rbitcoin_query::chain_view::after_next_height_of_hash_hit;
use rbitcoin_rpc::methods::rest::{dispatch_rest, serialize_rest_filter};
use rbitcoin_rpc::methods::{parse_hash32_display, RpcContext};
use serde_json::json;

/// Mine one regtest block paying to `descriptor`, then return its display hash.
fn mine_one(ctx: &RpcContext, descriptor: &str) -> String {
    dispatch(
        ctx,
        "generatetodescriptor",
        vec![json!(1), json!(descriptor)],
    )
    .unwrap()[0]
        .as_str()
        .unwrap()
        .to_string()
}

/// Replace `old_tip` at its height with a competing block paying to `descriptor`.
fn replace_tip(ctx: &RpcContext, old_tip: &str, descriptor: &str) -> String {
    dispatch(ctx, "invalidateblock", vec![json!(old_tip)]).unwrap();
    mine_one(ctx, descriptor)
}

#[test]
fn rest_blockfilter_does_not_stamp_replacement_filter_on_reorg_and_stays_watermark_only() {
    let (ctx, dir, _hub) = ctx_regtest_hub();
    ctx.query.set_block_filter_index(true).unwrap();
    rbitcoin_query::prepare_live_indexes(&ctx.query).unwrap();

    let mut active_a = mine_one(&ctx, "raw(51)");
    let filter_a_json = dispatch(&ctx, "getblockfilter", vec![json!(active_a)]).unwrap();
    let filter_a_hex = filter_a_json["filter"].as_str().unwrap().to_string();
    let filter_a_bytes = rbitcoin_primitives::hex_decode(&filter_a_hex).unwrap();
    let hash_a_bytes = parse_hash32_display(&active_a).unwrap();

    // Stable chain serves A in all three formats.
    let (st, body) = rest_text(
        &ctx,
        &format!("/rest/blockfilter/basic/{active_a}.json"),
        "",
    );
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).unwrap()["filter"],
        json!(filter_a_hex)
    );
    let bin = dispatch_rest(
        &ctx,
        &format!("/rest/blockfilter/basic/{active_a}.bin"),
        "",
        &[],
    );
    assert_eq!(bin.status, StatusCode::OK);
    assert_eq!(
        bin.body,
        serialize_rest_filter(&hash_a_bytes, &filter_a_bytes)
    );
    let (st, hex) = rest_text(&ctx, &format!("/rest/blockfilter/basic/{active_a}.hex"), "");
    assert_eq!(st, StatusCode::OK, "{hex}");
    assert_eq!(hex.trim(), rbitcoin_primitives::hex_encode(&bin.body));

    // Mid-call reorg replacing A with B (and sealing B's filter at the same height)
    // must never serve B's filter or stamp A's hash onto B's filter.
    let mut last_stale = String::new();
    for (idx, ext) in ["json", "bin", "hex"].into_iter().enumerate() {
        let replace_desc = format!("raw({})", 52 + idx);
        let target = active_a.clone();
        let ctx_reorg = ctx_shared(&ctx);
        after_next_height_of_hash_hit(move |_| {
            let _ = replace_tip(&ctx_reorg, &target, &replace_desc);
        });
        let reply = dispatch_rest(
            &ctx,
            &format!("/rest/blockfilter/basic/{active_a}.{ext}"),
            "",
            &[],
        );
        let text = String::from_utf8_lossy(&reply.body);
        assert_eq!(
            reply.status,
            StatusCode::NOT_FOUND,
            "rest::blockfilter .{ext} must reject moved block, not serve replacement: {text}"
        );
        assert!(
            text.contains("not found"),
            "rest::blockfilter .{ext} must report not found: {text}"
        );
        last_stale = active_a;
        active_a = dispatch(&ctx, "getbestblockhash", vec![])
            .unwrap()
            .as_str()
            .unwrap()
            .to_string();
    }

    // Stale block with archived body: RPC getblockfilter rebuilds it, but REST stays
    // watermark-only and refuses without rebuilding stale branches.
    assert!(dispatch(&ctx, "getblockfilter", vec![json!(last_stale)]).is_ok());
    let (st, body) = rest_text(
        &ctx,
        &format!("/rest/blockfilter/basic/{last_stale}.json"),
        "",
    );
    assert_eq!(st, StatusCode::NOT_FOUND, "{body}");
    assert!(body.contains("not found"), "{body}");

    // Active block past the watermark still returns "still in the process of being indexed".
    let unsealed = mine_one(&ctx, "raw(55)");
    ctx.query
        .block_filter_table()
        .unwrap()
        .truncate_through(Some(rbitcoin_primitives::Height(1)))
        .unwrap();
    let (st, body) = rest_text(
        &ctx,
        &format!("/rest/blockfilter/basic/{unsealed}.json"),
        "",
    );
    assert_eq!(st, StatusCode::NOT_FOUND, "{body}");
    assert!(
        body.contains("still in the process of being indexed"),
        "{body}"
    );

    // Mid-call reorg on an unsealed height reports not found, not still-indexing.
    let target = unsealed.clone();
    let ctx_reorg = ctx_shared(&ctx);
    after_next_height_of_hash_hit(move |_| {
        let _ = replace_tip(&ctx_reorg, &target, "raw(56)");
        ctx_reorg
            .query
            .block_filter_table()
            .unwrap()
            .truncate_through(Some(rbitcoin_primitives::Height(1)))
            .unwrap();
    });
    let (st, body) = rest_text(
        &ctx,
        &format!("/rest/blockfilter/basic/{unsealed}.json"),
        "",
    );
    assert_eq!(st, StatusCode::NOT_FOUND, "{body}");
    assert!(
        body.contains(&format!("{unsealed} not found")),
        "moved unsealed block must report not found, not still-indexing: {body}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
