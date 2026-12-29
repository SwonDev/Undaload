//! Undaload: connections that give way to the other programs of the computer and to the house.
//!
//! TCP fills the line and then the router's queue, and whoever plays or is in a call waits behind it.
//! macOS has for its own downloads a way of sending and receiving that backs off as soon as the delay
//! grows (LEDBAT, the same idea as uTP's), and gives it to any connection that says its traffic is in
//! the background. Where packets get lost without any queue, as over a poor Wi-Fi, that way hardly
//! moves at all. So each connection uses it only while its own round trips say that there is a queue.
//!
//! And only the ones that mostly send: when receiving from far away that way stops almost dead even
//! with the line free, and Undaload narrows the receive window instead (`undaload-engines/src/linea.rs`).

use std::{
    io,
    pin::Pin,
    sync::atomic::{AtomicBool, Ordering},
    task::{Context, Poll},
    time::{Duration, Instant},
};

use tokio::{io::AsyncWrite, net::tcp::OwnedWriteHalf};

static ON: AtomicBool = AtomicBool::new(false);

/// From now on the TCP connections with peers give way, or stop doing so.
pub fn give_way(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// How often a connection looks at its round trips.
const EVERY: Duration = Duration::from_millis(250);
/// More than this over the shortest round trip is a queue, in milliseconds.
const QUEUE: u32 = 40;
/// Less than this is none. Giving way, the system itself keeps some 30 ms of queue.
const NO_QUEUE: u32 = 18;
/// Looks in a row with a queue before giving way: a lost packet makes one round trip long, not three.
const SUSTAINED: u8 = 3;
/// Looks in a row without a queue before going back to the ordinary way.
const CALM: u8 = 3;

/// When to give way, from the round trips of one connection.
#[derive(Debug, Default)]
pub struct Courtesy {
    shortest: Option<u32>,
    giving_way: bool,
    /// Looks in a row that ask for the opposite of what it does.
    against: u8,
}

impl Courtesy {
    /// Takes the smoothed round trip, in milliseconds. Returns what to change to, if anything.
    pub fn look(&mut self, round_trip: u32) -> Option<bool> {
        if round_trip == 0 {
            // Not measured yet.
            return None;
        }
        let shortest = self.shortest.map_or(round_trip, |s| s.min(round_trip));
        self.shortest = Some(shortest);
        let queue = round_trip - shortest;
        let (against, enough) = if self.giving_way {
            (queue < NO_QUEUE, CALM)
        } else {
            (queue > QUEUE, SUSTAINED)
        };
        self.against = if against { self.against + 1 } else { 0 };
        if self.against < enough {
            return None;
        }
        self.against = 0;
        self.giving_way = !self.giving_way;
        Some(self.giving_way)
    }
}

/// The writing half of a connection with a peer: whatever is sent, data or requests, it looks now and
/// then at whether to give way.
pub(crate) struct Courteous {
    inner: OwnedWriteHalf,
    courtesy: Courtesy,
    looked: Instant,
    /// Bytes sent and received when it looked.
    moved: (u64, u64),
}

impl Courteous {
    pub(crate) fn new(inner: OwnedWriteHalf) -> Self {
        Self {
            inner,
            courtesy: Courtesy::default(),
            looked: Instant::now(),
            moved: (0, 0),
        }
    }

    fn look(&mut self) {
        if self.looked.elapsed() < EVERY {
            return;
        }
        self.looked = Instant::now();
        let stream = self.inner.as_ref();
        let state = system::state(stream);
        let (sent, received) = self.moved;
        self.moved = state.map_or(self.moved, |s| (s.sent, s.received));
        let mostly_receives =
            self.moved.1.saturating_sub(received) > self.moved.0.saturating_sub(sent);
        if !ON.load(Ordering::Relaxed) || mostly_receives {
            if std::mem::replace(&mut self.courtesy.giving_way, false) {
                system::give_way(stream, false);
            }
            return;
        }
        if let Some(change) = state.and_then(|s| self.courtesy.look(s.round_trip)) {
            system::give_way(stream, change);
        }
    }
}

impl AsyncWrite for Courteous {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.look();
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// What the system knows of a connection.
#[derive(Clone, Copy)]
struct State {
    /// The smoothed round trip, in milliseconds.
    round_trip: u32,
    /// Bytes since it was opened.
    sent: u64,
    received: u64,
}

#[cfg(target_os = "macos")]
mod system {
    use std::os::fd::AsRawFd;

    use nix::libc;
    use tokio::net::TcpStream;

    pub(super) fn state(stream: &TcpStream) -> Option<super::State> {
        /// Where `tcpi_srtt`, `tcpi_txbytes` and `tcpi_rxbytes` are in `struct tcp_connection_info` of
        /// `<netinet/tcp.h>`, in 32-bit words.
        const SMOOTHED: usize = 11;
        const SENT: usize = 16;
        const RECEIVED: usize = 22;
        let mut info = [0_u32; RECEIVED + 2];
        let mut len = size_of_val(&info) as libc::socklen_t;
        // SAFETY: the socket is open while `stream` is borrowed, and the system writes at most `len`
        // bytes, which is what `info` has.
        let done = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::IPPROTO_TCP,
                libc::TCP_CONNECTION_INFO,
                (&raw mut info).cast(),
                &raw mut len,
            )
        };
        let long = |at: usize| u64::from(info[at]) | u64::from(info[at + 1]) << 32;
        (done == 0 && len as usize == size_of_val(&info)).then(|| super::State {
            round_trip: info[SMOOTHED],
            sent: long(SENT),
            received: long(RECEIVED),
        })
    }

    /// If the system does not know how, the connection stays an ordinary one.
    pub(super) fn give_way(stream: &TcpStream, on: bool) {
        /// From `bsd/sys/socket_private.h` of XNU, which Apple publishes but leaves out of its SDK. The
        /// public `SO_NET_SERVICE_TYPE` has nothing that always gives way (`set_tcp_stream_priority`).
        const SO_TRAFFIC_CLASS: libc::c_int = 0x1086;
        const SO_TC_BK_SYS: libc::c_int = 100;
        const SO_TC_BE: libc::c_int = 0;
        let class = if on { SO_TC_BK_SYS } else { SO_TC_BE };
        // SAFETY: the socket is open while `stream` is borrowed, and the value is a `c_int` whose size
        // is given.
        unsafe {
            libc::setsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                SO_TRAFFIC_CLASS,
                (&raw const class).cast(),
                size_of::<libc::c_int>() as libc::socklen_t,
            );
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod system {
    use tokio::net::TcpStream;

    pub(super) fn state(_: &TcpStream) -> Option<super::State> {
        None
    }

    pub(super) fn give_way(_: &TcpStream, _: bool) {}
}
