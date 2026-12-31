//! A listening port stays ours against a `SO_REUSEADDR` socket (Core #36169,
//! #36305).

#[cfg(windows)]
use std::net::SocketAddr;
use std::net::{Ipv4Addr, Ipv6Addr};

use rbitcoin_net::listen::{bind_tcp, listeners_overlap, BoundTcp};
use tokio::net::TcpSocket;

#[tokio::test]
async fn ipv6_wildcard_probe_matches_bound_listener() {
    if TcpSocket::new_v6().is_err() {
        return;
    }
    let listener = bind_tcp((Ipv6Addr::UNSPECIFIED, 0).into()).unwrap();
    let bound_accepts_ipv4 = !socket2::SockRef::from(&listener).only_v6().unwrap();
    assert_eq!(
        rbitcoin_net::listen::ipv6_wildcard_accepts_ipv4().unwrap(),
        bound_accepts_ipv4
    );
}

/// Addresses that one port cannot serve twice, in every spelling.
#[test]
fn listeners_overlap_across_address_families() {
    // Fails on a host without IPv6.
    let Ok(dual) = rbitcoin_net::listen::ipv6_wildcard_accepts_ipv4() else {
        return;
    };
    for (a, b, want) in [
        ("127.0.0.1:1", "127.0.0.1:1", true),
        ("127.0.0.1:1", "127.0.0.1:2", false),
        ("127.0.0.1:1", "127.0.0.2:1", false),
        ("0.0.0.0:1", "127.0.0.1:1", true),
        ("[::ffff:127.0.0.1]:1", "127.0.0.1:1", true),
        ("[::]:1", "[::1]:1", true),
        ("[::]:1", "127.0.0.1:1", dual),
        ("[::]:1", "0.0.0.0:1", dual),
        ("[::1]:1", "127.0.0.1:1", false),
        ("[::1]:1", "0.0.0.0:1", false),
    ] {
        let (a, b) = (a.parse().unwrap(), b.parse().unwrap());
        assert_eq!(listeners_overlap(a, b).unwrap(), want, "{a} {b}");
        assert_eq!(listeners_overlap(b, a).unwrap(), want, "{b} {a}");
    }
}

/// Until it listens, a bound port refuses clients and an ordinary bind.
#[tokio::test]
async fn bound_port_is_held_and_refuses_until_it_listens() {
    let bound = BoundTcp::bind((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
    let addr = bound.local_addr().unwrap();
    let other = TcpSocket::new_v4().unwrap();
    assert!(other.bind(addr).is_err(), "another socket bound {addr}");
    assert!(tokio::net::TcpStream::connect(addr).await.is_err());
    let listener = bound.listen().unwrap();
    assert_eq!(listener.local_addr().unwrap(), addr);
    let (client, served) = tokio::join!(tokio::net::TcpStream::connect(addr), listener.accept());
    client.unwrap();
    served.unwrap();
}

/// Windows only: a default listener there lets a `SO_REUSEADDR` socket from
/// the same user bind a specific address on its wildcard port. BSD allows
/// that bind by design.
#[cfg(windows)]
#[tokio::test]
async fn reuseaddr_specific_bind_cannot_take_a_wildcard_listen_port() {
    let listener = bind_tcp((Ipv4Addr::UNSPECIFIED, 0).into()).expect("bind");
    let port = listener.local_addr().unwrap().port();

    let hijack = TcpSocket::new_v4().unwrap();
    hijack.set_reuseaddr(true).unwrap();
    let target = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    assert!(
        hijack.bind(target).is_err(),
        "a SO_REUSEADDR socket bound {target} while 0.0.0.0:{port} was listening"
    );
}

#[cfg(unix)]
#[test]
fn listener_fd_reserve_keeps_a_floor_and_a_cap() {
    use rbitcoin_net::listen::listener_fd_reserve;
    assert_eq!(listener_fd_reserve(1280), 160);
    assert_eq!(listener_fd_reserve(1281), 1024);
    assert_eq!(listener_fd_reserve(1024), 128);
    assert_eq!(listener_fd_reserve(248), 32);
}

/// `feature_port.py`: another process cannot bind the P2P listen port.
#[tokio::test]
async fn reuseaddr_bind_cannot_take_a_listen_port() {
    let listener = bind_tcp((Ipv4Addr::UNSPECIFIED, 0).into()).expect("bind");
    let target = listener.local_addr().unwrap();

    let hijack = TcpSocket::new_v4().unwrap();
    hijack.set_reuseaddr(true).unwrap();
    assert!(
        hijack.bind(target).is_err(),
        "a SO_REUSEADDR socket bound {target} while it was listening"
    );
}
