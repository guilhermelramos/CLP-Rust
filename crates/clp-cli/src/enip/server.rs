//! EtherNet/IP TCP/UDP server with bounded sessions, connections and frames.
use super::{
    map,
    protocol::{
        self, COMMAND_LIST_IDENTITY, COMMAND_LIST_SERVICES, COMMAND_NOP, COMMAND_REGISTER_SESSION,
        COMMAND_SEND_RR_DATA, COMMAND_SEND_UNIT_DATA, COMMAND_UNREGISTER_SESSION,
        ENCAP_STATUS_INSUFFICIENT_MEMORY, ENCAP_STATUS_INVALID_COMMAND,
        ENCAP_STATUS_INVALID_LENGTH, ENCAP_STATUS_INVALID_SESSION, ENCAP_STATUS_MALFORMED,
        ENCAP_STATUS_SUCCESS, ENCAP_STATUS_UNSUPPORTED_PROTOCOL, HEADER_LEN, Header, Limits,
    },
};
use crate::device::Device;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
    time::timeout,
};

const READ_TIMEOUT: Duration = Duration::from_secs(30);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
pub(super) const MAX_UDP_PEERS: usize = 128;
const UDP_PEER_IDLE: Duration = Duration::from_secs(60);

pub(super) struct TokenBucket {
    tokens: f64,
    capacity: f64,
    refill_per_second: f64,
    last: Instant,
}

impl TokenBucket {
    pub(super) fn new(rate_per_second: u32, now: Instant) -> Self {
        let capacity = f64::from(rate_per_second.max(1));
        Self {
            tokens: capacity,
            capacity,
            refill_per_second: capacity,
            last: now,
        }
    }

    fn allow(&mut self) -> bool {
        self.allow_at(Instant::now())
    }

    pub(super) fn allow_at(&mut self, now: Instant) -> bool {
        if now > self.last {
            let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
            self.tokens = (self.tokens + elapsed * self.refill_per_second).min(self.capacity);
            self.last = now;
        }
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

pub(super) struct UdpRateLimiter {
    rate_per_second: u32,
    peers: BTreeMap<IpAddr, TokenBucket>,
}

impl UdpRateLimiter {
    pub(super) fn new(rate_per_second: u32) -> Self {
        Self {
            rate_per_second,
            peers: BTreeMap::new(),
        }
    }

    fn allow(&mut self, peer: IpAddr) -> bool {
        self.allow_at(peer, Instant::now())
    }

    pub(super) fn allow_at(&mut self, peer: IpAddr, now: Instant) -> bool {
        if !self.peers.contains_key(&peer) {
            if self.peers.len() >= MAX_UDP_PEERS {
                self.peers
                    .retain(|_, bucket| now.saturating_duration_since(bucket.last) < UDP_PEER_IDLE);
            }
            if self.peers.len() >= MAX_UDP_PEERS
                && let Some(oldest) = self
                    .peers
                    .iter()
                    .min_by_key(|(_, bucket)| bucket.last)
                    .map(|(ip, _)| *ip)
            {
                self.peers.remove(&oldest);
            }
            self.peers
                .insert(peer, TokenBucket::new(self.rate_per_second, now));
        }
        self.peers
            .get_mut(&peer)
            .is_some_and(|bucket| bucket.allow_at(now))
    }

    #[cfg(test)]
    pub(super) fn tracked_peers(&self) -> usize {
        self.peers.len()
    }
}

fn routed_local_ipv4(peer: SocketAddr) -> Option<Ipv4Addr> {
    // Connecting an unbound UDP socket only selects the outgoing interface;
    // it sends no packet.
    let probe = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    probe.connect(peer).ok()?;
    match probe.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

fn identity_ipv4(bound: Option<SocketAddr>, peer: SocketAddr) -> Ipv4Addr {
    match bound.map(|address| address.ip()) {
        Some(IpAddr::V4(ip)) if !ip.is_unspecified() => ip,
        Some(IpAddr::V4(_)) => routed_local_ipv4(peer).unwrap_or(Ipv4Addr::UNSPECIFIED),
        _ => Ipv4Addr::UNSPECIFIED,
    }
}

#[derive(Default)]
struct SessionTable {
    next: u32,
    active: BTreeSet<u32>,
}

impl SessionTable {
    fn register(&mut self, max: usize) -> Option<u32> {
        if self.active.len() >= max {
            return None;
        }
        let start = self.next;
        loop {
            self.next = self.next.wrapping_add(1);
            if self.next == 0 {
                continue;
            }
            if !self.active.contains(&self.next) {
                self.active.insert(self.next);
                return Some(self.next);
            }
            if self.next == start {
                return None;
            }
        }
    }

    fn release(&mut self, handle: u32) {
        self.active.remove(&handle);
    }

    fn valid(&self, handle: u32) -> bool {
        handle != 0 && self.active.contains(&handle)
    }
}

pub(crate) struct Shared {
    device: Arc<Device>,
    limits: Limits,
    sessions: Mutex<SessionTable>,
    active_connections: AtomicUsize,
}

impl Shared {
    pub(crate) fn new(device: Arc<Device>, limits: Limits) -> Self {
        Self {
            device,
            limits,
            sessions: Mutex::new(SessionTable::default()),
            active_connections: AtomicUsize::new(0),
        }
    }

    fn try_acquire_connection(&self) -> bool {
        self.active_connections
            .try_update(Ordering::AcqRel, Ordering::Acquire, |active| {
                if active < self.limits.max_connections {
                    active.checked_add(1)
                } else {
                    None
                }
            })
            .is_ok()
    }

    fn register_session(&self) -> Option<u32> {
        let mut table = self.sessions.lock().ok()?;
        table.register(self.limits.max_sessions)
    }

    fn release_session(&self, handle: u32) {
        if let Ok(mut table) = self.sessions.lock() {
            table.release(handle);
        }
    }

    fn session_valid(&self, handle: u32) -> bool {
        self.sessions
            .lock()
            .map(|table| table.valid(handle))
            .unwrap_or(false)
    }
}

struct ConnectionGuard(Arc<Shared>);

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.0.active_connections.fetch_sub(1, Ordering::AcqRel);
    }
}

struct FrameOutcome {
    reply: Option<Vec<u8>>,
    close: bool,
}

fn reply(command: u16, session: u32, status: u32, context: &[u8; 8], data: &[u8]) -> FrameOutcome {
    FrameOutcome {
        reply: protocol::encode(command, session, status, context, data),
        close: false,
    }
}

fn error(header: &Header, status: u32) -> FrameOutcome {
    reply(header.command, 0, status, &header.context, &[])
}

fn session_matches(shared: &Shared, own: Option<u32>, requested: u32) -> bool {
    own == Some(requested) && shared.session_valid(requested)
}

fn register_session(
    shared: &Shared,
    header: &Header,
    data: &[u8],
    session: &mut Option<u32>,
) -> FrameOutcome {
    if session.is_some() {
        return error(header, ENCAP_STATUS_INVALID_COMMAND);
    }
    let payload: [u8; 4] = match data.try_into() {
        Ok(payload) => payload,
        Err(_) => return error(header, ENCAP_STATUS_MALFORMED),
    };
    let version = u16::from_le_bytes([payload[0], payload[1]]);
    let flags = u16::from_le_bytes([payload[2], payload[3]]);
    if version != protocol::PROTOCOL_VERSION {
        return error(header, ENCAP_STATUS_UNSUPPORTED_PROTOCOL);
    }
    if flags != 0 {
        return error(header, ENCAP_STATUS_MALFORMED);
    }
    let Some(handle) = shared.register_session() else {
        return error(header, ENCAP_STATUS_INSUFFICIENT_MEMORY);
    };
    *session = Some(handle);
    reply(
        header.command,
        handle,
        ENCAP_STATUS_SUCCESS,
        &header.context,
        &[0x01, 0x00, 0x00, 0x00],
    )
}

fn send_rr_data(
    shared: &Shared,
    header: &Header,
    data: &[u8],
    session: Option<u32>,
) -> FrameOutcome {
    if !session_matches(shared, session, header.session) {
        return error(header, ENCAP_STATUS_INVALID_SESSION);
    }
    let Ok(cip) = protocol::parse_send_rr_data(data) else {
        return error(header, ENCAP_STATUS_MALFORMED);
    };
    let writable = shared.device.writable();
    let Some(cip_reply) = shared
        .device
        .with_sim(|sim| map::handle(sim, writable, cip))
    else {
        return error(header, ENCAP_STATUS_INSUFFICIENT_MEMORY);
    };
    let Some(payload) = protocol::send_rr_data(&cip_reply) else {
        return error(header, ENCAP_STATUS_MALFORMED);
    };
    reply(
        header.command,
        header.session,
        ENCAP_STATUS_SUCCESS,
        &header.context,
        &payload,
    )
}

fn handle_frame(
    shared: &Shared,
    header: &Header,
    data: &[u8],
    session: &mut Option<u32>,
    local: SocketAddr,
) -> FrameOutcome {
    if header.options != 0 {
        return error(header, ENCAP_STATUS_MALFORMED);
    }
    match header.command {
        COMMAND_NOP => FrameOutcome {
            reply: None,
            close: false,
        },
        COMMAND_LIST_SERVICES => reply(
            header.command,
            0,
            ENCAP_STATUS_SUCCESS,
            &header.context,
            &protocol::list_services_data(),
        ),
        COMMAND_LIST_IDENTITY => {
            let ip = match local.ip() {
                IpAddr::V4(ip) => ip,
                IpAddr::V6(_) => Ipv4Addr::UNSPECIFIED,
            };
            reply(
                header.command,
                0,
                ENCAP_STATUS_SUCCESS,
                &header.context,
                &protocol::list_identity_data(ip, local.port()),
            )
        }
        COMMAND_REGISTER_SESSION => register_session(shared, header, data, session),
        COMMAND_UNREGISTER_SESSION => {
            if let Some(active) = *session
                && header.session == active
            {
                shared.release_session(active);
                *session = None;
            }
            FrameOutcome {
                reply: None,
                close: true,
            }
        }
        COMMAND_SEND_RR_DATA => send_rr_data(shared, header, data, *session),
        COMMAND_SEND_UNIT_DATA => {
            if session_matches(shared, *session, header.session) {
                error(header, ENCAP_STATUS_INVALID_COMMAND)
            } else {
                error(header, ENCAP_STATUS_INVALID_SESSION)
            }
        }
        _ => error(header, ENCAP_STATUS_INVALID_COMMAND),
    }
}

async fn handle_connection(mut stream: TcpStream, shared: Arc<Shared>) {
    let local = stream
        .local_addr()
        .unwrap_or_else(|_| SocketAddr::from(([0, 0, 0, 0], protocol::DEFAULT_PORT)));
    let mut session = None;
    let mut limiter = TokenBucket::new(shared.limits.max_requests_per_second, Instant::now());
    let mut header_buf = [0_u8; HEADER_LEN];
    loop {
        let header_read = timeout(READ_TIMEOUT, stream.read_exact(&mut header_buf)).await;
        if !matches!(header_read, Ok(Ok(_))) {
            break;
        }
        let header = Header::parse(&header_buf);
        if !limiter.allow() {
            break;
        }
        if usize::from(header.length) > shared.limits.max_frame_data {
            let Some(reply) = protocol::encode(
                header.command,
                0,
                ENCAP_STATUS_INVALID_LENGTH,
                &header.context,
                &[],
            ) else {
                break;
            };
            let _ = timeout(WRITE_TIMEOUT, stream.write_all(&reply)).await;
            break;
        }
        let mut data = vec![0_u8; usize::from(header.length)];
        if !data.is_empty() {
            let payload_read = timeout(READ_TIMEOUT, stream.read_exact(&mut data)).await;
            if !matches!(payload_read, Ok(Ok(_))) {
                break;
            }
        }
        let outcome = handle_frame(&shared, &header, &data, &mut session, local);
        if let Some(reply) = outcome.reply {
            let written = timeout(WRITE_TIMEOUT, stream.write_all(&reply)).await;
            if !matches!(written, Ok(Ok(()))) {
                break;
            }
        }
        if outcome.close {
            break;
        }
    }
    if let Some(handle) = session {
        shared.release_session(handle);
    }
}

async fn accept_loop(listener: TcpListener, shared: Arc<Shared>) -> io::Result<()> {
    loop {
        let (stream, _) = listener.accept().await?;
        if !shared.try_acquire_connection() {
            drop(stream);
            continue;
        }
        let guard = ConnectionGuard(Arc::clone(&shared));
        let connection_shared = Arc::clone(&shared);
        tokio::spawn(async move {
            let _guard = guard;
            handle_connection(stream, connection_shared).await;
        });
    }
}

async fn udp_loop(socket: UdpSocket, shared: Arc<Shared>) -> io::Result<()> {
    let capacity = HEADER_LEN + shared.limits.max_frame_data.max(1) + 1;
    let mut buf = vec![0_u8; capacity];
    let local = socket.local_addr().ok();
    let mut limiter = UdpRateLimiter::new(shared.limits.max_discovery_per_second);
    loop {
        let (read, peer) = socket.recv_from(&mut buf).await?;
        if !limiter.allow(peer.ip()) {
            continue;
        }
        if read < HEADER_LEN {
            continue;
        }
        let Ok(raw) = <&[u8; HEADER_LEN]>::try_from(&buf[..HEADER_LEN]) else {
            continue;
        };
        let header = Header::parse(raw);
        let len = usize::from(header.length);
        if len > shared.limits.max_frame_data || read != HEADER_LEN + len || header.options != 0 {
            continue;
        }
        let payload = match header.command {
            COMMAND_LIST_SERVICES => protocol::list_services_data(),
            COMMAND_LIST_IDENTITY => {
                let ip = identity_ipv4(local, peer);
                let port = local.map_or(protocol::DEFAULT_PORT, |address| address.port());
                protocol::list_identity_data(ip, port)
            }
            _ => continue,
        };
        let Some(response) = protocol::encode(
            header.command,
            0,
            ENCAP_STATUS_SUCCESS,
            &header.context,
            &payload,
        ) else {
            continue;
        };
        let _ = socket.send_to(&response, peer).await;
    }
}

pub(crate) async fn serve(tcp: TcpListener, udp: UdpSocket, shared: Arc<Shared>) -> io::Result<()> {
    tokio::select! {
        result = accept_loop(tcp, Arc::clone(&shared)) => result,
        result = udp_loop(udp, shared) => result,
    }
}
