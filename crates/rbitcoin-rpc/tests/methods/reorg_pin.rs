use super::{ctx_regtest_hub, ctx_shared, dispatch, rest_text};
use axum::http::StatusCode;
use bitcoin::consensus::deserialize;
use bitcoin::{block::Header as BlockHeader, Block};
use rbitcoin_query::chain_view::after_next_height_of_hash_hit;
use rbitcoin_rpc::methods::chain::before_next_getblock_finish;
use rbitcoin_rpc::methods::rest::{
    before_next_rest_header_continue, before_next_rest_headers_encode, dispatch_rest,
    serialize_rest_filter,
};
use rbitcoin_rpc::methods::{parse_hash32_display, RpcContext, ERR_INTERNAL};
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

#[test]
fn getblockheader_mid_reorg_answers_for_requested_hash_and_uses_active_finish() {
    let (ctx, dir, _hub) = ctx_regtest_hub();

    // Verbose getblockheader across a reorg right after height_of_hash.
    let hash_a = mine_one(&ctx, "raw(51)");
    let before_a = dispatch(&ctx, "getblockheader", vec![json!(hash_a), json!(true)]).unwrap();
    let target = hash_a.clone();
    let ctx_reorg = ctx_shared(&ctx);
    after_next_height_of_hash_hit(move |_| {
        let _ = replace_tip(&ctx_reorg, &target, "raw(52)");
    });
    let after_a = dispatch(&ctx, "getblockheader", vec![json!(hash_a), json!(true)]).unwrap();
    assert_eq!(after_a["hash"], json!(hash_a), "{after_a}");
    assert_eq!(after_a["confirmations"], json!(-1), "{after_a}");
    assert_eq!(after_a["merkleroot"], before_a["merkleroot"], "{after_a}");
    assert_eq!(
        after_a["previousblockhash"], before_a["previousblockhash"],
        "{after_a}"
    );
    assert_eq!(after_a["nTx"], before_a["nTx"], "{after_a}");
    assert!(after_a.get("nextblockhash").is_none(), "{after_a}");

    // Non-verbose getblockheader across a reorg right after height_of_hash.
    let hash_a2 = mine_one(&ctx, "raw(53)");
    let before_hex = dispatch(&ctx, "getblockheader", vec![json!(hash_a2), json!(false)]).unwrap();
    let target = hash_a2.clone();
    let ctx_reorg = ctx_shared(&ctx);
    after_next_height_of_hash_hit(move |_| {
        let _ = replace_tip(&ctx_reorg, &target, "raw(54)");
    });
    let after_hex = dispatch(&ctx, "getblockheader", vec![json!(hash_a2), json!(false)]).unwrap();
    assert_eq!(
        after_hex, before_hex,
        "non-verbose getblockheader must return requested block header, not replacement"
    );

    // Late tip advance before ActiveAt::finish updates confirmations and nextblockhash.
    let hash_c = mine_one(&ctx, "raw(55)");
    before_next_getblock_finish(|ctx: &RpcContext| {
        let _ = mine_one(ctx, "raw(56)");
    });
    let hdr_c = dispatch(&ctx, "getblockheader", vec![json!(hash_c), json!(true)]).unwrap();
    let next_hash = dispatch(&ctx, "getbestblockhash", vec![]).unwrap();
    assert_eq!(hdr_c["hash"], json!(hash_c), "{hdr_c}");
    assert_eq!(hdr_c["confirmations"], json!(2), "{hdr_c}");
    assert_eq!(hdr_c["nextblockhash"], next_hash, "{hdr_c}");

    // Late reorg before ActiveAt::finish falls back cleanly to the off-chain header.
    let hash_d = mine_one(&ctx, "raw(57)");
    let target = hash_d.clone();
    before_next_getblock_finish(move |ctx: &RpcContext| {
        let _ = replace_tip(ctx, &target, "raw(58)");
    });
    let hdr_d = dispatch(&ctx, "getblockheader", vec![json!(hash_d), json!(true)]).unwrap();
    assert_eq!(hdr_d["hash"], json!(hash_d), "{hdr_d}");
    assert_eq!(hdr_d["confirmations"], json!(-1), "{hdr_d}");
    assert!(hdr_d.get("nextblockhash").is_none(), "{hdr_d}");

    // Unreadable slots_around at ActiveAt::finish is -32603, not a disconnected header.
    let tip = dispatch(&ctx, "getbestblockhash", vec![]).unwrap();
    before_next_getblock_finish(|ctx: &RpcContext| ctx.query.fail_next_header_read_cancelled());
    let err = dispatch(&ctx, "getblockheader", vec![tip, json!(true)])
        .expect_err("unreadable tip sample must fail getblockheader");
    assert_eq!(err["code"], ERR_INTERNAL, "{err}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rest_block_serves_requested_hash_across_reorg_and_stale_lookup() {
    let (ctx, dir, _hub) = ctx_regtest_hub();

    // `.bin` across a mid-call reorg right after height_of_hash.
    let hash_a = mine_one(&ctx, "raw(51)");
    let target = hash_a.clone();
    let ctx_reorg = ctx_shared(&ctx);
    after_next_height_of_hash_hit(move |_| {
        let _ = replace_tip(&ctx_reorg, &target, "raw(52)");
    });
    let bin = dispatch_rest(&ctx, &format!("/rest/block/{hash_a}.bin"), "", &[]);
    assert_eq!(bin.status, StatusCode::OK);
    let blk_a: Block = deserialize(&bin.body).expect("decode .bin block");
    assert_eq!(
        blk_a.block_hash().to_string(),
        hash_a,
        "rest::block .bin must return requested block A, not replacement block B"
    );

    // `.hex` across a mid-call reorg right after height_of_hash.
    let hash_a2 = mine_one(&ctx, "raw(53)");
    let target = hash_a2.clone();
    let ctx_reorg = ctx_shared(&ctx);
    after_next_height_of_hash_hit(move |_| {
        let _ = replace_tip(&ctx_reorg, &target, "raw(54)");
    });
    let (st, hex_body) = rest_text(&ctx, &format!("/rest/block/{hash_a2}.hex"), "");
    assert_eq!(st, StatusCode::OK, "{hex_body}");
    let blk_a2: Block =
        deserialize(&rbitcoin_primitives::hex_decode(hex_body.trim()).unwrap()).unwrap();
    assert_eq!(
        blk_a2.block_hash().to_string(),
        hash_a2,
        "rest::block .hex must return requested block A2, not replacement block B2"
    );

    // `.json` and `/rest/block/notxdetails/` are already pinned via getblock.
    let hash_a3 = mine_one(&ctx, "raw(55)");
    let target = hash_a3.clone();
    let ctx_reorg = ctx_shared(&ctx);
    after_next_height_of_hash_hit(move |_| {
        let _ = replace_tip(&ctx_reorg, &target, "raw(56)");
    });
    let (st, json_body) = rest_text(&ctx, &format!("/rest/block/{hash_a3}.json"), "");
    assert_eq!(st, StatusCode::OK, "{json_body}");
    let v: serde_json::Value = serde_json::from_str(&json_body).unwrap();
    assert_eq!(v["hash"], json!(hash_a3), "{v}");
    assert_eq!(v["confirmations"], json!(-1), "{v}");

    // Stale block lookup after reorg matches Core/getblock in .bin, .hex, and .json.
    let stale_bin = dispatch_rest(&ctx, &format!("/rest/block/{hash_a}.bin"), "", &[]);
    assert_eq!(stale_bin.status, StatusCode::OK);
    let stale_blk: Block = deserialize(&stale_bin.body).unwrap();
    assert_eq!(stale_blk.block_hash().to_string(), hash_a);
    let (st, stale_hex) = rest_text(&ctx, &format!("/rest/block/{hash_a}.hex"), "");
    assert_eq!(st, StatusCode::OK, "{stale_hex}");
    assert_eq!(
        stale_hex.trim(),
        rbitcoin_primitives::hex_encode(&stale_bin.body)
    );
    let (st, missing) = rest_text(&ctx, &format!("/rest/block/{}.bin", "ab".repeat(32)), "");
    assert_eq!(st, StatusCode::NOT_FOUND, "{missing}");

    let _ = std::fs::remove_dir_all(&dir);
}

fn decode_rest_headers_bin(bytes: &[u8]) -> Vec<BlockHeader> {
    let (chunks, rem) = bytes.as_chunks::<80>();
    assert!(rem.is_empty(), "headers bytes len {}", bytes.len());
    chunks
        .iter()
        .map(|chunk| deserialize::<BlockHeader>(chunk).expect("decode 80-byte header"))
        .collect()
}

#[test]
fn rest_headers_pins_start_hash_and_chains_prev_blockhash_across_reorgs() {
    let (ctx, dir, _hub) = ctx_regtest_hub();

    // Case 1: reorg replaces start block right after height_of_hash -> 400 Invalid hash.
    for (idx, ext) in ["bin", "hex", "json"].into_iter().enumerate() {
        let start_a = mine_one(&ctx, &format!("raw({})", 51 + idx * 2));
        let replace_desc = format!("raw({})", 52 + idx * 2);
        let target = start_a.clone();
        let ctx_reorg = ctx_shared(&ctx);
        after_next_height_of_hash_hit(move |_| {
            let _ = replace_tip(&ctx_reorg, &target, &replace_desc);
        });
        let (st, body) = rest_text(&ctx, &format!("/rest/headers/2/{start_a}.{ext}"), "");
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "rest::headers .{ext} must reject moved start hash, not serve replacement: {body}"
        );
        assert!(body.contains("Invalid hash"), "{body}");
    }

    // Case 2: mid-loop reorg switches branch A1->A2 to B1->B2 after reading A1.
    // The reply must stop after A1 and never mix A1 with B2.
    for (idx, ext) in ["bin", "hex", "json"].into_iter().enumerate() {
        let a1 = mine_one(&ctx, &format!("raw({})", 61 + idx * 4));
        let _a2 = mine_one(&ctx, &format!("raw({})", 62 + idx * 4));
        let b1_desc = format!("raw({})", 63 + idx * 4);
        let b2_desc = format!("raw({})", 64 + idx * 4);
        let target = a1.clone();
        before_next_rest_header_continue(move |ctx: &RpcContext| {
            dispatch(ctx, "invalidateblock", vec![json!(target)]).unwrap();
            let _ = mine_one(ctx, &b1_desc);
            let _ = mine_one(ctx, &b2_desc);
        });
        let reply = dispatch_rest(&ctx, &format!("/rest/headers/2/{a1}.{ext}"), "", &[]);
        assert_eq!(
            reply.status,
            StatusCode::OK,
            "mid-loop branch switch .{ext}: {}",
            String::from_utf8_lossy(&reply.body)
        );
        match ext {
            "bin" => {
                let hdrs = decode_rest_headers_bin(&reply.body);
                assert_eq!(hdrs.len(), 1, "must not append B2 onto A1");
                assert_eq!(hdrs[0].block_hash().to_string(), a1);
            }
            "hex" => {
                let text = String::from_utf8(reply.body).unwrap();
                let hdrs =
                    decode_rest_headers_bin(&rbitcoin_primitives::hex_decode(text.trim()).unwrap());
                assert_eq!(hdrs.len(), 1, "must not append B2 onto A1");
                assert_eq!(hdrs[0].block_hash().to_string(), a1);
            }
            "json" => {
                let arr: Vec<serde_json::Value> = serde_json::from_slice(&reply.body).unwrap();
                assert_eq!(arr.len(), 1, "must not append B2 onto A1: {arr:?}");
                assert_eq!(arr[0]["hash"], json!(a1));
            }
            _ => unreachable!(),
        }
    }

    // Stable chain still returns contiguous headers linked by prev_blockhash.
    let tip_h = dispatch(&ctx, "getblockcount", vec![])
        .unwrap()
        .as_u64()
        .unwrap();
    let h_prev = dispatch(&ctx, "getblockhash", vec![json!(tip_h - 1)])
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    let h_tip = dispatch(&ctx, "getblockhash", vec![json!(tip_h)])
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    let bin = dispatch_rest(&ctx, &format!("/rest/headers/2/{h_prev}.bin"), "", &[]);
    assert_eq!(bin.status, StatusCode::OK);
    let hdrs = decode_rest_headers_bin(&bin.body);
    assert_eq!(hdrs.len(), 2);
    assert_eq!(hdrs[0].block_hash().to_string(), h_prev);
    assert_eq!(hdrs[1].block_hash().to_string(), h_tip);
    assert_eq!(hdrs[1].prev_blockhash, hdrs[0].block_hash());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rest_headers_json_does_not_mix_branches_on_reorg_after_collect() {
    let (ctx, dir, _hub) = ctx_regtest_hub();

    // Case 1: partial tail reorg between collect and JSON formatting.
    // A1 stays active while A2 is replaced by B2. The JSON array must not mix
    // A1's active nextblockhash=B2 with A2 in the next element.
    let a1 = mine_one(&ctx, "raw(51)");
    let a2 = mine_one(&ctx, "raw(52)");
    let target = a2.clone();
    before_next_rest_headers_encode(move |ctx: &RpcContext| {
        let _ = replace_tip(ctx, &target, "raw(53)");
    });
    let (st, body) = rest_text(&ctx, &format!("/rest/headers/2/{a1}.json"), "");
    assert_eq!(st, StatusCode::OK, "{body}");
    let arr: Vec<serde_json::Value> = serde_json::from_str(&body).unwrap();
    assert_eq!(arr.len(), 2, "{arr:?}");
    assert_eq!(arr[0]["hash"], json!(a1));
    assert_eq!(arr[1]["hash"], json!(a2));
    assert_eq!(arr[1]["previousblockhash"], json!(a1));
    assert_eq!(
        arr[0]["confirmations"],
        json!(-1),
        "partial tail reorg must mark the whole batch disconnected: {arr:?}"
    );
    assert_eq!(arr[1]["confirmations"], json!(-1), "{arr:?}");
    assert!(
        arr[0].get("nextblockhash").is_none(),
        "A1 must not point nextblockhash at replacement B2 while A2 follows: {arr:?}"
    );
    assert!(arr[1].get("nextblockhash").is_none(), "{arr:?}");

    // Case 2: whole-batch reorg between collect and JSON formatting.
    let c1 = mine_one(&ctx, "raw(54)");
    let c2 = mine_one(&ctx, "raw(55)");
    let c1_expected_cw = dispatch(&ctx, "getblockheader", vec![json!(c1), json!(true)]).unwrap()
        ["chainwork"]
        .clone();
    let c2_expected_cw = dispatch(&ctx, "getblockheader", vec![json!(c2), json!(true)]).unwrap()
        ["chainwork"]
        .clone();
    let target = c1.clone();
    before_next_rest_headers_encode(move |ctx: &RpcContext| {
        dispatch(ctx, "invalidateblock", vec![json!(target)]).unwrap();
        let _ = mine_one(ctx, "raw(56)");
        let _ = mine_one(ctx, "raw(57)");
    });
    let (st, body) = rest_text(&ctx, &format!("/rest/headers/2/{c1}.json"), "");
    assert_eq!(st, StatusCode::OK, "{body}");
    let arr: Vec<serde_json::Value> = serde_json::from_str(&body).unwrap();
    assert_eq!(arr.len(), 2, "{arr:?}");
    assert_eq!(arr[0]["hash"], json!(c1));
    assert_eq!(arr[1]["hash"], json!(c2));
    assert_eq!(arr[1]["previousblockhash"], json!(c1));
    assert_eq!(arr[0]["confirmations"], json!(-1));
    assert_eq!(arr[1]["confirmations"], json!(-1));
    assert!(arr[0].get("nextblockhash").is_none());
    assert!(arr[1].get("nextblockhash").is_none());
    assert_eq!(arr[0]["chainwork"], c1_expected_cw);
    assert_eq!(arr[1]["chainwork"], c2_expected_cw);

    // Case 3: stable batch matches getblockheader(..., true) field-for-field.
    let tip_h = dispatch(&ctx, "getblockcount", vec![])
        .unwrap()
        .as_u64()
        .unwrap();
    let h_prev = dispatch(&ctx, "getblockhash", vec![json!(tip_h - 1)])
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    let h_tip = dispatch(&ctx, "getblockhash", vec![json!(tip_h)])
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    let expected_prev = dispatch(&ctx, "getblockheader", vec![json!(h_prev), json!(true)]).unwrap();
    let expected_tip = dispatch(&ctx, "getblockheader", vec![json!(h_tip), json!(true)]).unwrap();
    let (st, body) = rest_text(&ctx, &format!("/rest/headers/2/{h_prev}.json"), "");
    assert_eq!(st, StatusCode::OK, "{body}");
    let arr: Vec<serde_json::Value> = serde_json::from_str(&body).unwrap();
    assert_eq!(arr, vec![expected_prev, expected_tip]);

    let _ = std::fs::remove_dir_all(&dir);
}
