//! OPC UA binary TCP server: bounded connections, sessions and services.
//!
//! The server accepts only `SecurityPolicy#None` with anonymous identity,
//! which keeps the didactic scope small and testable without TLS. The
//! transport and session layers enforce hard limits before any service
//! touches the simulation. `Write` exists only when started with `--write`;
//! the other services are read-only, and sessions belong to their connection.

use super::map::{self, AddressSpace, Reference};
use super::protocol::{
    self, ANONYMOUS_IDENTITY_TOKEN, CHUNK_FINAL, DecodeError, Limits, MESSAGE_HEADER_LEN, MSG_ACK,
    MSG_CLO, MSG_ERR, MSG_HEL, MSG_MSG, MSG_OPN, NAMESPACE_INDEX, NodeId, REQUEST_TYPE_ISSUE,
    REQUEST_TYPE_RENEW, Reader, SECURITY_MODE_NONE, SECURITY_POLICY_NONE,
    SERVICE_ACTIVATE_SESSION_REQUEST, SERVICE_ACTIVATE_SESSION_RESPONSE,
    SERVICE_BROWSE_NEXT_REQUEST, SERVICE_BROWSE_NEXT_RESPONSE, SERVICE_BROWSE_REQUEST,
    SERVICE_BROWSE_RESPONSE, SERVICE_CLOSE_SECURE_CHANNEL_REQUEST, SERVICE_CLOSE_SESSION_REQUEST,
    SERVICE_CLOSE_SESSION_RESPONSE, SERVICE_CREATE_MONITORED_ITEMS_REQUEST,
    SERVICE_CREATE_MONITORED_ITEMS_RESPONSE, SERVICE_CREATE_SESSION_REQUEST,
    SERVICE_CREATE_SESSION_RESPONSE, SERVICE_CREATE_SUBSCRIPTION_REQUEST,
    SERVICE_CREATE_SUBSCRIPTION_RESPONSE, SERVICE_DELETE_MONITORED_ITEMS_REQUEST,
    SERVICE_DELETE_MONITORED_ITEMS_RESPONSE, SERVICE_DELETE_SUBSCRIPTIONS_REQUEST,
    SERVICE_DELETE_SUBSCRIPTIONS_RESPONSE, SERVICE_FAULT, SERVICE_GET_ENDPOINTS_REQUEST,
    SERVICE_GET_ENDPOINTS_RESPONSE, SERVICE_MODIFY_MONITORED_ITEMS_REQUEST,
    SERVICE_MODIFY_MONITORED_ITEMS_RESPONSE, SERVICE_MODIFY_SUBSCRIPTION_REQUEST,
    SERVICE_MODIFY_SUBSCRIPTION_RESPONSE, SERVICE_OPEN_SECURE_CHANNEL_REQUEST,
    SERVICE_OPEN_SECURE_CHANNEL_RESPONSE, SERVICE_PUBLISH_REQUEST, SERVICE_PUBLISH_RESPONSE,
    SERVICE_READ_REQUEST, SERVICE_READ_RESPONSE, SERVICE_REPUBLISH_REQUEST,
    SERVICE_REPUBLISH_RESPONSE, SERVICE_SET_MONITORING_MODE_REQUEST,
    SERVICE_SET_MONITORING_MODE_RESPONSE, SERVICE_SET_PUBLISHING_MODE_REQUEST,
    SERVICE_SET_PUBLISHING_MODE_RESPONSE, SERVICE_WRITE_REQUEST, SERVICE_WRITE_RESPONSE,
    STATUS_BAD_CONTINUATION_POINT_INVALID, STATUS_BAD_DEADBAND_FILTER_INVALID,
    STATUS_BAD_DECODING_ERROR, STATUS_BAD_IDENTITY_TOKEN_INVALID, STATUS_BAD_INTERNAL_ERROR,
    STATUS_BAD_MESSAGE_NOT_AVAILABLE, STATUS_BAD_MONITORED_ITEM_FILTER_INVALID,
    STATUS_BAD_MONITORED_ITEM_FILTER_UNSUPPORTED, STATUS_BAD_MONITORED_ITEM_ID_INVALID,
    STATUS_BAD_MONITORING_MODE_INVALID, STATUS_BAD_NO_CONTINUATION_POINTS,
    STATUS_BAD_NO_SUBSCRIPTION, STATUS_BAD_NOTHING_TO_DO, STATUS_BAD_PROTOCOL_VERSION_UNSUPPORTED,
    STATUS_BAD_REQUEST_HEADER_INVALID, STATUS_BAD_RESPONSE_TOO_LARGE,
    STATUS_BAD_SECURE_CHANNEL_TOKEN_UNKNOWN, STATUS_BAD_SECURITY_MODE_REJECTED,
    STATUS_BAD_SECURITY_POLICY_REJECTED, STATUS_BAD_SERVICE_UNSUPPORTED,
    STATUS_BAD_SESSION_ID_INVALID, STATUS_BAD_SESSION_NOT_ACTIVATED,
    STATUS_BAD_SUBSCRIPTION_ID_INVALID, STATUS_BAD_TCP_ENDPOINT_URL_INVALID,
    STATUS_BAD_TCP_MESSAGE_TOO_LARGE, STATUS_BAD_TCP_MESSAGE_TYPE_INVALID,
    STATUS_BAD_TCP_NOT_ENOUGH_RESOURCES, STATUS_BAD_TCP_SECURE_CHANNEL_UNKNOWN,
    STATUS_BAD_TIMESTAMPS_TO_RETURN_INVALID, STATUS_BAD_TOO_MANY_MONITORED_ITEMS,
    STATUS_BAD_TOO_MANY_OPERATIONS, STATUS_BAD_TOO_MANY_PUBLISH_REQUESTS,
    STATUS_BAD_TOO_MANY_SESSIONS, STATUS_BAD_TOO_MANY_SUBSCRIPTIONS, STATUS_GOOD,
    TRANSPORT_PROFILE_URI, UA_EPOCH_1970, USER_TOKEN_POLICY_ID, Variant, Writer, datetime_from_ms,
    response_header, service_fault_body,
};
use crate::device::Device;
use clp_scenario::Simulation;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

const READ_TIMEOUT: Duration = Duration::from_secs(30);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const APP_URI_MAX: usize = 4096;
const MAX_DRAIN: usize = 64 * 1024;
/// Channel id, token id, sequence number and request id of a `MSG` frame.
const SECURE_MESSAGE_HEADER_LEN: usize = 16;
/// Virtual milliseconds between two checks of pending Publish requests.
const PUBLISH_POLL_INTERVAL: Duration = Duration::from_millis(5);
const MONITORING_MODE_SAMPLING: u32 = 1;
const MONITORING_MODE_REPORTING: u32 = 2;
const TRIGGER_STATUS: u32 = 0;
const TRIGGER_STATUS_VALUE: u32 = 1;
const TRIGGER_STATUS_VALUE_TIMESTAMP: u32 = 2;

type ServiceResult<T> = Result<T, ServiceError>;

#[derive(Debug, Clone, Copy)]
struct ServiceError(u32);

impl From<DecodeError> for ServiceError {
    fn from(_: DecodeError) -> Self {
        Self(STATUS_BAD_DECODING_ERROR)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    AwaitHel,
    AwaitOpn,
    Open,
}

struct Continuation {
    references: Vec<Reference>,
    max: usize,
    result_mask: u32,
}

struct PendingPublish {
    request_id: u32,
    request_handle: u32,
}

#[derive(Clone, PartialEq)]
struct Sample {
    result: Result<Variant, u32>,
    sampled_ms: u64,
}

struct MonitoredItem {
    client_handle: u32,
    node: NodeId,
    timestamps: u32,
    mode: u32,
    trigger: u32,
    sampling_interval_ms: u64,
    next_sample_ms: u64,
    last_sample: Option<Sample>,
}

struct PendingChange {
    client_handle: u32,
    result: Result<Variant, u32>,
    sampled_ms: u64,
    timestamps: u32,
}

#[derive(Clone)]
struct ChangeNotification {
    item_id: u32,
    client_handle: u32,
    result: Result<Variant, u32>,
    sampled_ms: u64,
    timestamps: u32,
}

#[derive(Clone)]
struct NotificationMessage {
    publish_time_ms: u64,
    changes: Vec<ChangeNotification>,
}

#[derive(Clone)]
struct SentNotification {
    sequence_number: u32,
    publish_time_ms: u64,
    changes: Vec<ChangeNotification>,
}

struct Subscription {
    publishing_interval_ms: u64,
    max_keep_alive_count: u32,
    max_notifications_per_publish: usize,
    publishing_enabled: bool,
    next_sequence_number: u32,
    keep_alive_counter: u32,
    keep_alive_due: bool,
    next_publish_ms: u64,
    monitored_items: BTreeMap<u32, MonitoredItem>,
    next_monitored_item_id: u32,
    pending_changes: BTreeMap<u32, PendingChange>,
    pending_messages: VecDeque<NotificationMessage>,
    retransmission: VecDeque<SentNotification>,
}

struct Session {
    active: bool,
    owner: u64,
    continuations: BTreeMap<Vec<u8>, Continuation>,
    next_continuation: u32,
    subscriptions: BTreeMap<u32, Subscription>,
    next_subscription: u32,
    monitored_items: usize,
    pending_publishes: VecDeque<PendingPublish>,
}

/// State shared by every connection of one OPC UA server instance.
pub(crate) struct Shared {
    device: Arc<Device>,
    space: AddressSpace,
    endpoint_url: String,
    limits: Limits,
    sessions: Mutex<BTreeMap<NodeId, Session>>,
    next_session: AtomicU32,
    next_channel: AtomicU32,
    next_connection: AtomicU64,
    active_connections: AtomicUsize,
}

impl Shared {
    pub(crate) fn new(
        device: Arc<Device>,
        space: AddressSpace,
        limits: Limits,
        endpoint_url: String,
    ) -> Self {
        Self {
            device,
            space,
            endpoint_url,
            limits,
            sessions: Mutex::new(BTreeMap::new()),
            next_session: AtomicU32::new(0),
            next_channel: AtomicU32::new(0),
            next_connection: AtomicU64::new(0),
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

    fn sessions(&self) -> Result<MutexGuard<'_, BTreeMap<NodeId, Session>>, ServiceError> {
        self.sessions
            .lock()
            .map_err(|_| ServiceError(STATUS_BAD_INTERNAL_ERROR))
    }

    fn clean_connection_sessions(&self, owner: u64) {
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.retain(|_, session| session.owner != owner);
        }
    }
}

struct ConnectionGuard(Arc<Shared>);

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.0.active_connections.fetch_sub(1, Ordering::AcqRel);
    }
}

struct TokenBucket {
    tokens: f64,
    capacity: f64,
    refill_per_second: f64,
    last: Instant,
}

impl TokenBucket {
    fn new(rate_per_second: u32, now: Instant) -> Self {
        let capacity = f64::from(rate_per_second.max(1));
        Self {
            tokens: capacity,
            capacity,
            refill_per_second: capacity,
            last: now,
        }
    }

    fn allow_at(&mut self, now: Instant) -> bool {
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

    fn allow(&mut self) -> bool {
        self.allow_at(Instant::now())
    }
}

fn next_nonzero(counter: &AtomicU32) -> u32 {
    loop {
        let value = counter.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        if value != 0 {
            return value;
        }
    }
}

enum ConnError {
    Io,
    Protocol(u32, &'static str),
}

impl From<DecodeError> for ConnError {
    fn from(_: DecodeError) -> Self {
        Self::Protocol(STATUS_BAD_DECODING_ERROR, "mensagem OPC UA inválida")
    }
}

struct Frame {
    kind: [u8; 3],
    chunk: u8,
    payload: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FrameAction {
    Continue,
    Close,
}

struct PendingResponse {
    request_id: u32,
    request_handle: u32,
    body: Vec<u8>,
}

struct Connection {
    stream: TcpStream,
    shared: Arc<Shared>,
    id: u64,
    phase: Phase,
    channel_id: u32,
    token_id: u32,
    sequence: u32,
    limiter: TokenBucket,
    read_buffer: Vec<u8>,
    publish_pending: bool,
}

impl Connection {
    fn new(stream: TcpStream, shared: Arc<Shared>, id: u64) -> Self {
        let limiter = TokenBucket::new(shared.limits.max_requests_per_second, Instant::now());
        Self {
            stream,
            shared,
            id,
            phase: Phase::AwaitHel,
            channel_id: 0,
            token_id: 0,
            sequence: 0,
            limiter,
            read_buffer: Vec::new(),
            publish_pending: false,
        }
    }

    fn next_sequence(&mut self) -> u32 {
        let next = self.sequence.wrapping_add(1);
        if next == 0 {
            self.sequence = 1;
            1
        } else {
            self.sequence = next;
            next
        }
    }

    async fn read_exact(&mut self, buffer: &mut [u8]) -> Result<(), ConnError> {
        match timeout(READ_TIMEOUT, self.stream.read_exact(buffer)).await {
            Ok(Ok(_)) => Ok(()),
            _ => Err(ConnError::Io),
        }
    }

    async fn send_chunk(
        &mut self,
        kind: [u8; 3],
        chunk: u8,
        payload: &[u8],
    ) -> Result<(), ConnError> {
        let frame = protocol::encode_chunk(kind, chunk, payload).ok_or(ConnError::Io)?;
        match timeout(WRITE_TIMEOUT, self.stream.write_all(&frame)).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(ConnError::Io),
        }
    }

    async fn send_err(&mut self, status: u32, reason: &str) -> Result<(), ConnError> {
        let mut writer = Writer::new();
        writer.u32(status);
        writer.string(reason);
        self.send_chunk(MSG_ERR, CHUNK_FINAL, writer.as_slice())
            .await
    }

    async fn send_msg(&mut self, request_id: u32, body: &[u8]) -> Result<(), ConnError> {
        let mut out = Writer::new();
        out.u32(self.channel_id);
        out.u32(self.token_id);
        out.u32(self.next_sequence());
        out.u32(request_id);
        out.raw(body);
        self.send_chunk(MSG_MSG, CHUNK_FINAL, out.as_slice()).await
    }

    /// Removes one complete chunk from the read buffer, reading any remaining
    /// bytes of an oversized chunk only to let the ERR frame end cleanly.
    async fn take_frame(&mut self) -> Result<Option<Frame>, ConnError> {
        if self.read_buffer.len() < MESSAGE_HEADER_LEN {
            return Ok(None);
        }
        let raw = &self.read_buffer[..MESSAGE_HEADER_LEN];
        let kind = [raw[0], raw[1], raw[2]];
        let chunk = raw[3];
        let size = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
        if size < MESSAGE_HEADER_LEN {
            return Err(ConnError::Protocol(
                STATUS_BAD_TCP_MESSAGE_TOO_LARGE,
                "mensagem UA-TCP inválida",
            ));
        }
        let payload_len = size - MESSAGE_HEADER_LEN;
        if payload_len > self.shared.limits.max_message_size {
            if payload_len <= MAX_DRAIN {
                let buffered = self.read_buffer.len().min(size);
                let missing = size - buffered;
                if missing > 0 {
                    let mut sink = vec![0_u8; missing];
                    let _ = self.read_exact(&mut sink).await;
                }
            }
            self.read_buffer.clear();
            return Err(ConnError::Protocol(
                STATUS_BAD_TCP_MESSAGE_TOO_LARGE,
                "mensagem grande demais",
            ));
        }
        if self.read_buffer.len() < size {
            return Ok(None);
        }
        let payload = self.read_buffer[MESSAGE_HEADER_LEN..size].to_vec();
        self.read_buffer.drain(..size);
        Ok(Some(Frame {
            kind,
            chunk,
            payload,
        }))
    }

    async fn process_frame(&mut self, frame: Frame) -> Result<FrameAction, ConnError> {
        if !self.limiter.allow() {
            return Err(ConnError::Protocol(
                STATUS_BAD_TCP_NOT_ENOUGH_RESOURCES,
                "limite de requisições",
            ));
        }
        if frame.chunk != CHUNK_FINAL {
            return Err(ConnError::Protocol(
                STATUS_BAD_TCP_MESSAGE_TYPE_INVALID,
                "chunks múltiplos não são suportados",
            ));
        }
        match frame.kind {
            MSG_HEL => self.handle_hel(&frame.payload).await?,
            MSG_OPN => self.handle_opn(&frame.payload).await?,
            MSG_MSG => self.handle_msg(&frame.payload).await?,
            MSG_CLO => {
                let _ = self.handle_clo(&frame.payload);
                return Ok(FrameAction::Close);
            }
            MSG_ERR => return Ok(FrameAction::Close),
            _ => {
                return Err(ConnError::Protocol(
                    STATUS_BAD_TCP_MESSAGE_TYPE_INVALID,
                    "tipo de mensagem desconhecido",
                ));
            }
        }
        Ok(FrameAction::Continue)
    }

    async fn drain_publishes(&mut self) -> Result<(), ConnError> {
        let (responses, pending) =
            poll_publishes(&self.shared, self.id).map_err(|_| ConnError::Io)?;
        self.publish_pending = pending;
        for response in responses {
            let body = if SECURE_MESSAGE_HEADER_LEN + response.body.len()
                > self.shared.limits.max_message_size
            {
                service_fault_body(response.request_handle, STATUS_BAD_RESPONSE_TOO_LARGE)
            } else {
                response.body
            };
            self.send_msg(response.request_id, &body).await?;
        }
        Ok(())
    }

    async fn run(mut self) {
        let mut chunk = [0_u8; 4096];
        let mut partial_since: Option<Instant> = None;
        'outer: loop {
            loop {
                let frame = match self.take_frame().await {
                    Ok(Some(frame)) => frame,
                    Ok(None) => break,
                    Err(ConnError::Io) => break 'outer,
                    Err(ConnError::Protocol(status, reason)) => {
                        let _ = self.send_err(status, reason).await;
                        break 'outer;
                    }
                };
                partial_since = None;
                match self.process_frame(frame).await {
                    Ok(FrameAction::Continue) => {}
                    Ok(FrameAction::Close) => break 'outer,
                    Err(ConnError::Io) => break 'outer,
                    Err(ConnError::Protocol(status, reason)) => {
                        let _ = self.send_err(status, reason).await;
                        break 'outer;
                    }
                }
                if self.drain_publishes().await.is_err() {
                    break 'outer;
                }
            }
            if self.read_buffer.is_empty() {
                partial_since = None;
            } else if partial_since.is_none() {
                partial_since = Some(Instant::now());
            }
            let wait = if self.publish_pending {
                match partial_since {
                    Some(since) => {
                        let remaining = READ_TIMEOUT.saturating_sub(since.elapsed());
                        if remaining.is_zero() {
                            break;
                        }
                        PUBLISH_POLL_INTERVAL.min(remaining)
                    }
                    None => PUBLISH_POLL_INTERVAL,
                }
            } else {
                match partial_since {
                    Some(since) => {
                        let remaining = READ_TIMEOUT.saturating_sub(since.elapsed());
                        if remaining.is_zero() {
                            break;
                        }
                        remaining
                    }
                    None => READ_TIMEOUT,
                }
            };
            tokio::select! {
                result = self.stream.read(&mut chunk) => {
                    match result {
                        Ok(0) => break,
                        Ok(n) => self.read_buffer.extend_from_slice(&chunk[..n]),
                        Err(_) => break,
                    }
                }
                _ = tokio::time::sleep(wait) => {
                    if self.publish_pending {
                        if self.drain_publishes().await.is_err() {
                            break;
                        }
                    } else if partial_since.is_none() {
                        break;
                    }
                }
            }
        }
        self.shared.clean_connection_sessions(self.id);
    }

    async fn handle_hel(&mut self, payload: &[u8]) -> Result<(), ConnError> {
        if self.phase != Phase::AwaitHel {
            return Err(ConnError::Protocol(
                STATUS_BAD_TCP_MESSAGE_TYPE_INVALID,
                "HEL fora de ordem",
            ));
        }
        let mut reader = Reader::new(payload);
        let version = reader.u32()?;
        let receive_buffer = reader.u32()?;
        let send_buffer = reader.u32()?;
        let _max_message = reader.u32()?;
        let _max_chunks = reader.u32()?;
        let endpoint = reader.string()?;
        reader.finish()?;
        if version != 0 {
            return Err(ConnError::Protocol(
                STATUS_BAD_PROTOCOL_VERSION_UNSUPPORTED,
                "versão do protocolo UA-TCP não suportada",
            ));
        }
        if receive_buffer < 8192 || send_buffer < 8192 {
            return Err(ConnError::Protocol(
                STATUS_BAD_TCP_NOT_ENOUGH_RESOURCES,
                "buffers UA-TCP pequenos demais",
            ));
        }
        if endpoint.len() > APP_URI_MAX {
            return Err(ConnError::Protocol(
                STATUS_BAD_TCP_ENDPOINT_URL_INVALID,
                "endpoint longo demais",
            ));
        }
        let server_buffer = u32::try_from(self.shared.limits.max_message_size).unwrap_or(u32::MAX);
        let mut writer = Writer::new();
        writer.u32(0);
        writer.u32(server_buffer);
        writer.u32(server_buffer);
        writer.u32(server_buffer);
        writer.u32(0);
        self.send_chunk(MSG_ACK, CHUNK_FINAL, writer.as_slice())
            .await?;
        self.phase = Phase::AwaitOpn;
        Ok(())
    }

    async fn handle_opn(&mut self, payload: &[u8]) -> Result<(), ConnError> {
        if self.phase == Phase::AwaitHel {
            return Err(ConnError::Protocol(
                STATUS_BAD_TCP_MESSAGE_TYPE_INVALID,
                "OPN antes do HEL",
            ));
        }
        let mut reader = Reader::new(payload);
        let channel_id = reader.u32()?;
        let policy = reader.string()?;
        let _sender_certificate = reader.byte_string_opt()?;
        let _receiver_thumbprint = reader.byte_string_opt()?;
        let _sequence = reader.u32()?;
        let request_id = reader.u32()?;
        let service = reader.node_id()?;
        if policy != SECURITY_POLICY_NONE {
            return Err(ConnError::Protocol(
                STATUS_BAD_SECURITY_POLICY_REJECTED,
                "política de segurança não suportada",
            ));
        }
        if service.namespace_zero() != Some(SERVICE_OPEN_SECURE_CHANNEL_REQUEST) {
            return Err(ConnError::Protocol(
                STATUS_BAD_TCP_MESSAGE_TYPE_INVALID,
                "esperado OpenSecureChannelRequest",
            ));
        }
        let header = parse_request_header(&mut reader)?;
        let _client_protocol = reader.u32()?;
        let request_type = reader.u32()?;
        let security_mode = reader.u32()?;
        let _client_nonce = reader.byte_string_opt()?;
        let requested_lifetime = reader.u32()?;
        reader.finish()?;
        if security_mode != SECURITY_MODE_NONE {
            return Err(ConnError::Protocol(
                STATUS_BAD_SECURITY_MODE_REJECTED,
                "modo de segurança não suportado",
            ));
        }
        if self.phase == Phase::Open {
            if request_type != REQUEST_TYPE_RENEW || channel_id != self.channel_id {
                return Err(ConnError::Protocol(
                    STATUS_BAD_TCP_SECURE_CHANNEL_UNKNOWN,
                    "canal seguro desconhecido",
                ));
            }
            let next = self.token_id.wrapping_add(1);
            self.token_id = if next == 0 { 1 } else { next };
        } else {
            if request_type != REQUEST_TYPE_ISSUE || channel_id != 0 {
                return Err(ConnError::Protocol(
                    STATUS_BAD_TCP_SECURE_CHANNEL_UNKNOWN,
                    "canal seguro desconhecido",
                ));
            }
            self.channel_id = next_nonzero(&self.shared.next_channel);
            self.token_id = 1;
            self.phase = Phase::Open;
        }
        let revised_lifetime = if requested_lifetime == 0 {
            3_600_000
        } else {
            requested_lifetime.clamp(1_000, 3_600_000)
        };
        let mut body = Writer::new();
        body.node_id(&NodeId::numeric(0, SERVICE_OPEN_SECURE_CHANNEL_RESPONSE));
        response_header(&mut body, header.request_handle, STATUS_GOOD);
        body.u32(0);
        body.u32(self.channel_id);
        body.u32(self.token_id);
        body.i64(UA_EPOCH_1970);
        body.u32(revised_lifetime);
        body.byte_string(&[]);
        let mut out = Writer::new();
        out.u32(self.channel_id);
        out.string(SECURITY_POLICY_NONE);
        out.null_byte_string();
        out.null_byte_string();
        out.u32(self.next_sequence());
        out.u32(request_id);
        out.raw(body.as_slice());
        self.send_chunk(MSG_OPN, CHUNK_FINAL, out.as_slice()).await
    }

    fn handle_clo(&mut self, payload: &[u8]) -> Result<(), ConnError> {
        let mut reader = Reader::new(payload);
        let channel_id = reader.u32()?;
        let token_id = reader.u32()?;
        let _sequence = reader.u32()?;
        let _request_id = reader.u32()?;
        if self.phase == Phase::Open && channel_id == self.channel_id && token_id == self.token_id {
            let service = reader.node_id()?;
            if service.namespace_zero() == Some(SERVICE_CLOSE_SECURE_CHANNEL_REQUEST) {
                let _header = parse_request_header(&mut reader)?;
            }
        }
        Ok(())
    }

    async fn handle_msg(&mut self, payload: &[u8]) -> Result<(), ConnError> {
        if self.phase != Phase::Open {
            return Err(ConnError::Protocol(
                STATUS_BAD_TCP_SECURE_CHANNEL_UNKNOWN,
                "canal seguro não aberto",
            ));
        }
        let mut reader = Reader::new(payload);
        let channel_id = reader.u32()?;
        let token_id = reader.u32()?;
        let _sequence = reader.u32()?;
        let request_id = reader.u32()?;
        if channel_id != self.channel_id {
            return Err(ConnError::Protocol(
                STATUS_BAD_TCP_SECURE_CHANNEL_UNKNOWN,
                "canal seguro desconhecido",
            ));
        }
        if token_id != self.token_id {
            return Err(ConnError::Protocol(
                STATUS_BAD_SECURE_CHANNEL_TOKEN_UNKNOWN,
                "token do canal seguro desconhecido",
            ));
        }
        let service = reader.node_id()?;
        let service_id = service.namespace_zero().ok_or(ConnError::Protocol(
            STATUS_BAD_SERVICE_UNSUPPORTED,
            "serviço desconhecido",
        ))?;
        let Ok(header) = parse_request_header(&mut reader) else {
            let body = service_fault_body(0, STATUS_BAD_REQUEST_HEADER_INVALID);
            return self.send_msg(request_id, &body).await;
        };
        if service_id == SERVICE_PUBLISH_REQUEST {
            // A Publish request waits in the session until a notification or
            // keep-alive is due; it must never block the device scan or the
            // connection loop, which keeps reading requests and polling.
            if let Err(ServiceError(status)) =
                register_publish(&self.shared, self.id, request_id, &header, &mut reader)
            {
                let body = service_fault_body(header.request_handle, status);
                self.send_msg(request_id, &body).await?;
            }
            return Ok(());
        }
        let (_, mut body) = match dispatch(&self.shared, self.id, service_id, &header, &mut reader)
        {
            Ok(reply) => reply,
            Err(ServiceError(status)) => (
                SERVICE_FAULT,
                service_fault_body(header.request_handle, status),
            ),
        };
        // Responses travel in a single final chunk and share the message limit
        // advertised to clients; an oversized reply becomes a ServiceFault.
        if SECURE_MESSAGE_HEADER_LEN + body.len() > self.shared.limits.max_message_size {
            body = service_fault_body(header.request_handle, STATUS_BAD_RESPONSE_TOO_LARGE);
        }
        self.send_msg(request_id, &body).await
    }
}

pub(crate) async fn serve(listener: TcpListener, shared: Arc<Shared>) -> io::Result<()> {
    loop {
        let (stream, _) = listener.accept().await?;
        if !shared.try_acquire_connection() {
            drop(stream);
            continue;
        }
        let _guard = ConnectionGuard(Arc::clone(&shared));
        let id = shared.next_connection.fetch_add(1, Ordering::Relaxed);
        let connection_shared = Arc::clone(&shared);
        tokio::spawn(async move {
            let _guard = _guard;
            let _ = stream.set_nodelay(true);
            let connection = Connection::new(stream, connection_shared, id);
            connection.run().await;
        });
    }
}

struct RequestHeader {
    auth_token: NodeId,
    request_handle: u32,
}

fn parse_request_header(reader: &mut Reader<'_>) -> Result<RequestHeader, DecodeError> {
    let auth_token = reader.node_id()?;
    let _timestamp = reader.i64()?;
    let request_handle = reader.u32()?;
    let _return_diagnostics = reader.u32()?;
    let _audit_entry = reader.string_opt()?;
    let _timeout_hint = reader.u32()?;
    let _additional = reader.extension_object()?;
    Ok(RequestHeader {
        auth_token,
        request_handle,
    })
}

fn dispatch(
    shared: &Shared,
    owner: u64,
    service_id: u32,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    match service_id {
        SERVICE_GET_ENDPOINTS_REQUEST => handle_get_endpoints(shared, header, reader),
        SERVICE_CREATE_SESSION_REQUEST => handle_create_session(shared, owner, header, reader),
        SERVICE_CLOSE_SESSION_REQUEST => handle_close_session(shared, owner, header, reader),
        SERVICE_ACTIVATE_SESSION_REQUEST => with_session(
            shared,
            owner,
            &header.auth_token,
            false,
            |shared, session| handle_activate_session(shared, session, header, reader),
        ),
        SERVICE_BROWSE_REQUEST => with_session(
            shared,
            owner,
            &header.auth_token,
            true,
            |shared, session| handle_browse(shared, session, header, reader),
        ),
        SERVICE_BROWSE_NEXT_REQUEST => with_session(
            shared,
            owner,
            &header.auth_token,
            true,
            |shared, session| handle_browse_next(shared, session, header, reader),
        ),
        SERVICE_CREATE_SUBSCRIPTION_REQUEST => with_session(
            shared,
            owner,
            &header.auth_token,
            true,
            |shared, session| handle_create_subscription(shared, session, header, reader),
        ),
        SERVICE_SET_PUBLISHING_MODE_REQUEST => with_session(
            shared,
            owner,
            &header.auth_token,
            true,
            |_shared, session| handle_set_publishing_mode(session, header, reader),
        ),
        SERVICE_DELETE_SUBSCRIPTIONS_REQUEST => with_session(
            shared,
            owner,
            &header.auth_token,
            true,
            |_shared, session| handle_delete_subscriptions(session, header, reader),
        ),
        SERVICE_CREATE_MONITORED_ITEMS_REQUEST => with_session(
            shared,
            owner,
            &header.auth_token,
            true,
            |shared, session| handle_create_monitored_items(shared, session, header, reader),
        ),
        SERVICE_DELETE_MONITORED_ITEMS_REQUEST => with_session(
            shared,
            owner,
            &header.auth_token,
            true,
            |_shared, session| handle_delete_monitored_items(session, header, reader),
        ),
        SERVICE_MODIFY_SUBSCRIPTION_REQUEST => with_session(
            shared,
            owner,
            &header.auth_token,
            true,
            |shared, session| handle_modify_subscription(shared, session, header, reader),
        ),
        SERVICE_MODIFY_MONITORED_ITEMS_REQUEST => with_session(
            shared,
            owner,
            &header.auth_token,
            true,
            |shared, session| handle_modify_monitored_items(shared, session, header, reader),
        ),
        SERVICE_SET_MONITORING_MODE_REQUEST => with_session(
            shared,
            owner,
            &header.auth_token,
            true,
            |_shared, session| handle_set_monitoring_mode(session, header, reader),
        ),
        SERVICE_REPUBLISH_REQUEST => with_session(
            shared,
            owner,
            &header.auth_token,
            true,
            |_shared, session| handle_republish(session, header, reader),
        ),
        SERVICE_READ_REQUEST => with_session(
            shared,
            owner,
            &header.auth_token,
            true,
            |shared, _session| handle_read(shared, header, reader),
        ),
        // Without `--write` the Write service is not offered at all, so a
        // read-only server keeps answering BadServiceUnsupported.
        SERVICE_WRITE_REQUEST if shared.device.writable() => with_session(
            shared,
            owner,
            &header.auth_token,
            true,
            |shared, _session| handle_write(shared, header, reader),
        ),
        _ => Err(ServiceError(STATUS_BAD_SERVICE_UNSUPPORTED)),
    }
}

fn with_session<T>(
    shared: &Shared,
    owner: u64,
    token: &NodeId,
    require_active: bool,
    handler: impl FnOnce(&Shared, &mut Session) -> ServiceResult<T>,
) -> ServiceResult<T> {
    let mut sessions = shared.sessions()?;
    let session = sessions
        .get_mut(token)
        .filter(|session| session.owner == owner)
        .ok_or(ServiceError(STATUS_BAD_SESSION_ID_INVALID))?;
    if require_active && !session.active {
        return Err(ServiceError(STATUS_BAD_SESSION_NOT_ACTIVATED));
    }
    handler(shared, session)
}

fn response_writer(response_id: u32, request_handle: u32, status: u32) -> Writer {
    let mut writer = Writer::new();
    writer.node_id(&NodeId::numeric(0, response_id));
    response_header(&mut writer, request_handle, status);
    writer
}

fn write_application_description(writer: &mut Writer, endpoint_url: &str) {
    writer.string(protocol::APPLICATION_URI);
    writer.string(protocol::PRODUCT_URI);
    writer.localized_text(protocol::APPLICATION_NAME);
    writer.u32(protocol::APPLICATION_TYPE_SERVER);
    writer.opt_string(None);
    writer.opt_string(None);
    writer.i32(1);
    writer.string(endpoint_url);
}

fn write_endpoint_description(writer: &mut Writer, endpoint_url: &str) {
    writer.string(endpoint_url);
    write_application_description(writer, endpoint_url);
    writer.null_byte_string();
    writer.u32(SECURITY_MODE_NONE);
    writer.string(SECURITY_POLICY_NONE);
    writer.i32(1);
    writer.string(USER_TOKEN_POLICY_ID);
    writer.u32(protocol::USER_TOKEN_TYPE_ANONYMOUS);
    writer.opt_string(None);
    writer.opt_string(None);
    writer.opt_string(None);
    writer.string(TRANSPORT_PROFILE_URI);
    writer.u8(0);
}

fn skip_string_array(reader: &mut Reader<'_>) -> Result<(), DecodeError> {
    let count = reader.count()?;
    for _ in 0..count {
        let _ = reader.string_opt()?;
    }
    Ok(())
}

fn skip_signature_data(reader: &mut Reader<'_>) -> Result<(), DecodeError> {
    let _algorithm = reader.string_opt()?;
    reader.skip_byte_string()?;
    Ok(())
}

fn skip_application_description(reader: &mut Reader<'_>) -> Result<(), DecodeError> {
    let _application_uri = reader.string_opt()?;
    let _product_uri = reader.string_opt()?;
    reader.skip_localized_text()?;
    let _application_type = reader.u32()?;
    let _gateway_uri = reader.string_opt()?;
    let _discovery_profile_uri = reader.string_opt()?;
    skip_string_array(reader)?;
    Ok(())
}

fn handle_get_endpoints(
    shared: &Shared,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    let requested_url = reader.string_opt()?;
    skip_string_array(reader)?;
    skip_string_array(reader)?;
    reader.finish()?;
    let endpoint_url = requested_url
        .as_deref()
        .filter(|url| !url.is_empty())
        .unwrap_or(&shared.endpoint_url);
    let mut writer = response_writer(
        SERVICE_GET_ENDPOINTS_RESPONSE,
        header.request_handle,
        STATUS_GOOD,
    );
    writer.i32(1);
    write_endpoint_description(&mut writer, endpoint_url);
    Ok((SERVICE_GET_ENDPOINTS_RESPONSE, writer.into_bytes()))
}

fn handle_create_session(
    shared: &Shared,
    owner: u64,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    if !header.auth_token.is_null() {
        return Err(ServiceError(STATUS_BAD_SESSION_ID_INVALID));
    }
    skip_application_description(reader)?;
    let _server_uri = reader.string_opt()?;
    let endpoint_url = reader.string_opt()?;
    let _session_name = reader.string_opt()?;
    let _client_nonce = reader.byte_string_opt()?;
    let _client_certificate = reader.byte_string_opt()?;
    let requested_timeout = reader.f64()?;
    let _max_response_message_size = reader.u32()?;
    reader.finish()?;
    let revised_timeout = if requested_timeout.is_finite() && requested_timeout > 0.0 {
        requested_timeout.clamp(1_000.0, 3_600_000.0)
    } else {
        60_000.0
    };
    let mut sessions = shared.sessions()?;
    if sessions.len() >= shared.limits.max_sessions {
        return Err(ServiceError(STATUS_BAD_TOO_MANY_SESSIONS));
    }
    let id = next_nonzero(&shared.next_session);
    let token = NodeId::string(NAMESPACE_INDEX, format!("token-{id}"));
    sessions.insert(
        token.clone(),
        Session {
            active: false,
            owner,
            continuations: BTreeMap::new(),
            next_continuation: 0,
            subscriptions: BTreeMap::new(),
            next_subscription: 0,
            monitored_items: 0,
            pending_publishes: VecDeque::new(),
        },
    );
    drop(sessions);
    let endpoint = endpoint_url
        .as_deref()
        .filter(|url| !url.is_empty())
        .unwrap_or(&shared.endpoint_url);
    let mut writer = response_writer(
        SERVICE_CREATE_SESSION_RESPONSE,
        header.request_handle,
        STATUS_GOOD,
    );
    writer.node_id(&NodeId::string(NAMESPACE_INDEX, format!("session-{id}")));
    writer.node_id(&token);
    writer.f64(revised_timeout);
    writer.byte_string(&[]);
    writer.null_byte_string();
    writer.i32(1);
    write_endpoint_description(&mut writer, endpoint);
    writer.i32(0);
    writer.opt_string(None);
    writer.null_byte_string();
    writer.u32(u32::try_from(shared.limits.max_message_size).unwrap_or(u32::MAX));
    Ok((SERVICE_CREATE_SESSION_RESPONSE, writer.into_bytes()))
}

fn handle_activate_session(
    _shared: &Shared,
    session: &mut Session,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    skip_signature_data(reader)?;
    let certificates = reader.count()?;
    for _ in 0..certificates {
        skip_signature_data(reader)?;
    }
    skip_string_array(reader)?;
    let (token_type, token_body) = reader.extension_object()?;
    skip_signature_data(reader)?;
    reader.finish()?;
    if token_type.namespace_zero() != Some(ANONYMOUS_IDENTITY_TOKEN) {
        return Err(ServiceError(STATUS_BAD_IDENTITY_TOKEN_INVALID));
    }
    let Some(token_body) = token_body.as_deref() else {
        return Err(ServiceError(STATUS_BAD_IDENTITY_TOKEN_INVALID));
    };
    let mut body = Reader::new(token_body);
    let policy = body.string_opt()?;
    body.finish()?;
    if !matches!(
        policy.as_deref(),
        None | Some("") | Some(USER_TOKEN_POLICY_ID)
    ) {
        return Err(ServiceError(STATUS_BAD_IDENTITY_TOKEN_INVALID));
    }
    session.active = true;
    let mut writer = response_writer(
        SERVICE_ACTIVATE_SESSION_RESPONSE,
        header.request_handle,
        STATUS_GOOD,
    );
    writer.byte_string(&[]);
    writer.i32(0);
    writer.i32(0);
    Ok((SERVICE_ACTIVATE_SESSION_RESPONSE, writer.into_bytes()))
}

fn handle_close_session(
    shared: &Shared,
    owner: u64,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    let _delete_subscriptions = reader.bool()?;
    reader.finish()?;
    let mut sessions = shared.sessions()?;
    if !sessions
        .get(&header.auth_token)
        .is_some_and(|session| session.owner == owner)
    {
        return Err(ServiceError(STATUS_BAD_SESSION_ID_INVALID));
    }
    sessions.remove(&header.auth_token);
    drop(sessions);
    let writer = response_writer(
        SERVICE_CLOSE_SESSION_RESPONSE,
        header.request_handle,
        STATUS_GOOD,
    );
    Ok((SERVICE_CLOSE_SESSION_RESPONSE, writer.into_bytes()))
}

struct BrowseOutcome {
    status: u32,
    continuation: Option<Vec<u8>>,
    references: Vec<Reference>,
    result_mask: u32,
}

impl BrowseOutcome {
    fn failed(status: u32, result_mask: u32) -> Self {
        Self {
            status,
            continuation: None,
            references: Vec::new(),
            result_mask,
        }
    }
}

fn next_continuation_key(session: &mut Session) -> Vec<u8> {
    let next = session.next_continuation.wrapping_add(1);
    session.next_continuation = next;
    format!("cp-{next}").into_bytes()
}

fn allocate_continuation(
    session: &mut Session,
    pending: &mut Vec<(Vec<u8>, Continuation)>,
    references: Vec<Reference>,
    max: usize,
    result_mask: u32,
) -> Vec<u8> {
    let key = next_continuation_key(session);
    pending.push((
        key.clone(),
        Continuation {
            references,
            max,
            result_mask,
        },
    ));
    key
}

/// Commits the continuation points of one request only when the whole request
/// fits the per-session cap, so a refused Browse leaves no orphan points.
fn commit_continuations(
    session: &mut Session,
    pending: Vec<(Vec<u8>, Continuation)>,
) -> ServiceResult<()> {
    if session.continuations.len() + pending.len() > protocol::MAX_CONTINUATIONS_PER_SESSION {
        return Err(ServiceError(STATUS_BAD_NO_CONTINUATION_POINTS));
    }
    session.continuations.extend(pending);
    Ok(())
}

fn handle_browse(
    shared: &Shared,
    session: &mut Session,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    let _view = reader.node_id()?;
    let _view_timestamp = reader.i64()?;
    let _view_version = reader.u32()?;
    let requested_max = reader.u32()?;
    let count = reader.count()?;
    if count == 0 {
        return Err(ServiceError(STATUS_BAD_NOTHING_TO_DO));
    }
    if count > protocol::MAX_OPERATIONS {
        return Err(ServiceError(STATUS_BAD_TOO_MANY_OPERATIONS));
    }
    let max_references = if requested_max == 0 {
        protocol::MAX_BROWSE_REFERENCES
    } else {
        usize::try_from(requested_max)
            .unwrap_or(usize::MAX)
            .clamp(1, protocol::MAX_BROWSE_REFERENCES)
    };
    let mut outcomes = Vec::with_capacity(count);
    let mut pending = Vec::new();
    for _ in 0..count {
        let node = reader.node_id()?;
        let direction = reader.u32()?;
        let reference_type = reader.node_id()?;
        let include_subtypes = reader.bool()?;
        let node_class_mask = reader.u32()?;
        let result_mask = reader.u32()?;
        match map::browse(
            &shared.space,
            &node,
            direction,
            &reference_type,
            include_subtypes,
            node_class_mask,
        ) {
            Ok(references) => {
                if references.len() > max_references {
                    let first = references
                        .iter()
                        .take(max_references)
                        .cloned()
                        .collect::<Vec<_>>();
                    let rest = references
                        .into_iter()
                        .skip(max_references)
                        .collect::<Vec<_>>();
                    let key = allocate_continuation(
                        session,
                        &mut pending,
                        rest,
                        max_references,
                        result_mask,
                    );
                    outcomes.push(BrowseOutcome {
                        status: STATUS_GOOD,
                        continuation: Some(key),
                        references: first,
                        result_mask,
                    });
                } else {
                    outcomes.push(BrowseOutcome {
                        status: STATUS_GOOD,
                        continuation: None,
                        references,
                        result_mask,
                    });
                }
            }
            Err(status) => outcomes.push(BrowseOutcome::failed(status, result_mask)),
        }
    }
    reader.finish()?;
    let mut writer = response_writer(SERVICE_BROWSE_RESPONSE, header.request_handle, STATUS_GOOD);
    write_browse_results(&mut writer, &outcomes);
    let body = writer.into_bytes();
    if SECURE_MESSAGE_HEADER_LEN + body.len() > shared.limits.max_message_size {
        return Err(ServiceError(STATUS_BAD_RESPONSE_TOO_LARGE));
    }
    commit_continuations(session, pending)?;
    Ok((SERVICE_BROWSE_RESPONSE, body))
}

fn handle_browse_next(
    shared: &Shared,
    session: &mut Session,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    let release = reader.bool()?;
    let count = reader.count()?;
    if count == 0 {
        return Err(ServiceError(STATUS_BAD_NOTHING_TO_DO));
    }
    if count > protocol::MAX_OPERATIONS {
        return Err(ServiceError(STATUS_BAD_TOO_MANY_OPERATIONS));
    }
    let mut points = Vec::with_capacity(count);
    for _ in 0..count {
        let point = reader.byte_string_opt()?;
        points.push(point.map(<[u8]>::to_vec));
    }
    reader.finish()?;
    let mut outcomes = Vec::with_capacity(count);
    let mut pending = Vec::new();
    // Points are only consumed or released when the whole response fits, so a
    // BrowseNext refused with BadResponseTooLarge can be retried unchanged.
    let mut consumed: BTreeSet<Vec<u8>> = BTreeSet::new();
    for point in points {
        let Some(key) = point else {
            outcomes.push(BrowseOutcome::failed(
                STATUS_BAD_CONTINUATION_POINT_INVALID,
                63,
            ));
            continue;
        };
        if consumed.contains(&key) || !session.continuations.contains_key(&key) {
            outcomes.push(BrowseOutcome::failed(
                STATUS_BAD_CONTINUATION_POINT_INVALID,
                63,
            ));
            continue;
        }
        consumed.insert(key.clone());
        if release {
            outcomes.push(BrowseOutcome {
                status: STATUS_GOOD,
                continuation: None,
                references: Vec::new(),
                result_mask: 63,
            });
            continue;
        }
        let (references, max, result_mask) = {
            let continuation = &session.continuations[&key];
            (
                continuation.references.clone(),
                continuation.max,
                continuation.result_mask,
            )
        };
        if references.len() > max {
            let first = references.iter().take(max).cloned().collect::<Vec<_>>();
            let rest = references.into_iter().skip(max).collect::<Vec<_>>();
            let next_key = allocate_continuation(session, &mut pending, rest, max, result_mask);
            outcomes.push(BrowseOutcome {
                status: STATUS_GOOD,
                continuation: Some(next_key),
                references: first,
                result_mask,
            });
        } else {
            outcomes.push(BrowseOutcome {
                status: STATUS_GOOD,
                continuation: None,
                references,
                result_mask,
            });
        }
    }
    let mut writer = response_writer(
        SERVICE_BROWSE_NEXT_RESPONSE,
        header.request_handle,
        STATUS_GOOD,
    );
    write_browse_results(&mut writer, &outcomes);
    let body = writer.into_bytes();
    if SECURE_MESSAGE_HEADER_LEN + body.len() > shared.limits.max_message_size {
        return Err(ServiceError(STATUS_BAD_RESPONSE_TOO_LARGE));
    }
    let remaining = session.continuations.len() - consumed.len();
    if remaining + pending.len() > protocol::MAX_CONTINUATIONS_PER_SESSION {
        return Err(ServiceError(STATUS_BAD_NO_CONTINUATION_POINTS));
    }
    for key in consumed {
        session.continuations.remove(&key);
    }
    session.continuations.extend(pending);
    Ok((SERVICE_BROWSE_NEXT_RESPONSE, body))
}

fn write_browse_results(writer: &mut Writer, outcomes: &[BrowseOutcome]) {
    writer.i32(i32::try_from(outcomes.len()).unwrap_or(i32::MAX));
    for outcome in outcomes {
        writer.u32(outcome.status);
        match &outcome.continuation {
            Some(key) => writer.byte_string(key),
            None => writer.null_byte_string(),
        }
        writer.i32(i32::try_from(outcome.references.len()).unwrap_or(i32::MAX));
        for reference in &outcome.references {
            write_reference(writer, reference, outcome.result_mask);
        }
    }
    writer.i32(0);
}

fn write_reference(writer: &mut Writer, reference: &Reference, result_mask: u32) {
    if result_mask & 0x01 != 0 {
        writer.node_id(&NodeId::numeric(0, u32::from(reference.reference_type)));
    } else {
        writer.node_id(&NodeId::TwoByte(0));
    }
    writer.bool(result_mask & 0x02 != 0 && reference.is_forward);
    if result_mask & 0x04 != 0 {
        writer.expanded_node_id(&reference.target);
    } else {
        writer.expanded_node_id(&NodeId::TwoByte(0));
    }
    if result_mask & 0x08 != 0 {
        writer.qualified_name(reference.browse_namespace, &reference.browse_name);
    } else {
        writer.qualified_name(0, "");
    }
    if result_mask & 0x10 != 0 {
        writer.localized_text(&reference.display_name);
    } else {
        writer.empty_localized_text();
    }
    writer.u32(reference.node_class);
    if result_mask & 0x20 != 0 {
        writer.expanded_node_id(&reference.type_definition);
    } else {
        writer.expanded_node_id(&NodeId::TwoByte(0));
    }
}

fn handle_read(
    shared: &Shared,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    let _max_age = reader.f64()?;
    let timestamps = reader.u32()?;
    if timestamps > 3 {
        return Err(ServiceError(STATUS_BAD_TIMESTAMPS_TO_RETURN_INVALID));
    }
    let count = reader.count()?;
    if count == 0 {
        return Err(ServiceError(STATUS_BAD_NOTHING_TO_DO));
    }
    if count > protocol::MAX_OPERATIONS {
        return Err(ServiceError(STATUS_BAD_TOO_MANY_OPERATIONS));
    }
    let mut items = Vec::with_capacity(count);
    for _ in 0..count {
        let node = reader.node_id()?;
        let attribute = reader.u32()?;
        let index_range = reader.string()?;
        let (_encoding_namespace, encoding_name) = reader.qualified_name()?;
        items.push((node, attribute, index_range, encoding_name));
    }
    reader.finish()?;
    let mut writer = response_writer(SERVICE_READ_RESPONSE, header.request_handle, STATUS_GOOD);
    writer.i32(i32::try_from(items.len()).unwrap_or(i32::MAX));
    {
        let sim = shared
            .device
            .sim
            .lock()
            .map_err(|_| ServiceError(STATUS_BAD_INTERNAL_ERROR))?;
        let now = datetime_from_ms(sim.now_ms);
        for (node, attribute, index_range, encoding_name) in &items {
            let result = map::read_attribute(
                &sim,
                &shared.space,
                node,
                *attribute,
                index_range,
                encoding_name,
            );
            write_data_value(&mut writer, result, timestamps, now);
        }
    }
    writer.i32(0);
    Ok((SERVICE_READ_RESPONSE, writer.into_bytes()))
}

fn handle_write(
    shared: &Shared,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    let count = reader.count()?;
    if count == 0 {
        return Err(ServiceError(STATUS_BAD_NOTHING_TO_DO));
    }
    if count > protocol::MAX_OPERATIONS {
        return Err(ServiceError(STATUS_BAD_TOO_MANY_OPERATIONS));
    }
    let mut items = Vec::with_capacity(count);
    for _ in 0..count {
        let node = reader.node_id()?;
        let attribute = reader.u32()?;
        let index_range = reader.string()?;
        let value = reader.write_data_value()?;
        items.push((node, attribute, index_range, value));
    }
    // Decode the whole request before touching the simulation: a truncated or
    // malformed WriteValue fails the service with BadDecodingError and leaves
    // every node untouched. Per-item refusals do not discard valid siblings.
    reader.finish()?;
    let mut results = Vec::with_capacity(items.len());
    {
        let mut sim = shared
            .device
            .sim
            .lock()
            .map_err(|_| ServiceError(STATUS_BAD_INTERNAL_ERROR))?;
        for (node, attribute, index_range, value) in items {
            let status = match map::write_attribute(
                &mut sim,
                &shared.space,
                &node,
                attribute,
                &index_range,
                value,
            ) {
                Ok(()) => STATUS_GOOD,
                Err(status) => status,
            };
            results.push(status);
        }
    }
    let mut writer = response_writer(SERVICE_WRITE_RESPONSE, header.request_handle, STATUS_GOOD);
    writer.i32(i32::try_from(results.len()).unwrap_or(i32::MAX));
    for status in results {
        writer.u32(status);
    }
    writer.i32(0);
    Ok((SERVICE_WRITE_RESPONSE, writer.into_bytes()))
}

fn write_data_value(writer: &mut Writer, result: Result<Variant, u32>, timestamps: u32, now: i64) {
    match result {
        Ok(value) => {
            let source = timestamps == 0 || timestamps == 2;
            let server = timestamps == 1 || timestamps == 2;
            let mut mask = 0x01 | 0x02;
            if source {
                mask |= 0x04;
            }
            if server {
                mask |= 0x08;
            }
            writer.u8(mask);
            writer.variant(&value);
            writer.u32(STATUS_GOOD);
            if source {
                writer.i64(now);
            }
            if server {
                writer.i64(now);
            }
        }
        Err(status) => {
            writer.u8(0x02);
            writer.u32(status);
        }
    }
}

fn next_positive(value: u32) -> u32 {
    let next = value.wrapping_add(1);
    if next == 0 { 1 } else { next }
}

fn revise_interval(requested: f64, min_ms: u64, max_ms: u64) -> u64 {
    if !requested.is_finite() || requested <= 0.0 {
        return min_ms;
    }
    let rounded = requested.round();
    if rounded <= min_ms as f64 {
        min_ms
    } else if rounded >= max_ms as f64 {
        max_ms
    } else {
        rounded as u64
    }
}

fn revise_sampling_interval(requested: f64, publishing_ms: u64) -> u64 {
    if requested.is_finite() && requested < 0.0 {
        return publishing_ms.clamp(
            protocol::MIN_SAMPLING_INTERVAL_MS,
            protocol::MAX_SAMPLING_INTERVAL_MS,
        );
    }
    revise_interval(
        requested,
        protocol::MIN_SAMPLING_INTERVAL_MS,
        protocol::MAX_SAMPLING_INTERVAL_MS,
    )
}

fn revise_keep_alive(requested: u32) -> u32 {
    if requested == 0 {
        1
    } else {
        requested.min(protocol::MAX_KEEP_ALIVE_COUNT)
    }
}

fn revise_lifetime(requested: u32, keep_alive: u32) -> u32 {
    let minimum = keep_alive.saturating_mul(3);
    requested.clamp(minimum, protocol::MAX_LIFETIME_COUNT.max(minimum))
}

struct MonitoringParameters {
    client_handle: u32,
    sampling_interval: f64,
    filter_type: NodeId,
    filter_body: Option<Vec<u8>>,
}

fn read_monitoring_parameters(
    reader: &mut Reader<'_>,
) -> Result<MonitoringParameters, DecodeError> {
    let client_handle = reader.u32()?;
    let sampling_interval = reader.f64()?;
    let (filter_type, filter_body) = reader.extension_object()?;
    let _queue_size = reader.u32()?;
    let _discard_oldest = reader.bool()?;
    Ok(MonitoringParameters {
        client_handle,
        sampling_interval,
        filter_type,
        filter_body,
    })
}

fn decode_data_change_filter(filter_type: &NodeId, filter_body: Option<&[u8]>) -> Result<u32, u32> {
    if filter_type.is_null() {
        return Ok(TRIGGER_STATUS_VALUE);
    }
    if filter_type.namespace_zero() != Some(protocol::DATA_CHANGE_FILTER_ENCODING_BINARY) {
        return Err(STATUS_BAD_MONITORED_ITEM_FILTER_UNSUPPORTED);
    }
    let Some(body) = filter_body else {
        return Err(STATUS_BAD_MONITORED_ITEM_FILTER_INVALID);
    };
    let mut reader = Reader::new(body);
    let trigger = reader
        .u32()
        .map_err(|_| STATUS_BAD_MONITORED_ITEM_FILTER_INVALID)?;
    let deadband_type = reader
        .u32()
        .map_err(|_| STATUS_BAD_MONITORED_ITEM_FILTER_INVALID)?;
    let deadband_value = reader
        .f64()
        .map_err(|_| STATUS_BAD_MONITORED_ITEM_FILTER_INVALID)?;
    reader
        .finish()
        .map_err(|_| STATUS_BAD_MONITORED_ITEM_FILTER_INVALID)?;
    if trigger > TRIGGER_STATUS_VALUE_TIMESTAMP || !deadband_value.is_finite() {
        return Err(STATUS_BAD_MONITORED_ITEM_FILTER_INVALID);
    }
    if deadband_type != 0 {
        return Err(STATUS_BAD_DEADBAND_FILTER_INVALID);
    }
    Ok(trigger)
}

fn handle_create_subscription(
    shared: &Shared,
    session: &mut Session,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    let requested_interval = reader.f64()?;
    let requested_lifetime = reader.u32()?;
    let requested_keep_alive = reader.u32()?;
    let max_notifications = reader.u32()?;
    let publishing_enabled = reader.bool()?;
    let _priority = reader.u8()?;
    reader.finish()?;
    if session.subscriptions.len() >= protocol::MAX_SUBSCRIPTIONS_PER_SESSION {
        return Err(ServiceError(STATUS_BAD_TOO_MANY_SUBSCRIPTIONS));
    }
    let publishing_interval_ms = revise_interval(
        requested_interval,
        protocol::MIN_PUBLISHING_INTERVAL_MS,
        protocol::MAX_PUBLISHING_INTERVAL_MS,
    );
    let max_keep_alive_count = revise_keep_alive(requested_keep_alive);
    let lifetime_count = revise_lifetime(requested_lifetime, max_keep_alive_count);
    let now_ms = {
        let sim = shared
            .device
            .sim
            .lock()
            .map_err(|_| ServiceError(STATUS_BAD_INTERNAL_ERROR))?;
        sim.now_ms
    };
    let id = {
        let mut id = next_positive(session.next_subscription);
        while session.subscriptions.contains_key(&id) {
            id = next_positive(id);
        }
        session.next_subscription = id;
        id
    };
    session.subscriptions.insert(
        id,
        Subscription {
            publishing_interval_ms,
            max_keep_alive_count,
            max_notifications_per_publish: usize::try_from(max_notifications).unwrap_or(usize::MAX),
            publishing_enabled,
            next_sequence_number: 1,
            keep_alive_counter: 0,
            keep_alive_due: false,
            next_publish_ms: now_ms.saturating_add(publishing_interval_ms),
            monitored_items: BTreeMap::new(),
            next_monitored_item_id: 0,
            pending_changes: BTreeMap::new(),
            pending_messages: VecDeque::new(),
            retransmission: VecDeque::new(),
        },
    );
    let mut writer = response_writer(
        SERVICE_CREATE_SUBSCRIPTION_RESPONSE,
        header.request_handle,
        STATUS_GOOD,
    );
    writer.u32(id);
    writer.f64(publishing_interval_ms as f64);
    writer.u32(lifetime_count);
    writer.u32(max_keep_alive_count);
    Ok((SERVICE_CREATE_SUBSCRIPTION_RESPONSE, writer.into_bytes()))
}

fn handle_set_publishing_mode(
    session: &mut Session,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    let publishing_enabled = reader.bool()?;
    let count = reader.count()?;
    if count == 0 {
        return Err(ServiceError(STATUS_BAD_NOTHING_TO_DO));
    }
    if count > protocol::MAX_OPERATIONS {
        return Err(ServiceError(STATUS_BAD_TOO_MANY_OPERATIONS));
    }
    let mut ids = Vec::with_capacity(count);
    for _ in 0..count {
        ids.push(reader.u32()?);
    }
    reader.finish()?;
    let mut results = Vec::with_capacity(ids.len());
    for id in ids {
        match session.subscriptions.get_mut(&id) {
            Some(subscription) => {
                subscription.publishing_enabled = publishing_enabled;
                if !publishing_enabled {
                    // Drop only messages that were prepared but never sent and
                    // resample the items on re-enable, so the latest value is
                    // reported with the next sequence number.
                    subscription.pending_messages.clear();
                    subscription.pending_changes.clear();
                    subscription.keep_alive_due = false;
                    subscription.keep_alive_counter = 0;
                    for item in subscription.monitored_items.values_mut() {
                        item.last_sample = None;
                        item.next_sample_ms = 0;
                    }
                }
                results.push(STATUS_GOOD);
            }
            None => results.push(STATUS_BAD_SUBSCRIPTION_ID_INVALID),
        }
    }
    let mut writer = response_writer(
        SERVICE_SET_PUBLISHING_MODE_RESPONSE,
        header.request_handle,
        STATUS_GOOD,
    );
    writer.i32(i32::try_from(results.len()).unwrap_or(i32::MAX));
    for status in results {
        writer.u32(status);
    }
    writer.i32(0);
    Ok((SERVICE_SET_PUBLISHING_MODE_RESPONSE, writer.into_bytes()))
}

fn handle_delete_subscriptions(
    session: &mut Session,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    let count = reader.count()?;
    if count == 0 {
        return Err(ServiceError(STATUS_BAD_NOTHING_TO_DO));
    }
    if count > protocol::MAX_OPERATIONS {
        return Err(ServiceError(STATUS_BAD_TOO_MANY_OPERATIONS));
    }
    let mut ids = Vec::with_capacity(count);
    for _ in 0..count {
        ids.push(reader.u32()?);
    }
    reader.finish()?;
    let mut results = Vec::with_capacity(ids.len());
    let mut removed_items = 0usize;
    for id in ids {
        match session.subscriptions.remove(&id) {
            Some(subscription) => {
                removed_items = removed_items.saturating_add(subscription.monitored_items.len());
                results.push(STATUS_GOOD);
            }
            None => results.push(STATUS_BAD_SUBSCRIPTION_ID_INVALID),
        }
    }
    session.monitored_items = session.monitored_items.saturating_sub(removed_items);
    let mut writer = response_writer(
        SERVICE_DELETE_SUBSCRIPTIONS_RESPONSE,
        header.request_handle,
        STATUS_GOOD,
    );
    writer.i32(i32::try_from(results.len()).unwrap_or(i32::MAX));
    for status in results {
        writer.u32(status);
    }
    writer.i32(0);
    Ok((SERVICE_DELETE_SUBSCRIPTIONS_RESPONSE, writer.into_bytes()))
}

struct CreateItemRequest {
    node: NodeId,
    attribute: u32,
    index_range: String,
    encoding: String,
    mode: u32,
    parameters: MonitoringParameters,
}

struct CreateItemResult {
    status: u32,
    id: u32,
    sampling_ms: f64,
    queue_size: u32,
}

fn handle_create_monitored_items(
    shared: &Shared,
    session: &mut Session,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    let subscription_id = reader.u32()?;
    let timestamps = reader.u32()?;
    if timestamps > 3 {
        return Err(ServiceError(STATUS_BAD_TIMESTAMPS_TO_RETURN_INVALID));
    }
    let count = reader.count()?;
    if count == 0 {
        return Err(ServiceError(STATUS_BAD_NOTHING_TO_DO));
    }
    if count > protocol::MAX_OPERATIONS {
        return Err(ServiceError(STATUS_BAD_TOO_MANY_OPERATIONS));
    }
    let mut requests = Vec::with_capacity(count);
    for _ in 0..count {
        let node = reader.node_id()?;
        let attribute = reader.u32()?;
        let index_range = reader.string()?;
        let (_namespace, encoding) = reader.qualified_name()?;
        let mode = reader.u32()?;
        let parameters = read_monitoring_parameters(reader)?;
        requests.push(CreateItemRequest {
            node,
            attribute,
            index_range,
            encoding,
            mode,
            parameters,
        });
    }
    reader.finish()?;
    let Some(subscription) = session.subscriptions.get_mut(&subscription_id) else {
        return Err(ServiceError(STATUS_BAD_SUBSCRIPTION_ID_INVALID));
    };
    let publishing_interval_ms = subscription.publishing_interval_ms;
    let mut total_items = session.monitored_items;
    let mut results = Vec::with_capacity(requests.len());
    for request in requests {
        let error = |status: u32| CreateItemResult {
            status,
            id: 0,
            sampling_ms: 0.0,
            queue_size: 0,
        };
        if let Err(status) = map::validate_monitored_value(
            &shared.space,
            &request.node,
            request.attribute,
            &request.index_range,
            &request.encoding,
        ) {
            results.push(error(status));
            continue;
        }
        if request.mode > MONITORING_MODE_REPORTING {
            results.push(error(STATUS_BAD_MONITORING_MODE_INVALID));
            continue;
        }
        let trigger = match decode_data_change_filter(
            &request.parameters.filter_type,
            request.parameters.filter_body.as_deref(),
        ) {
            Ok(trigger) => trigger,
            Err(status) => {
                results.push(error(status));
                continue;
            }
        };
        if total_items >= protocol::MAX_MONITORED_ITEMS_PER_SESSION {
            results.push(error(STATUS_BAD_TOO_MANY_MONITORED_ITEMS));
            continue;
        }
        let sampling_ms =
            revise_sampling_interval(request.parameters.sampling_interval, publishing_interval_ms);
        let id = {
            let mut id = next_positive(subscription.next_monitored_item_id);
            while subscription.monitored_items.contains_key(&id) {
                id = next_positive(id);
            }
            subscription.next_monitored_item_id = id;
            id
        };
        subscription.monitored_items.insert(
            id,
            MonitoredItem {
                client_handle: request.parameters.client_handle,
                node: request.node,
                timestamps,
                mode: request.mode,
                trigger,
                sampling_interval_ms: sampling_ms,
                next_sample_ms: 0,
                last_sample: None,
            },
        );
        total_items += 1;
        results.push(CreateItemResult {
            status: STATUS_GOOD,
            id,
            sampling_ms: sampling_ms as f64,
            queue_size: 1,
        });
    }
    session.monitored_items = total_items;
    let mut writer = response_writer(
        SERVICE_CREATE_MONITORED_ITEMS_RESPONSE,
        header.request_handle,
        STATUS_GOOD,
    );
    writer.i32(i32::try_from(results.len()).unwrap_or(i32::MAX));
    for result in results {
        writer.u32(result.status);
        writer.u32(result.id);
        writer.f64(result.sampling_ms);
        writer.u32(result.queue_size);
        writer.null_extension_object();
    }
    writer.i32(0);
    Ok((SERVICE_CREATE_MONITORED_ITEMS_RESPONSE, writer.into_bytes()))
}

fn handle_delete_monitored_items(
    session: &mut Session,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    let subscription_id = reader.u32()?;
    let count = reader.count()?;
    if count == 0 {
        return Err(ServiceError(STATUS_BAD_NOTHING_TO_DO));
    }
    if count > protocol::MAX_OPERATIONS {
        return Err(ServiceError(STATUS_BAD_TOO_MANY_OPERATIONS));
    }
    let mut ids = Vec::with_capacity(count);
    for _ in 0..count {
        ids.push(reader.u32()?);
    }
    reader.finish()?;
    let Some(subscription) = session.subscriptions.get_mut(&subscription_id) else {
        return Err(ServiceError(STATUS_BAD_SUBSCRIPTION_ID_INVALID));
    };
    let mut removed = 0usize;
    let mut results = Vec::with_capacity(ids.len());
    for id in ids {
        if subscription.monitored_items.remove(&id).is_some() {
            remove_pending_item(subscription, id);
            removed += 1;
            results.push(STATUS_GOOD);
        } else {
            results.push(STATUS_BAD_MONITORED_ITEM_ID_INVALID);
        }
    }
    session.monitored_items = session.monitored_items.saturating_sub(removed);
    let mut writer = response_writer(
        SERVICE_DELETE_MONITORED_ITEMS_RESPONSE,
        header.request_handle,
        STATUS_GOOD,
    );
    writer.i32(i32::try_from(results.len()).unwrap_or(i32::MAX));
    for status in results {
        writer.u32(status);
    }
    writer.i32(0);
    Ok((SERVICE_DELETE_MONITORED_ITEMS_RESPONSE, writer.into_bytes()))
}

fn register_publish(
    shared: &Shared,
    owner: u64,
    request_id: u32,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<()> {
    let count = reader.count()?;
    if count > protocol::MAX_OPERATIONS {
        return Err(ServiceError(STATUS_BAD_TOO_MANY_OPERATIONS));
    }
    let mut acknowledgements = Vec::with_capacity(count);
    for _ in 0..count {
        let subscription_id = reader.u32()?;
        let sequence_number = reader.u32()?;
        acknowledgements.push((subscription_id, sequence_number));
    }
    reader.finish()?;
    let mut sessions = shared.sessions()?;
    let session = sessions
        .get_mut(&header.auth_token)
        .filter(|session| session.owner == owner)
        .ok_or(ServiceError(STATUS_BAD_SESSION_ID_INVALID))?;
    if !session.active {
        return Err(ServiceError(STATUS_BAD_SESSION_NOT_ACTIVATED));
    }
    for (subscription_id, sequence_number) in acknowledgements {
        if let Some(subscription) = session.subscriptions.get_mut(&subscription_id) {
            subscription
                .retransmission
                .retain(|message| message.sequence_number != sequence_number);
        }
    }
    if session.subscriptions.is_empty() {
        return Err(ServiceError(STATUS_BAD_NO_SUBSCRIPTION));
    }
    if session.pending_publishes.len() >= protocol::MAX_PENDING_PUBLISHES_PER_SESSION {
        return Err(ServiceError(STATUS_BAD_TOO_MANY_PUBLISH_REQUESTS));
    }
    session.pending_publishes.push_back(PendingPublish {
        request_id,
        request_handle: header.request_handle,
    });
    Ok(())
}

struct PublishOutcome {
    subscription_id: u32,
    sequence_number: u32,
    publish_time_ms: u64,
    changes: Option<Vec<ChangeNotification>>,
    more_notifications: bool,
    available_sequences: Vec<u32>,
}

fn poll_publishes(
    shared: &Shared,
    owner: u64,
) -> Result<(Vec<PendingResponse>, bool), ServiceError> {
    let mut sessions = shared.sessions()?;
    let has_work = sessions.values().any(|session| {
        session.owner == owner
            && (!session.subscriptions.is_empty() || !session.pending_publishes.is_empty())
    });
    let mut responses = Vec::new();
    if has_work {
        let sim = shared
            .device
            .sim
            .lock()
            .map_err(|_| ServiceError(STATUS_BAD_INTERNAL_ERROR))?;
        for session in sessions
            .values_mut()
            .filter(|session| session.owner == owner)
        {
            if session.subscriptions.is_empty() {
                while let Some(pending) = session.pending_publishes.pop_front() {
                    let body =
                        service_fault_body(pending.request_handle, STATUS_BAD_NO_SUBSCRIPTION);
                    responses.push(PendingResponse {
                        request_id: pending.request_id,
                        request_handle: pending.request_handle,
                        body,
                    });
                }
                continue;
            }
            pump_subscriptions(session, &shared.space, &sim, &mut responses);
        }
    }
    let pending = sessions
        .values()
        .any(|session| session.owner == owner && !session.pending_publishes.is_empty());
    Ok((responses, pending))
}

fn pump_subscriptions(
    session: &mut Session,
    space: &AddressSpace,
    sim: &Simulation,
    responses: &mut Vec<PendingResponse>,
) {
    let now_ms = sim.now_ms;
    for subscription in session.subscriptions.values_mut() {
        sample_due_items(subscription, now_ms, space, sim);
        advance_publishing_cycle(subscription, now_ms);
    }
    while !session.pending_publishes.is_empty() {
        let Some(outcome) = next_publish_outcome(&mut session.subscriptions, now_ms) else {
            break;
        };
        let Some(pending) = session.pending_publishes.pop_front() else {
            break;
        };
        let body = encode_publish_response(pending.request_handle, &outcome);
        responses.push(PendingResponse {
            request_id: pending.request_id,
            request_handle: pending.request_handle,
            body,
        });
    }
}

fn sample_due_items(
    subscription: &mut Subscription,
    now_ms: u64,
    space: &AddressSpace,
    sim: &Simulation,
) {
    let mut updates = Vec::new();
    for (&item_id, item) in subscription.monitored_items.iter_mut() {
        if !matches!(
            item.mode,
            MONITORING_MODE_SAMPLING | MONITORING_MODE_REPORTING
        ) || now_ms < item.next_sample_ms
        {
            continue;
        }
        item.next_sample_ms = now_ms.saturating_add(item.sampling_interval_ms.max(1));
        let current = Sample {
            result: map::read_attribute(sim, space, &item.node, 13, "", ""),
            sampled_ms: now_ms,
        };
        let changed = match &item.last_sample {
            None => true,
            Some(previous) => match item.trigger {
                TRIGGER_STATUS => sample_status(previous) != sample_status(&current),
                TRIGGER_STATUS_VALUE_TIMESTAMP => {
                    previous.result != current.result || previous.sampled_ms != current.sampled_ms
                }
                _ => previous.result != current.result,
            },
        };
        item.last_sample = Some(current.clone());
        if changed && item.mode == MONITORING_MODE_REPORTING {
            updates.push((
                item_id,
                PendingChange {
                    client_handle: item.client_handle,
                    result: current.result,
                    sampled_ms: current.sampled_ms,
                    timestamps: item.timestamps,
                },
            ));
        }
    }
    for (item_id, change) in updates {
        subscription.pending_changes.insert(item_id, change);
    }
}

fn sample_status(sample: &Sample) -> u32 {
    match sample.result {
        Ok(_) => STATUS_GOOD,
        Err(status) => status,
    }
}

fn advance_publishing_cycle(subscription: &mut Subscription, now_ms: u64) {
    if now_ms < subscription.next_publish_ms {
        return;
    }
    let interval = subscription.publishing_interval_ms.max(1);
    let elapsed = (now_ms - subscription.next_publish_ms) / interval + 1;
    subscription.next_publish_ms = subscription
        .next_publish_ms
        .saturating_add(elapsed.saturating_mul(interval));
    if subscription.publishing_enabled && !subscription.pending_changes.is_empty() {
        let limit = if subscription.max_notifications_per_publish == 0 {
            protocol::MAX_MONITORED_ITEMS_PER_SESSION
        } else {
            subscription
                .max_notifications_per_publish
                .min(protocol::MAX_MONITORED_ITEMS_PER_SESSION)
        };
        let mut changes = Vec::new();
        while changes.len() < limit {
            let Some((&item_id, _)) = subscription.pending_changes.iter().next() else {
                break;
            };
            let Some(change) = subscription.pending_changes.remove(&item_id) else {
                break;
            };
            changes.push(ChangeNotification {
                item_id,
                client_handle: change.client_handle,
                result: change.result,
                sampled_ms: change.sampled_ms,
                timestamps: change.timestamps,
            });
        }
        if !changes.is_empty() {
            let message = NotificationMessage {
                publish_time_ms: now_ms,
                changes,
            };
            if subscription.pending_messages.len() >= protocol::MAX_PENDING_NOTIFICATION_MESSAGES {
                subscription.pending_messages.pop_front();
            }
            subscription.pending_messages.push_back(message);
            subscription.keep_alive_counter = 0;
            subscription.keep_alive_due = false;
            return;
        }
    }
    let elapsed_cycles = u32::try_from(elapsed).unwrap_or(u32::MAX);
    let threshold = subscription.max_keep_alive_count.max(1);
    if elapsed_cycles >= threshold.saturating_sub(subscription.keep_alive_counter) {
        subscription.keep_alive_due = true;
        subscription.keep_alive_counter = 0;
    } else {
        subscription.keep_alive_counter = subscription
            .keep_alive_counter
            .saturating_add(elapsed_cycles);
    }
}

fn available_sequences(subscription: &Subscription) -> Vec<u32> {
    subscription
        .retransmission
        .iter()
        .map(|message| message.sequence_number)
        .collect()
}

fn remove_pending_item(subscription: &mut Subscription, item_id: u32) {
    subscription.pending_changes.remove(&item_id);
    subscription.pending_messages.retain_mut(|message| {
        message.changes.retain(|change| change.item_id != item_id);
        !message.changes.is_empty()
    });
}

fn next_publish_outcome(
    subscriptions: &mut BTreeMap<u32, Subscription>,
    now_ms: u64,
) -> Option<PublishOutcome> {
    for (&id, subscription) in subscriptions.iter_mut() {
        if subscription.publishing_enabled && !subscription.pending_messages.is_empty() {
            let Some(message) = subscription.pending_messages.pop_front() else {
                continue;
            };
            let sequence_number = subscription.next_sequence_number;
            subscription.next_sequence_number = next_positive(sequence_number);
            while subscription.retransmission.len() >= protocol::MAX_RETRANSMISSION_MESSAGES {
                subscription.retransmission.pop_front();
            }
            subscription.retransmission.push_back(SentNotification {
                sequence_number,
                publish_time_ms: message.publish_time_ms,
                changes: message.changes.clone(),
            });
            let more_notifications = !subscription.pending_messages.is_empty()
                || (subscription.publishing_enabled && !subscription.pending_changes.is_empty());
            return Some(PublishOutcome {
                subscription_id: id,
                sequence_number,
                publish_time_ms: message.publish_time_ms,
                changes: Some(message.changes),
                more_notifications,
                available_sequences: available_sequences(subscription),
            });
        }
    }
    for (&id, subscription) in subscriptions.iter_mut() {
        if subscription.keep_alive_due {
            subscription.keep_alive_due = false;
            return Some(PublishOutcome {
                subscription_id: id,
                sequence_number: subscription.next_sequence_number,
                publish_time_ms: now_ms,
                changes: None,
                more_notifications: false,
                available_sequences: available_sequences(subscription),
            });
        }
    }
    None
}

fn write_notification_message(
    writer: &mut Writer,
    sequence_number: u32,
    publish_time_ms: u64,
    changes: Option<&[ChangeNotification]>,
) {
    writer.u32(sequence_number);
    writer.i64(datetime_from_ms(publish_time_ms));
    match changes {
        Some(changes) if !changes.is_empty() => {
            writer.i32(1);
            writer.node_id(&NodeId::numeric(
                0,
                protocol::DATA_CHANGE_NOTIFICATION_ENCODING_BINARY,
            ));
            writer.u8(1);
            let mut body = Writer::new();
            body.i32(i32::try_from(changes.len()).unwrap_or(i32::MAX));
            for change in changes {
                body.u32(change.client_handle);
                write_data_value(
                    &mut body,
                    change.result.clone(),
                    change.timestamps,
                    datetime_from_ms(change.sampled_ms),
                );
            }
            body.i32(0);
            let bytes = body.into_bytes();
            writer.byte_string(&bytes);
        }
        _ => writer.i32(0),
    }
}

fn encode_publish_response(request_handle: u32, outcome: &PublishOutcome) -> Vec<u8> {
    let mut writer = response_writer(SERVICE_PUBLISH_RESPONSE, request_handle, STATUS_GOOD);
    writer.u32(outcome.subscription_id);
    writer.i32(i32::try_from(outcome.available_sequences.len()).unwrap_or(i32::MAX));
    for sequence in &outcome.available_sequences {
        writer.u32(*sequence);
    }
    writer.bool(outcome.more_notifications);
    write_notification_message(
        &mut writer,
        outcome.sequence_number,
        outcome.publish_time_ms,
        outcome.changes.as_deref(),
    );
    match &outcome.changes {
        Some(_) => {
            writer.i32(1);
            writer.u32(STATUS_GOOD);
        }
        None => writer.i32(0),
    }
    writer.i32(0);
    writer.into_bytes()
}

fn handle_modify_subscription(
    shared: &Shared,
    session: &mut Session,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    let subscription_id = reader.u32()?;
    let requested_interval = reader.f64()?;
    let requested_lifetime = reader.u32()?;
    let requested_keep_alive = reader.u32()?;
    let max_notifications = reader.u32()?;
    let _priority = reader.u8()?;
    reader.finish()?;
    let publishing_interval_ms = revise_interval(
        requested_interval,
        protocol::MIN_PUBLISHING_INTERVAL_MS,
        protocol::MAX_PUBLISHING_INTERVAL_MS,
    );
    let max_keep_alive_count = revise_keep_alive(requested_keep_alive);
    let lifetime_count = revise_lifetime(requested_lifetime, max_keep_alive_count);
    let now_ms = {
        let sim = shared
            .device
            .sim
            .lock()
            .map_err(|_| ServiceError(STATUS_BAD_INTERNAL_ERROR))?;
        sim.now_ms
    };
    let Some(subscription) = session.subscriptions.get_mut(&subscription_id) else {
        return Err(ServiceError(STATUS_BAD_SUBSCRIPTION_ID_INVALID));
    };
    subscription.publishing_interval_ms = publishing_interval_ms;
    subscription.max_keep_alive_count = max_keep_alive_count;
    subscription.max_notifications_per_publish =
        usize::try_from(max_notifications).unwrap_or(usize::MAX);
    subscription.next_publish_ms = now_ms.saturating_add(publishing_interval_ms);
    subscription.keep_alive_counter = 0;
    subscription.keep_alive_due = false;
    let mut writer = response_writer(
        SERVICE_MODIFY_SUBSCRIPTION_RESPONSE,
        header.request_handle,
        STATUS_GOOD,
    );
    writer.f64(publishing_interval_ms as f64);
    writer.u32(lifetime_count);
    writer.u32(max_keep_alive_count);
    Ok((SERVICE_MODIFY_SUBSCRIPTION_RESPONSE, writer.into_bytes()))
}

struct ModifyItemRequest {
    id: u32,
    parameters: MonitoringParameters,
}

struct ModifyItemResult {
    status: u32,
    sampling_ms: f64,
    queue_size: u32,
}

fn handle_modify_monitored_items(
    shared: &Shared,
    session: &mut Session,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    let subscription_id = reader.u32()?;
    let timestamps = reader.u32()?;
    if timestamps > 3 {
        return Err(ServiceError(STATUS_BAD_TIMESTAMPS_TO_RETURN_INVALID));
    }
    let count = reader.count()?;
    if count == 0 {
        return Err(ServiceError(STATUS_BAD_NOTHING_TO_DO));
    }
    if count > protocol::MAX_OPERATIONS {
        return Err(ServiceError(STATUS_BAD_TOO_MANY_OPERATIONS));
    }
    let mut requests = Vec::with_capacity(count);
    for _ in 0..count {
        let id = reader.u32()?;
        let parameters = read_monitoring_parameters(reader)?;
        requests.push(ModifyItemRequest { id, parameters });
    }
    reader.finish()?;
    let now_ms = {
        let sim = shared
            .device
            .sim
            .lock()
            .map_err(|_| ServiceError(STATUS_BAD_INTERNAL_ERROR))?;
        sim.now_ms
    };
    let Some(subscription) = session.subscriptions.get_mut(&subscription_id) else {
        return Err(ServiceError(STATUS_BAD_SUBSCRIPTION_ID_INVALID));
    };
    let publishing_interval_ms = subscription.publishing_interval_ms;
    let error = |status: u32| ModifyItemResult {
        status,
        sampling_ms: 0.0,
        queue_size: 0,
    };
    let mut results = Vec::with_capacity(requests.len());
    for request in requests {
        let Some(item) = subscription.monitored_items.get_mut(&request.id) else {
            results.push(error(STATUS_BAD_MONITORED_ITEM_ID_INVALID));
            continue;
        };
        let trigger = match decode_data_change_filter(
            &request.parameters.filter_type,
            request.parameters.filter_body.as_deref(),
        ) {
            Ok(trigger) => trigger,
            Err(status) => {
                results.push(error(status));
                continue;
            }
        };
        let sampling_ms =
            revise_sampling_interval(request.parameters.sampling_interval, publishing_interval_ms);
        item.client_handle = request.parameters.client_handle;
        item.timestamps = timestamps;
        item.trigger = trigger;
        item.sampling_interval_ms = sampling_ms;
        item.next_sample_ms = now_ms;
        item.last_sample = None;
        remove_pending_item(subscription, request.id);
        results.push(ModifyItemResult {
            status: STATUS_GOOD,
            sampling_ms: sampling_ms as f64,
            queue_size: 1,
        });
    }
    let mut writer = response_writer(
        SERVICE_MODIFY_MONITORED_ITEMS_RESPONSE,
        header.request_handle,
        STATUS_GOOD,
    );
    writer.i32(i32::try_from(results.len()).unwrap_or(i32::MAX));
    for result in results {
        writer.u32(result.status);
        writer.f64(result.sampling_ms);
        writer.u32(result.queue_size);
        writer.null_extension_object();
    }
    writer.i32(0);
    Ok((SERVICE_MODIFY_MONITORED_ITEMS_RESPONSE, writer.into_bytes()))
}

fn handle_set_monitoring_mode(
    session: &mut Session,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    let subscription_id = reader.u32()?;
    let mode = reader.u32()?;
    let count = reader.count()?;
    if count == 0 {
        return Err(ServiceError(STATUS_BAD_NOTHING_TO_DO));
    }
    if count > protocol::MAX_OPERATIONS {
        return Err(ServiceError(STATUS_BAD_TOO_MANY_OPERATIONS));
    }
    let mut ids = Vec::with_capacity(count);
    for _ in 0..count {
        ids.push(reader.u32()?);
    }
    reader.finish()?;
    if mode > MONITORING_MODE_REPORTING {
        return Err(ServiceError(STATUS_BAD_MONITORING_MODE_INVALID));
    }
    let Some(subscription) = session.subscriptions.get_mut(&subscription_id) else {
        return Err(ServiceError(STATUS_BAD_SUBSCRIPTION_ID_INVALID));
    };
    let mut results = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(item) = subscription.monitored_items.get_mut(&id) else {
            results.push(STATUS_BAD_MONITORED_ITEM_ID_INVALID);
            continue;
        };
        if item.mode != mode {
            item.mode = mode;
            item.next_sample_ms = 0;
            item.last_sample = None;
            remove_pending_item(subscription, id);
        }
        results.push(STATUS_GOOD);
    }
    let mut writer = response_writer(
        SERVICE_SET_MONITORING_MODE_RESPONSE,
        header.request_handle,
        STATUS_GOOD,
    );
    writer.i32(i32::try_from(results.len()).unwrap_or(i32::MAX));
    for status in results {
        writer.u32(status);
    }
    writer.i32(0);
    Ok((SERVICE_SET_MONITORING_MODE_RESPONSE, writer.into_bytes()))
}

fn handle_republish(
    session: &mut Session,
    header: &RequestHeader,
    reader: &mut Reader<'_>,
) -> ServiceResult<(u32, Vec<u8>)> {
    let subscription_id = reader.u32()?;
    let sequence_number = reader.u32()?;
    reader.finish()?;
    let Some(subscription) = session.subscriptions.get(&subscription_id) else {
        return Err(ServiceError(STATUS_BAD_SUBSCRIPTION_ID_INVALID));
    };
    let Some(message) = subscription
        .retransmission
        .iter()
        .find(|message| message.sequence_number == sequence_number)
    else {
        return Err(ServiceError(STATUS_BAD_MESSAGE_NOT_AVAILABLE));
    };
    let mut writer = response_writer(
        SERVICE_REPUBLISH_RESPONSE,
        header.request_handle,
        STATUS_GOOD,
    );
    write_notification_message(
        &mut writer,
        message.sequence_number,
        message.publish_time_ms,
        Some(&message.changes),
    );
    Ok((SERVICE_REPUBLISH_RESPONSE, writer.into_bytes()))
}
