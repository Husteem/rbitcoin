//! TCP listen sockets for every server (P2P, RPC, Electrum, Esplora, health, SV2).

use std::io;
use std::net::{Ipv6Addr, SocketAddr};

use tokio::net::{TcpListener, TcpSocket};

/// `listen(2)` backlog: what `tokio::net::TcpListener::bind` passed.
const BACKLOG: u32 = 128;

/// Whether an IPv6 wildcard TCP listener also covers IPv4 addresses.
pub fn ipv6_wildcard_accepts_ipv4() -> io::Result<bool> {
    let socket = listener_socket(SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)))?;
    Ok(!socket2::SockRef::from(&socket).only_v6()?)
}

/// Whether listeners on `a` and `b` would claim one address and port.
pub fn listeners_overlap(a: SocketAddr, b: SocketAddr) -> io::Result<bool> {
    if a.port() != b.port() {
        return Ok(false);
    }
    let (a, b) = (a.ip().to_canonical(), b.ip().to_canonical());
    if a.is_ipv4() == b.is_ipv4() {
        return Ok(a == b || a.is_unspecified() || b.is_unspecified());
    }
    let v6 = if a.is_ipv6() { a } else { b };
    Ok(v6.is_unspecified() && ipv6_wildcard_accepts_ipv4()?)
}

/// Bind and listen on `addr`. Must run inside a tokio runtime.
pub fn bind_tcp(addr: SocketAddr) -> io::Result<TcpListener> {
    bind_tcp_step(addr).map_err(|(_, e)| e)
}

/// The [`bind_tcp`] call that failed. Core names a failed `bind` apart from
/// the socket, option, and `listen` calls around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListenStep {
    Socket,
    Bind,
    Listen,
}

/// [`bind_tcp`], with the call that failed.
pub fn bind_tcp_step(addr: SocketAddr) -> Result<TcpListener, (ListenStep, io::Error)> {
    let at = |step| move |e| (step, e);
    let socket = listener_socket(addr).map_err(at(ListenStep::Socket))?;
    socket.bind(addr).map_err(at(ListenStep::Bind))?;
    socket.listen(BACKLOG).map_err(at(ListenStep::Listen))
}

/// A port bound now and listened on later. Until [`Self::listen`] a connect is
/// refused, and no outbound connection of this host is given the port.
///
/// On Unix another `SO_REUSEADDR` socket can still bind and listen on it
/// first. [`Self::listen`] then fails.
#[derive(Debug)]
pub struct BoundTcp(TcpSocket);

impl BoundTcp {
    pub fn bind(addr: SocketAddr) -> io::Result<Self> {
        let socket = listener_socket(addr)?;
        socket.bind(addr)?;
        Ok(Self(socket))
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.0.local_addr()
    }

    /// Must run inside a tokio runtime.
    pub fn listen(self) -> io::Result<TcpListener> {
        self.0.listen(BACKLOG)
    }
}

fn listener_socket(addr: SocketAddr) -> io::Result<TcpSocket> {
    let socket = match addr {
        SocketAddr::V4(_) => TcpSocket::new_v4(),
        SocketAddr::V6(_) => TcpSocket::new_v6(),
    }?;
    // Windows SO_REUSEADDR lets another process bind the port and take its
    // connections; claim it outright (Core #36169, #36305).
    #[cfg(windows)]
    set_exclusive_addr_use(&socket)?;
    // Rebind a port still in TIME_WAIT after a restart.
    #[cfg(not(windows))]
    socket.set_reuseaddr(true)?;
    Ok(socket)
}

// WinSock SO_EXCLUSIVEADDRUSE via socket2; the Linux suite never compiles this call.
#[cfg(windows)]
fn set_exclusive_addr_use(socket: &TcpSocket) -> io::Result<()> {
    socket2::SockRef::from(socket).set_exclusive_address(true)
}

/// Descriptors kept back from listeners so the store and RPC can still open
/// files. Above 1280 this is 1024. At or below that it is one eighth of the
/// soft limit, and at least 32, so a 1024 limit does not refuse every accept.
#[cfg(unix)]
pub fn listener_fd_reserve(soft: u64) -> u64 {
    if soft > 1024 + 256 {
        1024
    } else {
        (soft / 8).max(32)
    }
}

/// `true` when one more accepted socket still leaves the listener reserve.
///
/// The new fd is already in the process count. Counting fds needs a
/// descriptor, so a failed count refuses the socket. A failed `getrlimit`,
/// an unlimited soft limit, and every non-unix target fail open.
pub fn listener_fd_room() -> bool {
    #[cfg(unix)]
    {
        fd_room_unix()
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(unix)]
fn fd_room_unix() -> bool {
    let mut rlim = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `rlim` is a local the call writes.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut rlim) } != 0 {
        return true;
    }
    if rlim.rlim_cur == libc::RLIM_INFINITY {
        return true;
    }
    let Some(open) = open_fd_count() else {
        return false;
    };
    let soft = rlim.rlim_cur;
    soft.saturating_sub(open) >= listener_fd_reserve(soft)
}

#[cfg(unix)]
fn open_fd_count() -> Option<u64> {
    let dir = if cfg!(target_os = "linux") {
        "/proc/self/fd"
    } else {
        "/dev/fd"
    };
    let n = std::fs::read_dir(dir).ok()?.count() as u64;
    Some(n.saturating_sub(1))
}
