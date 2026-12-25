//! Newline JSON-RPC Electrum client (TCP). Pipelines N requests per write.

use crate::jsonrpc;
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

pub struct ElectrumClient {
    reader: BufReader<tokio::net::tcp::OwnedReadHalf>,
    writer: tokio::net::tcp::OwnedWriteHalf,
    next_id: u64,
    timeout: Duration,
}

impl ElectrumClient {
    pub async fn connect(addr: &str, timeout: Duration) -> Result<Self, String> {
        let stream = tokio::time::timeout(timeout, TcpStream::connect(addr))
            .await
            .map_err(|_| format!("connect timeout {addr}"))?
            .map_err(|e| e.to_string())?;
        stream.set_nodelay(true).map_err(|e| e.to_string())?;
        let (r, w) = stream.into_split();
        let mut c = Self {
            reader: BufReader::new(r),
            writer: w,
            next_id: 1,
            timeout,
        };
        let _ = c
            .call("server.version", json!(["rbitcoin-bench", "1.4"]))
            .await?;
        Ok(c)
    }

    pub async fn call(&mut self, method: &str, params: Value) -> Result<(Value, u64), String> {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let line = jsonrpc::request(id, method, params);
        let t0 = Instant::now();
        self.writer
            .write_all(line.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        self.writer
            .write_all(b"\n")
            .await
            .map_err(|e| e.to_string())?;
        self.writer.flush().await.map_err(|e| e.to_string())?;
        let mut vals = self.read_replies(id, 1).await?;
        let nanos = u64::try_from(t0.elapsed().as_nanos()).unwrap_or(u64::MAX);
        Ok((vals.swap_remove(0), nanos))
    }

    /// The results of the `n` requests with ids from `first`, in id order.
    /// Notifications between the replies are skipped.
    async fn read_replies(&mut self, first: u64, n: usize) -> Result<Vec<Value>, String> {
        let mut vals: Vec<Option<Value>> = vec![None; n];
        let mut left = n;
        // Only a reply moves the deadline. Notifications do not keep a
        // server that never answers alive.
        let mut deadline = Instant::now() + self.timeout;
        while left > 0 {
            let mut line = String::new();
            let read = tokio::time::timeout_at(deadline.into(), self.reader.read_line(&mut line))
                .await
                .map_err(|_| "read timeout".to_string())?
                .map_err(|e| e.to_string())?;
            if read == 0 {
                return Err("connection closed".into());
            }
            let Some((id, val)) = jsonrpc::reply(&line)? else {
                continue;
            };
            let slot = id
                .checked_sub(first)
                .and_then(|i| vals.get_mut(usize::try_from(i).ok()?))
                .ok_or_else(|| format!("reply to unknown request {id}"))?;
            if slot.replace(val).is_some() {
                return Err(format!("second reply to request {id}"));
            }
            left -= 1;
            deadline = Instant::now() + self.timeout;
        }
        Ok(vals.into_iter().flatten().collect())
    }

    /// Write one request per entry in `methods`, then read their replies.
    /// Wall starts before request construction/serialization and ends after
    /// the last response is parsed.
    pub async fn call_batch(
        &mut self,
        methods: &[(&str, Value)],
    ) -> Result<(Vec<Value>, u64), String> {
        if methods.is_empty() {
            return Ok((Vec::new(), 0));
        }
        let t0 = Instant::now();
        let first = self.next_id;
        let mut buf = String::new();
        for (method, params) in methods {
            let id = self.next_id;
            self.next_id = self.next_id.saturating_add(1);
            buf.push_str(&jsonrpc::request(id, method, params.clone()));
            buf.push('\n');
        }
        self.writer
            .write_all(buf.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        self.writer.flush().await.map_err(|e| e.to_string())?;
        let out = self.read_replies(first, methods.len()).await?;
        let nanos = u64::try_from(t0.elapsed().as_nanos()).unwrap_or(u64::MAX);
        Ok((out, nanos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    /// Notifications around the replies, and replies out of order.
    #[tokio::test]
    async fn replies_are_matched_to_requests() {
        const NOTE: &str = r#"{"method":"blockchain.scripthash.subscribe","params":["aa","bb"]}"#;
        let addr = serve_one_line(concat!(
            r#"{"method":"blockchain.headers.subscribe","params":[{"height":9}]}"#,
            "\n",
            r#"{"id":2,"result":"two"}"#
        ))
        .await;
        let mut c = ElectrumClient::connect(&addr, Duration::from_secs(2))
            .await
            .unwrap();
        let (v, _) = c.call("server.banner", json!([])).await.unwrap();
        assert_eq!(v, "two");

        let lines = [
            NOTE,
            r#"{"id":3,"result":"three"}"#,
            NOTE,
            r#"{"id":2,"result":"two"}"#,
        ];
        let addr = serve_one_line(Box::leak(lines.join("\n").into_boxed_str())).await;
        let mut c = ElectrumClient::connect(&addr, Duration::from_secs(2))
            .await
            .unwrap();
        let (vals, _) = c
            .call_batch(&[("a", json!([])), ("b", json!([]))])
            .await
            .unwrap();
        assert_eq!(vals, ["two", "three"]);
        // The server is gone: an error, not an empty reply.
        assert!(c.call("server.ping", json!([])).await.is_err());
    }

    async fn serve_one_line(reply: &'static str) -> String {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            let (r, mut w) = s.into_split();
            let mut br = BufReader::new(r);
            let mut line = String::new();
            let _ = br.read_line(&mut line).await;
            w.write_all(b"{\"id\":1,\"result\":[\"ok\",\"1.4\"]}\n")
                .await
                .unwrap();
            let mut line2 = String::new();
            let _ = br.read_line(&mut line2).await;
            w.write_all(reply.as_bytes()).await.unwrap();
            w.write_all(b"\n").await.unwrap();
        });
        addr
    }

    #[tokio::test]
    async fn call_balance() {
        let addr = serve_one_line(r#"{"id":2,"result":{"confirmed":1,"unconfirmed":0}}"#).await;
        let mut c = ElectrumClient::connect(&addr, Duration::from_secs(2))
            .await
            .unwrap();
        let (v, ns) = c
            .call(
                "blockchain.scripthash.get_balance",
                json!(["ab".repeat(32)]),
            )
            .await
            .unwrap();
        assert_eq!(v["confirmed"], 1);
        assert!(ns > 0);
    }
}
