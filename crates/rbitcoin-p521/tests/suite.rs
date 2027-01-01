//! `bip-schnorr-secp521r1` test vectors through the vendored C library.

use rbitcoin_p521::{
    is_valid_pubkey, parse_typed_seckey, pubkey_from_seckey, sign, verify, P521_PUBKEY_LEN,
    P521_SIG_LEN,
};

fn hex(s: &str) -> Vec<u8> {
    assert!(s.len().is_multiple_of(2), "odd hex: {s}");
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

/// Split a CSV line honoring double-quoted fields (which may contain commas).
fn parse_csv_row(line: &str) -> Vec<&str> {
    let mut cols = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    loop {
        if i < bytes.len() && bytes[i] == b'"' {
            let start = i + 1;
            let end = line[start..].find('"').expect("closing quote") + start;
            cols.push(&line[start..end]);
            i = end + 1;
            if i == bytes.len() {
                break;
            }
            assert_eq!(bytes[i], b',', "expected comma after quote in {line}");
            i += 1;
        } else {
            match line[i..].find(',') {
                Some(rel) => {
                    cols.push(&line[i..i + rel]);
                    i += rel + 1;
                }
                None => {
                    cols.push(&line[i..]);
                    break;
                }
            }
        }
    }
    cols
}

fn schnorr_rows() -> Vec<Vec<&'static str>> {
    include_str!("fixtures/test-vectors.csv")
        .lines()
        .skip(1)
        .map(|line| {
            let cols = parse_csv_row(line);
            assert_eq!(cols.len(), 9, "row: {line}");
            cols
        })
        .collect()
}

#[test]
fn p521_schnorr_vectors_verify_and_sign_as_the_draft_says() {
    let rows = schnorr_rows();
    let mut verified_true = 0;
    let mut verified_false = 0;
    let mut signed_xsha256 = 0;
    let mut rejected_sk = 0;
    for cols in &rows {
        let (idx, sk_hex, pk_hex, cxof, aux_hex, msg_hex, sig_hex, result, comment) = (
            cols[0], cols[1], cols[2], cols[3], cols[4], cols[5], cols[6], cols[7], cols[8],
        );
        match result {
            "TRUE" => {
                let pubkey = hex(pk_hex);
                let msg = hex(msg_hex);
                let sig = hex(sig_hex);
                assert!(verify(&sig, &pubkey, &msg), "verify {idx}: {comment}");
                verified_true += 1;
                if !sk_hex.is_empty() && cxof == "xSHA256" {
                    let typed: [u8; 66] = hex(sk_hex).try_into().expect("66-byte typed sk");
                    let raw = parse_typed_seckey(&typed).expect("valid typed sk");
                    let derived_pk = pubkey_from_seckey(&raw).expect("derive pk");
                    assert_eq!(derived_pk.as_slice(), pubkey.as_slice(), "pk {idx}");
                    let aux_bytes = hex(aux_hex);
                    let aux_arr: [u8; 32];
                    let aux_opt = if aux_bytes.is_empty() {
                        None
                    } else {
                        aux_arr = aux_bytes.try_into().expect("32-byte aux");
                        Some(&aux_arr)
                    };
                    let produced = sign(&raw, &msg, aux_opt).expect("sign");
                    assert_eq!(produced.as_slice(), sig.as_slice(), "sign {idx}: {comment}");
                    signed_xsha256 += 1;
                }
            }
            "FALSE" => {
                let pubkey = hex(pk_hex);
                let msg = hex(msg_hex);
                let sig = hex(sig_hex);
                assert!(!verify(&sig, &pubkey, &msg), "reject {idx}: {comment}");
                verified_false += 1;
            }
            "" => {
                let typed: [u8; 66] = hex(sk_hex).try_into().expect("66-byte typed sk");
                assert!(
                    parse_typed_seckey(&typed).is_none(),
                    "invalid typed sk {idx}: {comment}"
                );
                rejected_sk += 1;
            }
            other => panic!("unexpected verification result {other} at row {idx}"),
        }
    }
    assert_eq!(rows.len(), 103);
    assert_eq!(verified_true, 67);
    assert_eq!(verified_false, 24);
    assert_eq!(signed_xsha256, 22);
    assert_eq!(rejected_sk, 12);
}

#[test]
fn p521_point_vectors_match_the_draft() {
    let mut valid = 0;
    let mut invalid = 0;
    for line in include_str!("fixtures/point-test-vectors.csv")
        .lines()
        .skip(1)
    {
        let cols = parse_csv_row(line);
        assert_eq!(cols.len(), 5, "point row: {line}");
        let encoded = hex(cols[1]);
        let expected = !cols[2].is_empty();
        assert_eq!(
            is_valid_pubkey(&encoded),
            expected,
            "point {}: {}",
            cols[0],
            cols[4]
        );
        if expected {
            valid += 1;
        } else {
            invalid += 1;
        }
    }
    assert_eq!(valid + invalid, 13);
    assert!(valid > 0 && invalid > 0);
}

#[test]
fn p521_verify_refuses_other_sizes() {
    let rows = schnorr_rows();
    let row = &rows[0];
    let (pubkey, msg, sig) = (hex(row[2]), hex(row[5]), hex(row[6]));
    assert_eq!(pubkey.len(), P521_PUBKEY_LEN);
    assert_eq!(sig.len(), P521_SIG_LEN);
    assert!(verify(&sig, &pubkey, &msg));
    let mut long = sig.clone();
    long.push(0);
    assert!(!verify(&long, &pubkey, &msg));
    assert!(!verify(&sig[..P521_SIG_LEN - 1], &pubkey, &msg));
    assert!(!verify(&sig, &pubkey[..P521_PUBKEY_LEN - 1], &msg));
    assert!(!is_valid_pubkey(&pubkey[..P521_PUBKEY_LEN - 1]));
    // libsecp521r1 also parses 67-byte SEC1 compressed and 133-byte
    // uncompressed keys; a P-521 tapscript key is only the 66-byte typed
    // packed66 form. Same point in SEC1 compressed form: 0x02/0x03 for y
    // parity (bit 1 of byte 0), then 66-byte big-endian x (bit 0 of byte 0).
    let mut sec1 = vec![0x02 | ((pubkey[0] >> 1) & 1)];
    sec1.push(pubkey[0] & 1);
    sec1.extend_from_slice(&pubkey[1..]);
    assert_eq!(sec1.len(), P521_PUBKEY_LEN + 1);
    assert!(!verify(&sig, &sec1, &msg));
    assert!(!is_valid_pubkey(&sec1));
}
