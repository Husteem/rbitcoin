//! Neighborhood pins for overlay helpers. Local TCP stubs only.
//! The labeled overlay journeys stay in `tests/overlay.rs`.

use rbitcoin_primitives::Network;
use rbitcoin_test::jsonrpc::{jsonrpc, write_rpc_token};
use rbitcoin_test::overlay::{
    base_node, ephemeral_addr, spawn_node, wait_file, wait_i2p_stream, wait_onion_port,
    wait_p2p_onion, wait_socks_onion,
};
use rbitcoin_test::TestDatadir;
use serde_json::json;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn regtest_p2p_port() -> u64 {
    u64::from(Network::Regtest.default_p2p_port())
}

fn local_rows(rows: &[(&str, u64)]) -> String {
    let rows: Vec<_> = rows
        .iter()
        .map(|(address, port)| json!({"address": address, "port": port}))
        .collect();
    json!({"result": {"localaddresses": rows}, "error": null}).to_string()
}

async fn read_http(sock: &mut TcpStream) {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    loop {
        let n = sock.read(&mut tmp).await.unwrap();
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        let Some(split) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let header = String::from_utf8_lossy(&buf[..split]);
        let len = header
            .lines()
            .find_map(|line| line.strip_prefix("Content-Length: "))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap();
        if buf.len() - (split + 4) >= len {
            break;
        }
    }
}

async fn serve_json(bodies: Vec<String>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let mut n = 0usize;
        loop {
            let (mut sock, _) = listener.accept().await.unwrap();
            read_http(&mut sock).await;
            let body = &bodies[n.min(bodies.len() - 1)];
            n += 1;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            sock.write_all(resp.as_bytes()).await.unwrap();
        }
    });
    addr
}

async fn read_line(sock: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let n = sock.read(&mut byte).await.unwrap();
        if n == 0 || byte[0] == b'\n' {
            break;
        }
        buf.push(byte[0]);
    }
    String::from_utf8(buf).unwrap()
}

/// First greeting is dropped. The next SOCKS5 username/password CONNECT succeeds.
async fn socks_refuse_then_connect(hits: Arc<AtomicUsize>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (mut sock, _) = listener.accept().await.unwrap();
            let n = hits.fetch_add(1, Ordering::SeqCst) + 1;
            tokio::spawn(async move {
                if n == 1 {
                    return;
                }
                let mut greet = [0u8; 3];
                sock.read_exact(&mut greet).await.unwrap();
                sock.write_all(&[5, 0x02]).await.unwrap();
                let mut ulen = [0u8; 2];
                sock.read_exact(&mut ulen).await.unwrap();
                let mut user = vec![0u8; ulen[1] as usize];
                sock.read_exact(&mut user).await.unwrap();
                let mut plen = [0u8; 1];
                sock.read_exact(&mut plen).await.unwrap();
                let mut pass = vec![0u8; plen[0] as usize];
                sock.read_exact(&mut pass).await.unwrap();
                sock.write_all(&[1, 0]).await.unwrap();
                let mut hdr = [0u8; 4];
                sock.read_exact(&mut hdr).await.unwrap();
                let mut dlen = [0u8; 1];
                sock.read_exact(&mut dlen).await.unwrap();
                let mut domain = vec![0u8; dlen[0] as usize + 2];
                sock.read_exact(&mut domain).await.unwrap();
                sock.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0])
                    .await
                    .unwrap();
                let mut hold = [0u8; 1];
                let _ = sock.read(&mut hold).await;
            });
        }
    });
    addr
}

/// Session INVALID_KEY, session OK, stream INVALID_KEY, stream OK.
async fn sam_invalid_key_then_ok(hits: Arc<AtomicUsize>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (mut sock, _) = listener.accept().await.unwrap();
            let n = hits.fetch_add(1, Ordering::SeqCst) + 1;
            tokio::spawn(async move {
                let hello = read_line(&mut sock).await;
                assert!(hello.starts_with("HELLO"), "{hello}");
                sock.write_all(b"HELLO REPLY RESULT=OK VERSION=3.1\n")
                    .await
                    .unwrap();
                let cmd = read_line(&mut sock).await;
                let reply = match n {
                    1 => {
                        assert!(cmd.starts_with("SESSION"), "{cmd}");
                        "SESSION STATUS RESULT=INVALID_KEY\n"
                    }
                    2 => {
                        assert!(cmd.starts_with("SESSION"), "{cmd}");
                        "SESSION STATUS RESULT=OK DESTINATION=abc\n"
                    }
                    3 => {
                        assert!(cmd.starts_with("STREAM"), "{cmd}");
                        "STREAM STATUS RESULT=INVALID_KEY\n"
                    }
                    _ => {
                        assert!(cmd.starts_with("STREAM"), "{cmd}");
                        "STREAM STATUS RESULT=OK\n"
                    }
                };
                sock.write_all(reply.as_bytes()).await.unwrap();
                let mut hold = [0u8; 1];
                let _ = sock.read(&mut hold).await;
            });
        }
    });
    addr
}

#[tokio::test]
async fn wait_p2p_onion_returns_the_regtest_onion_after_a_wrong_port() {
    let port = regtest_p2p_port();
    let addr = serve_json(vec![
        local_rows(&[("a.onion", 1)]),
        local_rows(&[("a.onion", 1), ("b.onion", port)]),
    ])
    .await;
    let (host, got_port) = wait_p2p_onion(addr, Duration::from_secs(3)).await;
    assert_eq!(
        (host.as_str(), u64::from(got_port)),
        ("b.onion", port),
        "regtest onion after the wrong-port row"
    );
}

#[tokio::test]
async fn wait_onion_port_returns_the_host_on_the_requested_port() {
    let port = regtest_p2p_port();
    let addr = serve_json(vec![
        local_rows(&[("1.2.3.4", port)]),
        local_rows(&[("a.onion", 1)]),
        local_rows(&[("a.onion", 1), ("b.onion", port)]),
    ])
    .await;
    let host = wait_onion_port(addr, port as u16, Duration::from_secs(3)).await;
    assert_eq!(host, "b.onion", "onion host on the requested port");
}

#[tokio::test]
async fn wait_socks_onion_connects_after_the_proxy_drops_the_first_greeting() {
    let hits = Arc::new(AtomicUsize::new(0));
    let proxy = socks_refuse_then_connect(Arc::clone(&hits)).await;
    wait_socks_onion(proxy, "example.com", 80, Duration::from_secs(3)).await;
    assert!(
        hits.load(Ordering::SeqCst) >= 2,
        "a dropped greeting is retried before the CONNECT returns"
    );
}

#[tokio::test]
async fn wait_i2p_stream_returns_after_invalid_key_on_session_and_stream() {
    let hits = Arc::new(AtomicUsize::new(0));
    let sam = sam_invalid_key_then_ok(Arc::clone(&hits)).await;
    wait_i2p_stream(sam, "example.b32.i2p", Duration::from_secs(4)).await;
    assert_eq!(
        hits.load(Ordering::SeqCst),
        4,
        "session and stream each fail once, then connect"
    );
}

#[tokio::test]
async fn wait_file_reads_text_written_after_the_empty_check() {
    let dir = TestDatadir::new().unwrap();
    let path = dir.path().join("onion.txt");
    std::fs::write(&path, "").unwrap();
    let later = path.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        std::fs::write(&later, "hello\n").unwrap();
    });
    let got = wait_file(&path, Duration::from_secs(3)).await;
    assert_eq!(got, "hello", "text that arrived after the empty read");
}

#[tokio::test]
async fn spawn_node_returns_after_the_probed_port_opens() {
    let dir = TestDatadir::new().unwrap();
    write_rpc_token(dir.path().as_path());
    let mut cfg = base_node(dir.path().as_path());
    cfg.listen.p2p = rbitcoin_node::P2pListen::Off;
    let rpc_listen = ephemeral_addr();
    cfg.rpc.listen = Some(rpc_listen);
    let probe = ephemeral_addr();
    let accepted = Arc::new(AtomicUsize::new(0));
    let flag = Arc::clone(&accepted);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let listener = TcpListener::bind(probe).await.unwrap();
        let (sock, _) = listener.accept().await.unwrap();
        flag.store(1, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_secs(30)).await;
        drop(sock);
    });
    let proc = spawn_node(cfg, probe).await;
    assert_eq!(
        accepted.load(Ordering::SeqCst),
        1,
        "spawn_node connected after the probed port opened"
    );
    let started = Instant::now();
    loop {
        if TcpStream::connect(rpc_listen).await.is_ok() {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "node rpc did not open"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    jsonrpc(rpc_listen, "stop", json!([])).await;
    drop(proc);
}
