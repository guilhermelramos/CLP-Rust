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
    SERVICE_CLOSE_SESSION_RESPONSE, SERVICE_CREATE_SESSION_REQUEST,
    SERVICE_CREATE_SESSION_RESPONSE, SERVICE_FAULT, SERVICE_GET_ENDPOINTS_REQUEST,
    SERVICE_GET_ENDPOINTS_RESPONSE, SERVICE_OPEN_SECURE_CHANNEL_REQUEST,
    SERVICE_OPEN_SECURE_CHANNEL_RESPONSE, SERVICE_READ_REQUEST, SERVICE_READ_RESPONSE,
    SERVICE_WRITE_REQUEST, SERVICE_WRITE_RESPONSE, STATUS_BAD_CONTINUATION_POINT_INVALID,
    STATUS_BAD_DECODING_ERROR, STATUS_BAD_IDENTITY_TOKEN_INVALID, STATUS_BAD_INTERNAL_ERROR,
    STATUS_BAD_NO_CONTINUATION_POINTS, STATUS_BAD_NOTHING_TO_DO,
    STATUS_BAD_PROTOCOL_VERSION_UNSUPPORTED, STATUS_BAD_REQUEST_HEADER_INVALID,
    STATUS_BAD_RESPONSE_TOO_LARGE, STATUS_BAD_SECURE_CHANNEL_TOKEN_UNKNOWN,
    STATUS_BAD_SECURITY_MODE_REJECTED, STATUS_BAD_SECURITY_POLICY_REJECTED,
    STATUS_BAD_SERVICE_UNSUPPORTED, STATUS_BAD_SESSION_ID_INVALID,
    STATUS_BAD_SESSION_NOT_ACTIVATED, STATUS_BAD_TCP_ENDPOINT_URL_INVALID,
    STATUS_BAD_TCP_MESSAGE_TOO_LARGE, STATUS_BAD_TCP_MESSAGE_TYPE_INVALID,
    STATUS_BAD_TCP_NOT_ENOUGH_RESOURCES, STATUS_BAD_TCP_SECURE_CHANNEL_UNKNOWN,
    STATUS_BAD_TIMESTAMPS_TO_RETURN_INVALID, STATUS_BAD_TOO_MANY_OPERATIONS,
    STATUS_BAD_TOO_MANY_SESSIONS, STATUS_GOOD, TRANSPORT_PROFILE_URI, UA_EPOCH_1970,
    USER_TOKEN_POLICY_ID, Variant, Writer, datetime_from_ms, response_header, service_fault_body,
};
use crate::device::Device;
use std::{
    collections::{BTreeMap, BTreeSet},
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

struct Session {
    active: bool,
    owner: u64,
    continuations: BTreeMap<Vec<u8>, Continuation>,
    next_continuation: u32,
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

struct ChunkHeader {
    kind: [u8; 3],
    chunk: u8,
    size: usize,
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

    async fn read_header(&mut self) -> Option<ChunkHeader> {
        let mut raw = [0_u8; MESSAGE_HEADER_LEN];
        self.read_exact(&mut raw).await.ok()?;
        let size = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
        Some(ChunkHeader {
            kind: [raw[0], raw[1], raw[2]],
            chunk: raw[3],
            size: usize::try_from(size).unwrap_or(usize::MAX),
        })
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

    async fn run(mut self) {
        loop {
            let Some(header) = self.read_header().await else {
                break;
            };
            if header.size < MESSAGE_HEADER_LEN {
                let _ = self
                    .send_err(STATUS_BAD_TCP_MESSAGE_TOO_LARGE, "mensagem UA-TCP inválida")
                    .await;
                break;
            }
            let payload_len = header.size - MESSAGE_HEADER_LEN;
            if payload_len > self.shared.limits.max_message_size {
                // Drain small rejected chunks so Windows sends a clean FIN after
                // the ERR frame instead of resetting the socket with unread data.
                if payload_len <= MAX_DRAIN {
                    let mut sink = vec![0_u8; payload_len];
                    let _ = self.read_exact(&mut sink).await;
                }
                let _ = self
                    .send_err(STATUS_BAD_TCP_MESSAGE_TOO_LARGE, "mensagem grande demais")
                    .await;
                break;
            }
            let mut payload = vec![0_u8; payload_len];
            if !payload.is_empty() && self.read_exact(&mut payload).await.is_err() {
                break;
            }
            if !self.limiter.allow() {
                let _ = self
                    .send_err(STATUS_BAD_TCP_NOT_ENOUGH_RESOURCES, "limite de requisições")
                    .await;
                break;
            }
            if header.chunk != CHUNK_FINAL {
                let _ = self
                    .send_err(
                        STATUS_BAD_TCP_MESSAGE_TYPE_INVALID,
                        "chunks múltiplos não são suportados",
                    )
                    .await;
                break;
            }
            let outcome = match header.kind {
                MSG_HEL => self.handle_hel(&payload).await,
                MSG_OPN => self.handle_opn(&payload).await,
                MSG_MSG => self.handle_msg(&payload).await,
                MSG_CLO => {
                    let _ = self.handle_clo(&payload);
                    break;
                }
                MSG_ERR => break,
                _ => {
                    let _ = self
                        .send_err(
                            STATUS_BAD_TCP_MESSAGE_TYPE_INVALID,
                            "tipo de mensagem desconhecido",
                        )
                        .await;
                    break;
                }
            };
            match outcome {
                Ok(()) => {}
                Err(ConnError::Io) => break,
                Err(ConnError::Protocol(status, reason)) => {
                    let _ = self.send_err(status, reason).await;
                    break;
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
