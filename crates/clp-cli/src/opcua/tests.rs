//! Raw UA-TCP tests for the OPC UA server.

use super::{
    map::{self, AddressSpace},
    protocol::{
        self, ANONYMOUS_IDENTITY_TOKEN, CHUNK_FINAL, Limits, MSG_CLO, MSG_HEL, MSG_MSG, MSG_OPN,
        NAMESPACE_INDEX, NodeId, Reader, SECURITY_POLICY_NONE, STATUS_BAD_ATTRIBUTE_ID_INVALID,
        STATUS_BAD_BROWSE_DIRECTION_INVALID, STATUS_BAD_CONTINUATION_POINT_INVALID,
        STATUS_BAD_DATA_ENCODING_UNSUPPORTED, STATUS_BAD_DEADBAND_FILTER_INVALID,
        STATUS_BAD_DECODING_ERROR, STATUS_BAD_IDENTITY_TOKEN_INVALID,
        STATUS_BAD_INDEX_RANGE_INVALID, STATUS_BAD_INVALID_STATE, STATUS_BAD_MESSAGE_NOT_AVAILABLE,
        STATUS_BAD_MONITORED_ITEM_FILTER_INVALID, STATUS_BAD_MONITORED_ITEM_FILTER_UNSUPPORTED,
        STATUS_BAD_MONITORED_ITEM_ID_INVALID, STATUS_BAD_MONITORING_MODE_INVALID,
        STATUS_BAD_NO_CONTINUATION_POINTS, STATUS_BAD_NO_SUBSCRIPTION, STATUS_BAD_NODE_ID_UNKNOWN,
        STATUS_BAD_NOT_WRITABLE, STATUS_BAD_NOTHING_TO_DO, STATUS_BAD_OUT_OF_RANGE,
        STATUS_BAD_PROTOCOL_VERSION_UNSUPPORTED, STATUS_BAD_REQUEST_HEADER_INVALID,
        STATUS_BAD_RESPONSE_TOO_LARGE, STATUS_BAD_SECURITY_MODE_REJECTED,
        STATUS_BAD_SECURITY_POLICY_REJECTED, STATUS_BAD_SERVICE_UNSUPPORTED,
        STATUS_BAD_SESSION_ID_INVALID, STATUS_BAD_SESSION_NOT_ACTIVATED,
        STATUS_BAD_SUBSCRIPTION_ID_INVALID, STATUS_BAD_TCP_ENDPOINT_URL_INVALID,
        STATUS_BAD_TCP_MESSAGE_TOO_LARGE, STATUS_BAD_TCP_MESSAGE_TYPE_INVALID,
        STATUS_BAD_TCP_NOT_ENOUGH_RESOURCES, STATUS_BAD_TCP_SECURE_CHANNEL_UNKNOWN,
        STATUS_BAD_TIMESTAMPS_TO_RETURN_INVALID, STATUS_BAD_TOO_MANY_MONITORED_ITEMS,
        STATUS_BAD_TOO_MANY_OPERATIONS, STATUS_BAD_TOO_MANY_PUBLISH_REQUESTS,
        STATUS_BAD_TOO_MANY_SESSIONS, STATUS_BAD_TOO_MANY_SUBSCRIPTIONS, STATUS_BAD_TYPE_MISMATCH,
        STATUS_GOOD, TRANSPORT_PROFILE_URI, USER_TOKEN_POLICY_ID, WriteVariant, Writer,
        datetime_from_ms,
    },
    server::{self, Shared},
};
use crate::device::Device;
use anyhow::{Context, Result, anyhow, bail};
use clp_core::{Address, Area, ProcessImage, Value};
use clp_scenario::{LESSONS, Project, Scenario, Variable};
use std::{collections::VecDeque, net::SocketAddr, path::Path, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

const TIMEOUT: Duration = Duration::from_secs(2);

fn test_project() -> Result<Project> {
    let lesson = LESSONS
        .iter()
        .find(|lesson| lesson.id == "motor")
        .ok_or_else(|| anyhow!("missing motor lesson"))?;
    let mut project = lesson.project()?;
    project.tags.insert("FLAG".into(), "M20.0".into());
    project.tags.insert("COUNT".into(), "MW30".into());
    project.tags.insert("TOTAL".into(), "MD40".into());
    project.tags.insert("LEVEL".into(), "MR10".into());
    project.tags.insert("DELAY".into(), "MT0".into());
    project.tags.insert("LAMP".into(), "Q0.0".into());
    Ok(project)
}

fn set_memory(device: &Device, tag: &str, value: Value) -> Result<()> {
    let result = device.with_sim(|sim| -> Result<()> {
        let Variable::Address(address) = sim.variable(tag)? else {
            bail!("tag '{tag}' não resolve para endereço");
        };
        sim.plc.memory.write(address, value)?;
        Ok(())
    });
    match result {
        Some(result) => result,
        None => bail!("simulação indisponível"),
    }
}

async fn start_server(
    project: &Project,
    write: bool,
    limits: Limits,
) -> Result<(SocketAddr, Arc<Device>)> {
    let device = Arc::new(Device::new(project, write)?);
    let space = {
        let sim = device
            .sim
            .lock()
            .map_err(|_| anyhow!("simulação indisponível"))?;
        AddressSpace::build(&sim, write)
    };
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    let address = listener.local_addr()?;
    let shared = Arc::new(Shared::new(
        Arc::clone(&device),
        space,
        limits,
        format!("opc.tcp://{address}"),
    ));
    tokio::spawn(async move {
        let _ = server::serve(listener, shared).await;
    });
    Ok((address, device))
}

struct Chunk {
    kind: String,
    chunk: u8,
    payload: Vec<u8>,
}

async fn read_chunk(stream: &mut TcpStream) -> Result<Chunk> {
    let mut header = [0_u8; protocol::MESSAGE_HEADER_LEN];
    timeout(TIMEOUT, stream.read_exact(&mut header)).await??;
    let kind = String::from_utf8(header[..3].to_vec()).context("tipo UA-TCP inválido")?;
    let chunk = header[3];
    let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if size < protocol::MESSAGE_HEADER_LEN {
        bail!("tamanho UA-TCP inválido: {size}");
    }
    let mut payload = vec![0_u8; size - protocol::MESSAGE_HEADER_LEN];
    if !payload.is_empty() {
        timeout(TIMEOUT, stream.read_exact(&mut payload)).await??;
    }
    Ok(Chunk {
        kind,
        chunk,
        payload,
    })
}

async fn send_chunk(stream: &mut TcpStream, kind: [u8; 3], payload: &[u8]) -> Result<()> {
    let frame = protocol::encode_chunk(kind, CHUNK_FINAL, payload)
        .ok_or_else(|| anyhow!("frame OPC UA grande demais"))?;
    timeout(TIMEOUT, stream.write_all(&frame)).await??;
    Ok(())
}

struct Client {
    stream: TcpStream,
    channel: u32,
    token: u32,
    sequence: u32,
    request_id: u32,
}

impl Client {
    async fn connect(address: SocketAddr) -> Result<Self> {
        let stream = TcpStream::connect(address).await?;
        Ok(Self {
            stream,
            channel: 0,
            token: 0,
            sequence: 0,
            request_id: 0,
        })
    }

    async fn connect_ready(address: SocketAddr) -> Result<Self> {
        let mut client = Self::connect(address).await?;
        let endpoint = format!("opc.tcp://{address}");
        let ack = client.hel(&endpoint).await?;
        if ack.kind != "ACK" {
            bail!("esperado ACK, recebido {}", ack.kind);
        }
        let mut reader = Reader::new(&ack.payload);
        let _version = reader.u32()?;
        let _receive = reader.u32()?;
        let _send = reader.u32()?;
        let _max_message = reader.u32()?;
        let _max_chunks = reader.u32()?;
        reader.finish()?;
        let reply = client
            .opn(SECURITY_POLICY_NONE, protocol::SECURITY_MODE_NONE, 0, 0)
            .await?;
        if reply.kind != "OPN" {
            bail!("esperado OPN, recebido {}", reply.kind);
        }
        let opn = parse_opn(&reply)?;
        if opn.status != STATUS_GOOD {
            bail!("OPN falhou: 0x{:08x}", opn.status);
        }
        client.channel = opn.channel;
        client.token = opn.token;
        Ok(client)
    }

    async fn hel(&mut self, endpoint: &str) -> Result<Chunk> {
        let mut writer = Writer::new();
        writer.u32(0);
        writer.u32(65_535);
        writer.u32(65_535);
        writer.u32(0);
        writer.u32(0);
        writer.string(endpoint);
        send_chunk(&mut self.stream, MSG_HEL, writer.as_slice()).await?;
        read_chunk(&mut self.stream).await
    }

    async fn opn(
        &mut self,
        policy: &str,
        mode: u32,
        request_type: u32,
        channel: u32,
    ) -> Result<Chunk> {
        let mut body = Writer::new();
        body.node_id(&NodeId::numeric(
            0,
            protocol::SERVICE_OPEN_SECURE_CHANNEL_REQUEST,
        ));
        request_header(&mut body, &NodeId::TwoByte(0), 1);
        body.u32(0);
        body.u32(request_type);
        body.u32(mode);
        body.null_byte_string();
        body.u32(3_600_000);
        let mut writer = Writer::new();
        writer.u32(channel);
        writer.string(policy);
        writer.null_byte_string();
        writer.null_byte_string();
        writer.u32(1);
        writer.u32(1);
        writer.raw(body.as_slice());
        send_chunk(&mut self.stream, MSG_OPN, writer.as_slice()).await?;
        read_chunk(&mut self.stream).await
    }

    async fn send_only(
        &mut self,
        service_id: u32,
        write_body: impl FnOnce(&mut Writer),
    ) -> Result<()> {
        self.request_id = self.request_id.wrapping_add(1);
        self.sequence = self.sequence.wrapping_add(1);
        let mut writer = Writer::new();
        writer.u32(self.channel);
        writer.u32(self.token);
        writer.u32(self.sequence);
        writer.u32(self.request_id);
        writer.node_id(&NodeId::numeric(0, service_id));
        write_body(&mut writer);
        send_chunk(&mut self.stream, MSG_MSG, writer.as_slice()).await
    }

    async fn send_message(
        &mut self,
        service_id: u32,
        write_body: impl FnOnce(&mut Writer),
    ) -> Result<Chunk> {
        self.send_only(service_id, write_body).await?;
        read_chunk(&mut self.stream).await
    }

    async fn send_raw_message(&mut self, service_id: u32, tail: &[u8]) -> Result<Chunk> {
        self.request_id = self.request_id.wrapping_add(1);
        self.sequence = self.sequence.wrapping_add(1);
        let mut writer = Writer::new();
        writer.u32(self.channel);
        writer.u32(self.token);
        writer.u32(self.sequence);
        writer.u32(self.request_id);
        writer.node_id(&NodeId::numeric(0, service_id));
        writer.raw(tail);
        send_chunk(&mut self.stream, MSG_MSG, writer.as_slice()).await?;
        read_chunk(&mut self.stream).await
    }
}

fn request_header(writer: &mut Writer, auth: &NodeId, handle: u32) {
    writer.node_id(auth);
    writer.i64(0);
    writer.u32(handle);
    writer.u32(0);
    writer.opt_string(None);
    writer.u32(0);
    writer.null_extension_object();
}

fn write_empty_application_description(writer: &mut Writer) {
    writer.opt_string(None);
    writer.opt_string(None);
    writer.empty_localized_text();
    writer.u32(0);
    writer.opt_string(None);
    writer.opt_string(None);
    writer.i32(0);
}

fn write_signature_data_empty(writer: &mut Writer) {
    writer.opt_string(None);
    writer.null_byte_string();
}

fn write_endpoint_request(writer: &mut Writer, auth: &NodeId, handle: u32, url: &str) {
    request_header(writer, auth, handle);
    writer.string(url);
    writer.i32(0);
    writer.i32(0);
}

fn write_create_session_request(writer: &mut Writer, endpoint_url: &str, handle: u32) {
    request_header(writer, &NodeId::TwoByte(0), handle);
    write_empty_application_description(writer);
    writer.string("");
    writer.string(endpoint_url);
    writer.string("teste");
    writer.null_byte_string();
    writer.null_byte_string();
    writer.f64(60_000.0);
    writer.u32(0);
}

fn write_activate_session_request(writer: &mut Writer, token: &NodeId, handle: u32) {
    request_header(writer, token, handle);
    write_signature_data_empty(writer);
    writer.i32(0);
    writer.i32(0);
    let mut identity = Writer::new();
    identity.string(USER_TOKEN_POLICY_ID);
    writer.node_id(&NodeId::numeric(0, ANONYMOUS_IDENTITY_TOKEN));
    writer.u8(1);
    writer.byte_string(identity.as_slice());
    write_signature_data_empty(writer);
}

fn write_browse_description(
    writer: &mut Writer,
    node: &NodeId,
    direction: u32,
    reference_type: &NodeId,
    include_subtypes: bool,
    node_class_mask: u32,
    result_mask: u32,
) {
    writer.node_id(node);
    writer.u32(direction);
    writer.node_id(reference_type);
    writer.bool(include_subtypes);
    writer.u32(node_class_mask);
    writer.u32(result_mask);
}

struct Decoded<'a> {
    service_id: u32,
    request_handle: u32,
    status: u32,
    reader: Reader<'a>,
}

fn decode_msg(chunk: &Chunk) -> Result<Decoded<'_>> {
    if chunk.kind != "MSG" {
        bail!("esperado MSG, recebido {}", chunk.kind);
    }
    if chunk.chunk != CHUNK_FINAL {
        bail!("chunk inesperado: {}", chunk.chunk);
    }
    let mut reader = Reader::new(&chunk.payload);
    let _channel = reader.u32()?;
    let _token = reader.u32()?;
    let _sequence = reader.u32()?;
    let _request_id = reader.u32()?;
    let service = reader.node_id()?;
    let service_id = service
        .namespace_zero()
        .ok_or_else(|| anyhow!("serviço sem id numérico"))?;
    let (request_handle, status) = parse_response_header(&mut reader)?;
    Ok(Decoded {
        service_id,
        request_handle,
        status,
        reader,
    })
}

fn parse_response_header(reader: &mut Reader<'_>) -> Result<(u32, u32)> {
    let _timestamp = reader.i64()?;
    let request_handle = reader.u32()?;
    let status = reader.u32()?;
    let diag_mask = reader.u8()?;
    if diag_mask != 0 {
        bail!("diagnóstico inesperado: {diag_mask}");
    }
    let strings = reader.count()?;
    for _ in 0..strings {
        let _ = reader.string_opt()?;
    }
    let _additional_type = reader.node_id()?;
    let additional_encoding = reader.u8()?;
    if additional_encoding != 0 {
        bail!("ExtensionObject inesperado no cabeçalho");
    }
    Ok((request_handle, status))
}

fn parse_err(chunk: &Chunk) -> Result<u32> {
    if chunk.kind != "ERR" {
        bail!("esperado ERR, recebido {}", chunk.kind);
    }
    let mut reader = Reader::new(&chunk.payload);
    let status = reader.u32()?;
    let _reason = reader.string()?;
    reader.finish()?;
    Ok(status)
}

struct OpnReply {
    status: u32,
    channel: u32,
    token: u32,
    policy: String,
}

fn parse_opn(chunk: &Chunk) -> Result<OpnReply> {
    if chunk.kind != "OPN" {
        bail!("esperado OPN, recebido {}", chunk.kind);
    }
    let mut reader = Reader::new(&chunk.payload);
    let channel = reader.u32()?;
    let policy = reader.string()?;
    let _sender_certificate = reader.byte_string_opt()?;
    let _receiver_thumbprint = reader.byte_string_opt()?;
    let _sequence = reader.u32()?;
    let _request_id = reader.u32()?;
    let service = reader.node_id()?;
    if service.namespace_zero() != Some(protocol::SERVICE_OPEN_SECURE_CHANNEL_RESPONSE) {
        bail!("serviço OPN inesperado");
    }
    let (_handle, status) = parse_response_header(&mut reader)?;
    let _server_protocol = reader.u32()?;
    let token_channel = reader.u32()?;
    let token = reader.u32()?;
    let _created_at = reader.i64()?;
    let _lifetime = reader.u32()?;
    let _server_nonce = reader.byte_string_opt()?;
    if token_channel != channel {
        bail!("canal do token diverge do canal do OPN");
    }
    reader.finish()?;
    Ok(OpnReply {
        status,
        channel,
        token,
        policy,
    })
}

struct EndpointView {
    endpoint_url: String,
    application_uri: String,
    application_name: String,
    application_type: u32,
    security_mode: u32,
    security_policy: String,
    user_policies: Vec<(String, u32)>,
    transport_profile: String,
    security_level: u8,
}

fn read_localized_text(reader: &mut Reader<'_>) -> Result<String> {
    let mask = reader.u8()?;
    if mask & 0x01 != 0 {
        let _locale = reader.string_opt()?;
    }
    let text = if mask & 0x02 != 0 {
        reader.string_opt()?.unwrap_or_default()
    } else {
        String::new()
    };
    if mask & !0x03 != 0 {
        bail!("máscara de LocalizedText inválida");
    }
    Ok(text)
}

fn read_endpoint(reader: &mut Reader<'_>) -> Result<EndpointView> {
    let endpoint_url = reader.string()?;
    let application_uri = reader.string()?;
    let _product_uri = reader.string()?;
    let application_name = read_localized_text(reader)?;
    let application_type = reader.u32()?;
    let _gateway = reader.string_opt()?;
    let _discovery_profile = reader.string_opt()?;
    let urls = reader.count()?;
    for _ in 0..urls {
        let _ = reader.string_opt()?;
    }
    let _certificate = reader.byte_string_opt()?;
    let security_mode = reader.u32()?;
    let security_policy = reader.string()?;
    let tokens = reader.count()?;
    let mut user_policies = Vec::new();
    for _ in 0..tokens {
        let policy_id = reader.string()?;
        let token_type = reader.u32()?;
        let _issued = reader.string_opt()?;
        let _issuer = reader.string_opt()?;
        let _security_policy = reader.string_opt()?;
        user_policies.push((policy_id, token_type));
    }
    let transport_profile = reader.string()?;
    let security_level = reader.u8()?;
    Ok(EndpointView {
        endpoint_url,
        application_uri,
        application_name,
        application_type,
        security_mode,
        security_policy,
        user_policies,
        transport_profile,
        security_level,
    })
}

struct SessionReply {
    session_id: NodeId,
    token: NodeId,
    revised_timeout: f64,
    endpoints: Vec<EndpointView>,
    max_request_size: u32,
}

fn parse_create_session(decoded: &mut Decoded<'_>) -> Result<SessionReply> {
    let session_id = decoded.reader.node_id()?;
    let token = decoded.reader.node_id()?;
    let revised_timeout = decoded.reader.f64()?;
    let _server_nonce = decoded.reader.byte_string_opt()?;
    let _server_certificate = decoded.reader.byte_string_opt()?;
    let endpoint_count = decoded.reader.count()?;
    let mut endpoints = Vec::with_capacity(endpoint_count);
    for _ in 0..endpoint_count {
        endpoints.push(read_endpoint(&mut decoded.reader)?);
    }
    let certificates = decoded.reader.count()?;
    if certificates != 0 {
        bail!("certificados inesperados");
    }
    write_signature_check(&mut decoded.reader)?;
    let max_request_size = decoded.reader.u32()?;
    decoded.reader.finish()?;
    Ok(SessionReply {
        session_id,
        token,
        revised_timeout,
        endpoints,
        max_request_size,
    })
}

fn write_signature_check(reader: &mut Reader<'_>) -> Result<()> {
    let _algorithm = reader.string_opt()?;
    let _signature = reader.byte_string_opt()?;
    Ok(())
}

async fn create_session(client: &mut Client, address: SocketAddr) -> Result<SessionReply> {
    let endpoint = format!("opc.tcp://{address}");
    let chunk = client
        .send_message(protocol::SERVICE_CREATE_SESSION_REQUEST, |writer| {
            write_create_session_request(writer, &endpoint, 10);
        })
        .await?;
    let mut decoded = decode_msg(&chunk)?;
    if decoded.status != STATUS_GOOD {
        bail!("CreateSession falhou: 0x{:08x}", decoded.status);
    }
    if decoded.service_id != protocol::SERVICE_CREATE_SESSION_RESPONSE {
        bail!("resposta inesperada de CreateSession");
    }
    parse_create_session(&mut decoded)
}

async fn activate_session(client: &mut Client, token: &NodeId) -> Result<()> {
    let chunk = client
        .send_message(protocol::SERVICE_ACTIVATE_SESSION_REQUEST, |writer| {
            write_activate_session_request(writer, token, 11);
        })
        .await?;
    let mut decoded = decode_msg(&chunk)?;
    if decoded.status != STATUS_GOOD {
        bail!("ActivateSession falhou: 0x{:08x}", decoded.status);
    }
    let _nonce = decoded.reader.byte_string_opt()?;
    let results = decoded.reader.count()?;
    if results != 0 {
        bail!("resultados inesperados em ActivateSession");
    }
    let _diagnostics = decoded.reader.count()?;
    decoded.reader.finish()?;
    Ok(())
}

async fn open_session(address: SocketAddr) -> Result<(Client, NodeId)> {
    let mut client = Client::connect_ready(address).await?;
    let session = create_session(&mut client, address).await?;
    activate_session(&mut client, &session.token).await?;
    Ok((client, session.token))
}

async fn close_session(client: &mut Client, token: &NodeId) -> Result<()> {
    let chunk = client
        .send_message(protocol::SERVICE_CLOSE_SESSION_REQUEST, |writer| {
            request_header(writer, token, 30);
            writer.bool(true);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    if decoded.status != STATUS_GOOD {
        bail!("CloseSession falhou: 0x{:08x}", decoded.status);
    }
    Ok(())
}

async fn get_endpoints(client: &mut Client, url: &str) -> Result<Vec<EndpointView>> {
    let chunk = client
        .send_message(protocol::SERVICE_GET_ENDPOINTS_REQUEST, |writer| {
            write_endpoint_request(writer, &NodeId::TwoByte(0), 5, url);
        })
        .await?;
    let mut decoded = decode_msg(&chunk)?;
    if decoded.status != STATUS_GOOD {
        bail!("GetEndpoints falhou: 0x{:08x}", decoded.status);
    }
    let count = decoded.reader.count()?;
    let mut endpoints = Vec::with_capacity(count);
    for _ in 0..count {
        endpoints.push(read_endpoint(&mut decoded.reader)?);
    }
    decoded.reader.finish()?;
    Ok(endpoints)
}

#[derive(Debug, Clone, PartialEq)]
enum TestValue {
    Bool(bool),
    Int16(i16),
    Int32(i32),
    Float(f32),
    Byte(u8),
    UInt32(u32),
    Double(f64),
    DateTime(i64),
    NodeId(NodeId),
    QualifiedName(u16, String),
    LocalizedText(String),
    StringArray(Vec<String>),
    Int32Array(Vec<i32>),
}

fn read_variant(reader: &mut Reader<'_>) -> Result<TestValue> {
    let type_id = reader.u8()?;
    Ok(match type_id {
        1 => TestValue::Bool(reader.bool()?),
        3 => TestValue::Byte(reader.u8()?),
        4 => TestValue::Int16(reader.u16()? as i16),
        6 => TestValue::Int32(reader.i32()?),
        7 => TestValue::UInt32(reader.u32()?),
        10 => TestValue::Float(f32::from_bits(reader.u32()?)),
        11 => TestValue::Double(reader.f64()?),
        13 => TestValue::DateTime(reader.i64()?),
        17 => TestValue::NodeId(reader.node_id()?),
        20 => {
            let namespace = reader.u16()?;
            let name = reader.string()?;
            TestValue::QualifiedName(namespace, name)
        }
        21 => TestValue::LocalizedText(read_localized_text(reader)?),
        0x86 => {
            let count = reader.count()?;
            let mut values = Vec::with_capacity(count);
            for _ in 0..count {
                values.push(reader.i32()?);
            }
            TestValue::Int32Array(values)
        }
        0x8C => {
            let count = reader.count()?;
            let mut values = Vec::with_capacity(count);
            for _ in 0..count {
                values.push(reader.string()?);
            }
            TestValue::StringArray(values)
        }
        other => bail!("tipo Variant inesperado: {other}"),
    })
}

#[derive(Debug, Clone)]
struct DataValueView {
    value: Option<TestValue>,
    status: u32,
    source_timestamp: Option<i64>,
    server_timestamp: Option<i64>,
}

fn read_data_value(reader: &mut Reader<'_>) -> Result<DataValueView> {
    let mask = reader.u8()?;
    let value = if mask & 0x01 != 0 {
        Some(read_variant(reader)?)
    } else {
        None
    };
    let status = if mask & 0x02 != 0 {
        reader.u32()?
    } else {
        STATUS_GOOD
    };
    let source_timestamp = if mask & 0x04 != 0 {
        Some(reader.i64()?)
    } else {
        None
    };
    if mask & 0x10 != 0 {
        let _ = reader.u16()?;
    }
    let server_timestamp = if mask & 0x08 != 0 {
        Some(reader.i64()?)
    } else {
        None
    };
    if mask & 0x20 != 0 {
        let _ = reader.u16()?;
    }
    Ok(DataValueView {
        value,
        status,
        source_timestamp,
        server_timestamp,
    })
}

async fn read_attributes(
    client: &mut Client,
    token: &NodeId,
    timestamps: u32,
    items: &[(NodeId, u32)],
) -> Result<Vec<DataValueView>> {
    let chunk = client
        .send_message(protocol::SERVICE_READ_REQUEST, |writer| {
            request_header(writer, token, 20);
            writer.f64(0.0);
            writer.u32(timestamps);
            writer.i32(i32::try_from(items.len()).unwrap_or(i32::MAX));
            for (node, attribute) in items {
                writer.node_id(node);
                writer.u32(*attribute);
                writer.string("");
                writer.qualified_name(0, "");
            }
        })
        .await?;
    let mut decoded = decode_msg(&chunk)?;
    if decoded.status != STATUS_GOOD {
        bail!("Read falhou: 0x{:08x}", decoded.status);
    }
    if decoded.service_id != protocol::SERVICE_READ_RESPONSE {
        bail!("resposta inesperada de Read");
    }
    let count = decoded.reader.count()?;
    if count != items.len() {
        bail!("quantidade de resultados diverge");
    }
    let mut results = Vec::with_capacity(count);
    for _ in 0..count {
        results.push(read_data_value(&mut decoded.reader)?);
    }
    let _diagnostics = decoded.reader.count()?;
    decoded.reader.finish()?;
    Ok(results)
}

struct ReferenceView {
    reference_type: Option<NodeId>,
    is_forward: bool,
    node_id: Option<NodeId>,
    browse_name: (u16, String),
    display_name: String,
    node_class: u32,
    type_definition: Option<NodeId>,
}

struct BrowseResultView {
    status: u32,
    continuation: Option<Vec<u8>>,
    references: Vec<ReferenceView>,
}

fn read_reference(reader: &mut Reader<'_>, result_mask: u32) -> Result<ReferenceView> {
    let reference_type = if result_mask & 0x01 != 0 {
        Some(reader.node_id()?)
    } else {
        let _ = reader.node_id()?;
        None
    };
    let is_forward = reader.bool()?;
    let node_id = if result_mask & 0x04 != 0 {
        Some(reader.node_id()?)
    } else {
        let _ = reader.node_id()?;
        None
    };
    let browse_name = reader.qualified_name()?;
    let display_name = read_localized_text(reader)?;
    let node_class = reader.u32()?;
    let type_definition = if result_mask & 0x20 != 0 {
        Some(reader.node_id()?)
    } else {
        let _ = reader.node_id()?;
        None
    };
    Ok(ReferenceView {
        reference_type,
        is_forward,
        node_id,
        browse_name,
        display_name,
        node_class,
        type_definition,
    })
}

fn read_browse_result(reader: &mut Reader<'_>, result_mask: u32) -> Result<BrowseResultView> {
    let status = reader.u32()?;
    let continuation = reader.byte_string_opt()?.map(<[u8]>::to_vec);
    let count = reader.count()?;
    let mut references = Vec::with_capacity(count);
    for _ in 0..count {
        references.push(read_reference(reader, result_mask)?);
    }
    Ok(BrowseResultView {
        status,
        continuation,
        references,
    })
}

#[allow(clippy::too_many_arguments)]
async fn browse(
    client: &mut Client,
    token: &NodeId,
    node: &NodeId,
    direction: u32,
    reference_type: &NodeId,
    include_subtypes: bool,
    node_class_mask: u32,
    result_mask: u32,
    max_references: u32,
) -> Result<BrowseResultView> {
    let chunk = client
        .send_message(protocol::SERVICE_BROWSE_REQUEST, |writer| {
            request_header(writer, token, 21);
            writer.node_id(&NodeId::TwoByte(0));
            writer.i64(0);
            writer.u32(0);
            writer.u32(max_references);
            writer.i32(1);
            write_browse_description(
                writer,
                node,
                direction,
                reference_type,
                include_subtypes,
                node_class_mask,
                result_mask,
            );
        })
        .await?;
    let mut decoded = decode_msg(&chunk)?;
    if decoded.status != STATUS_GOOD {
        bail!("Browse falhou: 0x{:08x}", decoded.status);
    }
    if decoded.service_id != protocol::SERVICE_BROWSE_RESPONSE {
        bail!("resposta inesperada de Browse");
    }
    let count = decoded.reader.count()?;
    if count != 1 {
        bail!("esperado um resultado de Browse");
    }
    let result = read_browse_result(&mut decoded.reader, result_mask)?;
    let diagnostics = decoded.reader.count()?;
    if diagnostics != 0 {
        bail!("diagnósticos inesperados");
    }
    decoded.reader.finish()?;
    Ok(result)
}

async fn browse_next(
    client: &mut Client,
    token: &NodeId,
    release: bool,
    points: &[Option<&[u8]>],
) -> Result<Vec<BrowseResultView>> {
    let chunk = client
        .send_message(protocol::SERVICE_BROWSE_NEXT_REQUEST, |writer| {
            request_header(writer, token, 22);
            writer.bool(release);
            writer.i32(i32::try_from(points.len()).unwrap_or(i32::MAX));
            for point in points {
                match point {
                    Some(bytes) => writer.byte_string(bytes),
                    None => writer.null_byte_string(),
                }
            }
        })
        .await?;
    let mut decoded = decode_msg(&chunk)?;
    if decoded.status != STATUS_GOOD {
        bail!("BrowseNext falhou: 0x{:08x}", decoded.status);
    }
    let count = decoded.reader.count()?;
    let mut results = Vec::with_capacity(count);
    for _ in 0..count {
        results.push(read_browse_result(&mut decoded.reader, 63)?);
    }
    let diagnostics = decoded.reader.count()?;
    if diagnostics != 0 {
        bail!("diagnósticos inesperados");
    }
    decoded.reader.finish()?;
    Ok(results)
}

fn standard(id: u32) -> NodeId {
    NodeId::numeric(0, id)
}

fn tag_node(name: &str) -> NodeId {
    NodeId::string(NAMESPACE_INDEX, name)
}

#[test]
fn protocol_roundtrips_node_ids_chunks_and_variants() -> Result<()> {
    let mut writer = Writer::new();
    writer.node_id(&NodeId::TwoByte(85));
    writer.node_id(&NodeId::numeric(0, 449));
    writer.node_id(&tag_node("Sobrecarga"));
    writer.node_id(&NodeId::Numeric {
        namespace: 2,
        id: 70_000,
    });
    let bytes = writer.into_bytes();
    let mut reader = Reader::new(&bytes);
    assert_eq!(reader.node_id()?, NodeId::TwoByte(85));
    assert_eq!(reader.node_id()?, NodeId::numeric(0, 449));
    assert_eq!(reader.node_id()?, tag_node("Sobrecarga"));
    assert_eq!(
        reader.node_id()?,
        NodeId::Numeric {
            namespace: 2,
            id: 70_000
        }
    );
    reader.finish()?;

    // Equivalent numeric encodings are canonicalized to the shortest form.
    let mut equivalent = Writer::new();
    equivalent.node_id(&NodeId::FourByte {
        namespace: 0,
        id: 85,
    });
    equivalent.node_id(&NodeId::Numeric {
        namespace: 0,
        id: 85,
    });
    equivalent.node_id(&NodeId::Numeric {
        namespace: 1,
        id: 1,
    });
    equivalent.node_id(&NodeId::FourByte {
        namespace: 0,
        id: 2254,
    });
    let mut reader = Reader::new(equivalent.as_slice());
    assert_eq!(reader.node_id()?, NodeId::TwoByte(85));
    assert_eq!(reader.node_id()?, NodeId::TwoByte(85));
    assert_eq!(reader.node_id()?, map::CLPSIM_FOLDER);
    assert_eq!(reader.node_id()?, NodeId::numeric(0, 2254));
    reader.finish()?;

    let frame =
        protocol::encode_chunk(MSG_HEL, CHUNK_FINAL, b"abc").ok_or_else(|| anyhow!("frame"))?;
    assert_eq!(&frame[..4], b"HELF");
    assert_eq!(
        u32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]]),
        11
    );

    let mut variant = Writer::new();
    variant.variant(&protocol::Variant::Boolean(true));
    variant.variant(&protocol::Variant::Int16(-7));
    variant.variant(&protocol::Variant::Int32(123_456));
    variant.variant(&protocol::Variant::Float(2.5));
    variant.variant(&protocol::Variant::StringArray(vec![
        "a".into(),
        "b".into(),
    ]));
    let encoded = variant.into_bytes();
    let mut reader = Reader::new(&encoded);
    assert_eq!(read_variant(&mut reader)?, TestValue::Bool(true));
    assert_eq!(read_variant(&mut reader)?, TestValue::Int16(-7));
    assert_eq!(read_variant(&mut reader)?, TestValue::Int32(123_456));
    assert_eq!(read_variant(&mut reader)?, TestValue::Float(2.5));
    assert_eq!(
        read_variant(&mut reader)?,
        TestValue::StringArray(vec!["a".into(), "b".into()])
    );
    reader.finish()?;
    assert_eq!(datetime_from_ms(0), protocol::UA_EPOCH_1970);
    assert_eq!(datetime_from_ms(1), protocol::UA_EPOCH_1970 + 10_000);
    Ok(())
}

#[tokio::test]
async fn handshake_endpoints_session_browse_and_read_tags() -> Result<()> {
    let project = test_project()?;
    let (address, device) = start_server(&project, false, Limits::default()).await?;
    let endpoint_url = format!("opc.tcp://{address}");
    let mut client = Client::connect(address).await?;
    let ack = client.hel(&endpoint_url).await?;
    assert_eq!(ack.kind, "ACK");
    let mut ack_reader = Reader::new(&ack.payload);
    assert_eq!(ack_reader.u32()?, 0);
    assert!(ack_reader.u32()? >= 8192);
    assert!(ack_reader.u32()? >= 8192);
    assert_eq!(u64::from(ack_reader.u32()?), 64 * 1024);
    assert_eq!(ack_reader.u32()?, 0);
    ack_reader.finish()?;

    let opn_chunk = client
        .opn(SECURITY_POLICY_NONE, protocol::SECURITY_MODE_NONE, 0, 0)
        .await?;
    let opn = parse_opn(&opn_chunk)?;
    assert_eq!(opn.status, STATUS_GOOD);
    assert_eq!(opn.policy, SECURITY_POLICY_NONE);
    assert_ne!(opn.channel, 0);
    assert_eq!(opn.token, 1);
    client.channel = opn.channel;
    client.token = opn.token;

    let endpoints = get_endpoints(&mut client, &endpoint_url).await?;
    assert_eq!(endpoints.len(), 1);
    let endpoint = &endpoints[0];
    assert_eq!(endpoint.endpoint_url, endpoint_url);
    assert_eq!(endpoint.application_uri, protocol::APPLICATION_URI);
    assert_eq!(endpoint.application_name, protocol::APPLICATION_NAME);
    assert_eq!(endpoint.application_type, 0);
    assert_eq!(endpoint.security_mode, protocol::SECURITY_MODE_NONE);
    assert_eq!(endpoint.security_policy, SECURITY_POLICY_NONE);
    assert_eq!(
        endpoint.user_policies,
        vec![(USER_TOKEN_POLICY_ID.to_owned(), 0)]
    );
    assert_eq!(endpoint.transport_profile, TRANSPORT_PROFILE_URI);
    assert_eq!(endpoint.security_level, 0);

    let session = create_session(&mut client, address).await?;
    assert!(matches!(session.session_id, NodeId::String { .. }));
    assert_eq!(session.revised_timeout, 60_000.0);
    assert_eq!(session.endpoints.len(), 1);
    assert_eq!(session.endpoints[0].endpoint_url, endpoint_url);
    assert!(session.max_request_size >= 1024);

    // Before ActivateSession a Read is refused with the session-specific status.
    let chunk = client
        .send_message(protocol::SERVICE_READ_REQUEST, |writer| {
            request_header(writer, &session.token, 12);
            writer.f64(0.0);
            writer.u32(3);
            writer.i32(0);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_SESSION_NOT_ACTIVATED);
    assert_eq!(decoded.request_handle, 12);

    activate_session(&mut client, &session.token).await?;

    // Objects -> clpsim folder.
    let objects = browse(
        &mut client,
        &session.token,
        &map::OBJECTS_FOLDER,
        0,
        &standard(33),
        true,
        0,
        63,
        0,
    )
    .await?;
    assert_eq!(objects.status, STATUS_GOOD);
    assert!(objects.continuation.is_none());
    assert_eq!(objects.references.len(), 1);
    let folder = &objects.references[0];
    assert_eq!(folder.reference_type, Some(standard(35)));
    assert!(folder.is_forward);
    assert_eq!(folder.node_id, Some(map::CLPSIM_FOLDER.clone()));
    assert_eq!(folder.browse_name, (NAMESPACE_INDEX, "clpsim".into()));
    assert_eq!(folder.display_name, "clpsim");
    assert_eq!(folder.node_class, 1);
    assert_eq!(folder.type_definition, Some(standard(61)));

    // The folder lists every scalar tag, including the custom ones.
    let listing = browse(
        &mut client,
        &session.token,
        &map::CLPSIM_FOLDER,
        0,
        &standard(33),
        true,
        0,
        63,
        0,
    )
    .await?;
    assert_eq!(listing.status, STATUS_GOOD);
    assert!(listing.continuation.is_none());
    let names: Vec<_> = listing
        .references
        .iter()
        .map(|reference| reference.browse_name.1.as_str())
        .collect();
    for expected in [
        "FLAG", "COUNT", "TOTAL", "LEVEL", "DELAY", "LAMP", "START", "KM",
    ] {
        assert!(
            names.contains(&expected),
            "tag {expected} ausente em {names:?}"
        );
    }
    for reference in &listing.references {
        assert_eq!(reference.reference_type, Some(standard(35)));
        assert!(reference.is_forward);
        assert_eq!(reference.node_class, 2);
        assert_eq!(reference.type_definition, Some(standard(63)));
    }

    // Plain filters: node class mask, inverse direction and subtype handling.
    let only_variables = browse(
        &mut client,
        &session.token,
        &map::CLPSIM_FOLDER,
        0,
        &standard(33),
        true,
        0x02,
        63,
        0,
    )
    .await?;
    assert_eq!(only_variables.references.len(), listing.references.len());
    let inverse = browse(
        &mut client,
        &session.token,
        &tag_node("FLAG"),
        1,
        &standard(33),
        true,
        0,
        63,
        0,
    )
    .await?;
    assert_eq!(inverse.references.len(), 1);
    assert!(!inverse.references[0].is_forward);
    assert_eq!(
        inverse.references[0].node_id,
        Some(map::CLPSIM_FOLDER.clone())
    );
    let strict = browse(
        &mut client,
        &session.token,
        &map::OBJECTS_FOLDER,
        0,
        &standard(33),
        false,
        0,
        63,
        0,
    )
    .await?;
    assert!(strict.references.is_empty());

    // Populate every tag type in memory and read it back through Read.
    set_memory(&device, "FLAG", Value::Bool(true))?;
    set_memory(&device, "COUNT", Value::Int(123))?;
    set_memory(&device, "TOTAL", Value::DInt(123_456))?;
    set_memory(&device, "LEVEL", Value::Real(2.5))?;
    set_memory(&device, "DELAY", Value::Time(1_500))?;

    let items = vec![
        (tag_node("FLAG"), 13),
        (tag_node("COUNT"), 13),
        (tag_node("TOTAL"), 13),
        (tag_node("LEVEL"), 13),
        (tag_node("DELAY"), 13),
        (tag_node("FLAG"), 14),
        (tag_node("COUNT"), 14),
        (tag_node("TOTAL"), 14),
        (tag_node("LEVEL"), 14),
        (tag_node("DELAY"), 14),
        (tag_node("FLAG"), 15),
        (tag_node("FLAG"), 17),
        (tag_node("FLAG"), 18),
        (tag_node("FLAG"), 4),
        (tag_node("FLAG"), 3),
        (tag_node("FLAG"), 5),
        (standard(2255), 13),
        (standard(2259), 13),
    ];
    let results = read_attributes(&mut client, &session.token, 3, &items).await?;
    for result in &results {
        assert_eq!(result.status, STATUS_GOOD);
        assert!(result.source_timestamp.is_none());
        assert!(result.server_timestamp.is_none());
    }
    assert_eq!(results[0].value, Some(TestValue::Bool(true)));
    assert_eq!(results[1].value, Some(TestValue::Int16(123)));
    assert_eq!(results[2].value, Some(TestValue::Int32(123_456)));
    assert_eq!(results[3].value, Some(TestValue::Float(2.5)));
    assert_eq!(results[4].value, Some(TestValue::Int32(1_500)));
    assert_eq!(results[5].value, Some(TestValue::NodeId(standard(1))));
    assert_eq!(results[6].value, Some(TestValue::NodeId(standard(4))));
    assert_eq!(results[7].value, Some(TestValue::NodeId(standard(6))));
    assert_eq!(results[8].value, Some(TestValue::NodeId(standard(10))));
    assert_eq!(results[9].value, Some(TestValue::NodeId(standard(6))));
    assert_eq!(results[10].value, Some(TestValue::Int32(-1)));
    assert_eq!(results[11].value, Some(TestValue::Byte(1)));
    assert_eq!(results[12].value, Some(TestValue::Byte(1)));
    assert_eq!(
        results[13].value,
        Some(TestValue::LocalizedText("FLAG".into()))
    );
    assert_eq!(
        results[14].value,
        Some(TestValue::QualifiedName(NAMESPACE_INDEX, "FLAG".into()))
    );
    assert_eq!(
        results[15].value,
        Some(TestValue::LocalizedText(String::new()))
    );
    assert_eq!(
        results[16].value,
        Some(TestValue::StringArray(vec![
            "http://opcfoundation.org/UA/".into(),
            protocol::NAMESPACE_URI.into()
        ]))
    );
    assert_eq!(results[17].value, Some(TestValue::Int32(0)));

    // Timestamps requested: Both returns the deterministic virtual time.
    let timed = read_attributes(&mut client, &session.token, 2, &[(tag_node("FLAG"), 13)]).await?;
    assert_eq!(timed[0].value, Some(TestValue::Bool(true)));
    assert!(timed[0].source_timestamp.is_some());
    assert_eq!(timed[0].source_timestamp, timed[0].server_timestamp);
    let now_ms = device
        .with_sim(|sim| sim.now_ms)
        .ok_or_else(|| anyhow!("simulação indisponível"))?;
    assert!(
        timed[0]
            .source_timestamp
            .is_some_and(|timestamp| timestamp >= datetime_from_ms(now_ms.saturating_sub(200)))
    );

    // Per-item errors do not fail the whole Read.
    let errors = read_attributes(
        &mut client,
        &session.token,
        3,
        &[
            (standard(9999), 13),
            (tag_node("FLAG"), 99),
            (tag_node("FLAG"), 13),
        ],
    )
    .await?;
    assert_eq!(errors[0].status, STATUS_BAD_NODE_ID_UNKNOWN);
    assert_eq!(errors[1].status, STATUS_BAD_ATTRIBUTE_ID_INVALID);
    assert_eq!(errors[2].status, STATUS_GOOD);

    // Type definition targets are readable as simple type nodes.
    let types = read_attributes(
        &mut client,
        &session.token,
        3,
        &[
            (standard(61), 2),
            (standard(61), 8),
            (standard(63), 2),
            (standard(63), 4),
        ],
    )
    .await?;
    assert_eq!(types[0].value, Some(TestValue::Int32(8)));
    assert_eq!(types[1].value, Some(TestValue::Bool(false)));
    assert_eq!(types[2].value, Some(TestValue::Int32(16)));
    assert_eq!(
        types[3].value,
        Some(TestValue::LocalizedText("BaseDataVariableType".into()))
    );
    let type_browse = browse(
        &mut client,
        &session.token,
        &standard(61),
        0,
        &standard(31),
        true,
        0,
        63,
        0,
    )
    .await?;
    assert_eq!(type_browse.status, STATUS_GOOD);
    assert!(type_browse.references.is_empty());

    // Index range and data encoding are rejected on scalar tags.
    let chunk = client
        .send_message(protocol::SERVICE_READ_REQUEST, |writer| {
            request_header(writer, &session.token, 23);
            writer.f64(0.0);
            writer.u32(3);
            writer.i32(1);
            writer.node_id(&tag_node("FLAG"));
            writer.u32(13);
            writer.string("0");
            writer.qualified_name(0, "");
        })
        .await?;
    let mut decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.status, STATUS_GOOD);
    assert_eq!(decoded.reader.count()?, 1);
    assert_eq!(
        read_data_value(&mut decoded.reader)?.status,
        STATUS_BAD_INDEX_RANGE_INVALID
    );
    let chunk = client
        .send_message(protocol::SERVICE_READ_REQUEST, |writer| {
            request_header(writer, &session.token, 24);
            writer.f64(0.0);
            writer.u32(3);
            writer.i32(1);
            writer.node_id(&tag_node("FLAG"));
            writer.u32(13);
            writer.string("");
            writer.qualified_name(0, "Default Binary");
        })
        .await?;
    let mut decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.status, STATUS_GOOD);
    assert_eq!(decoded.reader.count()?, 1);
    assert_eq!(
        read_data_value(&mut decoded.reader)?.status,
        STATUS_BAD_DATA_ENCODING_UNSUPPORTED
    );

    // Service-level validation errors.
    let chunk = client
        .send_message(protocol::SERVICE_READ_REQUEST, |writer| {
            request_header(writer, &session.token, 25);
            writer.f64(0.0);
            writer.u32(4);
            writer.i32(0);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_TIMESTAMPS_TO_RETURN_INVALID);
    let chunk = client
        .send_message(protocol::SERVICE_READ_REQUEST, |writer| {
            request_header(writer, &session.token, 26);
            writer.f64(0.0);
            writer.u32(3);
            writer.i32(0);
        })
        .await?;
    assert_eq!(decode_msg(&chunk)?.status, STATUS_BAD_NOTHING_TO_DO);
    let tail = {
        let mut bytes = Writer::new();
        request_header(&mut bytes, &session.token, 27);
        bytes.f64(0.0);
        bytes.u32(3);
        bytes.i32(1025);
        bytes.into_bytes()
    };
    let chunk = client
        .send_raw_message(protocol::SERVICE_READ_REQUEST, &tail)
        .await?;
    assert_eq!(decode_msg(&chunk)?.status, STATUS_BAD_TOO_MANY_OPERATIONS);

    close_session(&mut client, &session.token).await?;
    let chunk = client
        .send_message(protocol::SERVICE_READ_REQUEST, |writer| {
            request_header(writer, &session.token, 28);
            writer.f64(0.0);
            writer.u32(3);
            writer.i32(0);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_SESSION_ID_INVALID);

    // CloseSecureChannel ends the connection without a response.
    let mut clo = Writer::new();
    clo.u32(client.channel);
    clo.u32(client.token);
    clo.u32(client.sequence.wrapping_add(1));
    clo.u32(client.request_id.wrapping_add(1));
    clo.node_id(&NodeId::numeric(
        0,
        protocol::SERVICE_CLOSE_SECURE_CHANNEL_REQUEST,
    ));
    request_header(&mut clo, &NodeId::TwoByte(0), 29);
    send_chunk(&mut client.stream, MSG_CLO, clo.as_slice()).await?;
    let mut byte = [0_u8; 1];
    let closed = timeout(TIMEOUT, client.stream.read(&mut byte)).await;
    assert!(
        matches!(closed, Ok(Ok(0))),
        "conexão não fechou após CLO: {closed:?}"
    );
    Ok(())
}

#[tokio::test]
async fn browse_uses_continuation_points_and_browse_next() -> Result<()> {
    let mut project = test_project()?;
    for index in 0..70 {
        let address = format!("M{}.{}", 20 + index / 8, index % 8);
        project.tags.insert(format!("EXTRA{index:02}"), address);
    }
    let (address, _device) = start_server(&project, false, Limits::default()).await?;
    let (mut client, token) = open_session(address).await?;

    // First page carries the continuation point when the requested maximum is small.
    let first = browse(
        &mut client,
        &token,
        &map::CLPSIM_FOLDER,
        0,
        &standard(33),
        true,
        0,
        63,
        10,
    )
    .await?;
    assert_eq!(first.status, STATUS_GOOD);
    assert_eq!(first.references.len(), 10);
    let first_continuation = first
        .continuation
        .clone()
        .ok_or_else(|| anyhow!("continuation point missing"))?;

    let mut names: Vec<String> = first
        .references
        .iter()
        .map(|reference| reference.browse_name.1.clone())
        .collect();
    let mut continuation = Some(first_continuation.clone());
    let mut pages = 1;
    while let Some(point) = continuation {
        let results = browse_next(&mut client, &token, false, &[Some(point.as_slice())]).await?;
        assert_eq!(results.len(), 1);
        let result = &results[0];
        assert_eq!(result.status, STATUS_GOOD);
        assert!(result.references.len() <= 10);
        for reference in &result.references {
            names.push(reference.browse_name.1.clone());
        }
        continuation = result.continuation.clone();
        pages += 1;
        if pages > 30 {
            bail!("BrowseNext não terminou");
        }
    }
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 70 + 13, "lista completa: {names:?}");
    for index in 0..70 {
        assert!(names.contains(&format!("EXTRA{index:02}")));
    }
    assert!(pages >= 8);

    // Release a fresh continuation point and verify it cannot be reused.
    let page = browse(
        &mut client,
        &token,
        &map::CLPSIM_FOLDER,
        0,
        &standard(33),
        true,
        0,
        63,
        5,
    )
    .await?;
    let point = page
        .continuation
        .ok_or_else(|| anyhow!("continuation point missing"))?;
    let released = browse_next(&mut client, &token, true, &[Some(point.as_slice())]).await?;
    assert_eq!(released[0].status, STATUS_GOOD);
    assert!(released[0].references.is_empty());
    let reused = browse_next(&mut client, &token, false, &[Some(point.as_slice())]).await?;
    assert_eq!(reused[0].status, STATUS_BAD_CONTINUATION_POINT_INVALID);
    let unknown = browse_next(&mut client, &token, false, &[Some(b"nope")]).await?;
    assert_eq!(unknown[0].status, STATUS_BAD_CONTINUATION_POINT_INVALID);
    let null_point = browse_next(&mut client, &token, false, &[None]).await?;
    assert_eq!(null_point[0].status, STATUS_BAD_CONTINUATION_POINT_INVALID);

    // BrowseNext validation.
    let chunk = client
        .send_message(protocol::SERVICE_BROWSE_NEXT_REQUEST, |writer| {
            request_header(writer, &token, 23);
            writer.bool(false);
            writer.i32(0);
        })
        .await?;
    assert_eq!(decode_msg(&chunk)?.status, STATUS_BAD_NOTHING_TO_DO);

    // Per-node browse errors and small masks.
    let unknown = browse(
        &mut client,
        &token,
        &standard(9999),
        0,
        &standard(33),
        true,
        0,
        63,
        0,
    )
    .await?;
    assert_eq!(unknown.status, STATUS_BAD_NODE_ID_UNKNOWN);
    assert!(unknown.references.is_empty());
    let bad_direction = browse(
        &mut client,
        &token,
        &map::CLPSIM_FOLDER,
        7,
        &standard(33),
        true,
        0,
        63,
        0,
    )
    .await?;
    assert_eq!(bad_direction.status, STATUS_BAD_BROWSE_DIRECTION_INVALID);
    let minimal = browse(
        &mut client,
        &token,
        &map::CLPSIM_FOLDER,
        0,
        &standard(33),
        true,
        0,
        0,
        0,
    )
    .await?;
    assert_eq!(minimal.status, STATUS_GOOD);
    assert_eq!(minimal.references.len(), protocol::MAX_BROWSE_REFERENCES);
    for reference in &minimal.references {
        assert!(reference.reference_type.is_none());
        assert!(!reference.is_forward);
        assert!(reference.node_id.is_none());
        assert_eq!(reference.browse_name, (0, String::new()));
        assert_eq!(reference.display_name, "");
        assert!(reference.type_definition.is_none());
    }
    // The server caps unsolicited pages too; drain its continuation point.
    let point = minimal
        .continuation
        .clone()
        .ok_or_else(|| anyhow!("expected capped page"))?;
    let next = browse_next(&mut client, &token, false, &[Some(point.as_slice())]).await?;
    assert_eq!(next[0].status, STATUS_GOOD);
    assert_eq!(
        next[0].references.len(),
        70 + 13 - protocol::MAX_BROWSE_REFERENCES
    );
    Ok(())
}

#[tokio::test]
async fn rejects_bad_security_channels_and_sessions() -> Result<()> {
    let project = test_project()?;
    let (address, _device) = start_server(&project, false, Limits::default()).await?;
    let endpoint_url = format!("opc.tcp://{address}");

    // OPN before HEL.
    let mut client = Client::connect(address).await?;
    let reply = client
        .opn(SECURITY_POLICY_NONE, protocol::SECURITY_MODE_NONE, 0, 0)
        .await?;
    assert_eq!(parse_err(&reply)?, STATUS_BAD_TCP_MESSAGE_TYPE_INVALID);

    // MSG before OPN.
    let mut client = Client::connect(address).await?;
    let ack = client.hel(&endpoint_url).await?;
    assert_eq!(ack.kind, "ACK");
    let chunk = client
        .send_message(protocol::SERVICE_GET_ENDPOINTS_REQUEST, |writer| {
            write_endpoint_request(writer, &NodeId::TwoByte(0), 1, &endpoint_url);
        })
        .await?;
    assert_eq!(parse_err(&chunk)?, STATUS_BAD_TCP_SECURE_CHANNEL_UNKNOWN);

    // Unsupported security policy.
    let mut client = Client::connect(address).await?;
    assert_eq!(client.hel(&endpoint_url).await?.kind, "ACK");
    let reply = client
        .opn(
            "http://opcfoundation.org/UA/SecurityPolicy#Basic256Sha256",
            protocol::SECURITY_MODE_NONE,
            0,
            0,
        )
        .await?;
    assert_eq!(parse_err(&reply)?, STATUS_BAD_SECURITY_POLICY_REJECTED);

    // Unsupported security mode.
    let mut client = Client::connect(address).await?;
    assert_eq!(client.hel(&endpoint_url).await?.kind, "ACK");
    let reply = client.opn(SECURITY_POLICY_NONE, 2, 0, 0).await?;
    assert_eq!(parse_err(&reply)?, STATUS_BAD_SECURITY_MODE_REJECTED);

    // Wrong security mode on OpenSecureChannel.
    let mut client = Client::connect(address).await?;
    assert_eq!(client.hel(&endpoint_url).await?.kind, "ACK");
    let reply = client.opn(SECURITY_POLICY_NONE, 3, 0, 0).await?;
    assert_eq!(parse_err(&reply)?, STATUS_BAD_SECURITY_MODE_REJECTED);

    // Renew on an unknown channel is refused.
    let mut client = Client::connect(address).await?;
    assert_eq!(client.hel(&endpoint_url).await?.kind, "ACK");
    let reply = client
        .opn(SECURITY_POLICY_NONE, protocol::SECURITY_MODE_NONE, 1, 0)
        .await?;
    assert_eq!(parse_err(&reply)?, STATUS_BAD_TCP_SECURE_CHANNEL_UNKNOWN);

    // Valid channel: unknown service returns ServiceFault echoing the handle.
    let mut client = Client::connect_ready(address).await?;
    let chunk = client
        .send_message(9999, |writer| {
            request_header(writer, &NodeId::TwoByte(0), 42);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_SERVICE_UNSUPPORTED);
    assert_eq!(decoded.request_handle, 42);

    // Missing RequestHeader becomes BadRequestHeaderInvalid.
    let chunk = client
        .send_raw_message(protocol::SERVICE_READ_REQUEST, &[])
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_REQUEST_HEADER_INVALID);

    // Non-anonymous user token is refused during ActivateSession.
    let session = create_session(&mut client, address).await?;
    let chunk = client
        .send_message(protocol::SERVICE_ACTIVATE_SESSION_REQUEST, |writer| {
            request_header(writer, &session.token, 13);
            write_signature_data_empty(writer);
            writer.i32(0);
            writer.i32(0);
            let mut identity = Writer::new();
            identity.string("admin");
            writer.node_id(&NodeId::numeric(0, 322));
            writer.u8(1);
            writer.byte_string(identity.as_slice());
            write_signature_data_empty(writer);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_IDENTITY_TOKEN_INVALID);

    // A malformed session token on CloseSession is reported.
    let chunk = client
        .send_message(protocol::SERVICE_CLOSE_SESSION_REQUEST, |writer| {
            request_header(writer, &tag_node("nope"), 14);
            writer.bool(true);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.status, STATUS_BAD_SESSION_ID_INVALID);

    // Wrong channel/token on MSG yields ERR and closes the connection.
    let mut wrong = Client::connect_ready(address).await?;
    wrong.channel = wrong.channel.wrapping_add(100);
    let endpoint_fault = wrong
        .send_message(protocol::SERVICE_GET_ENDPOINTS_REQUEST, |writer| {
            write_endpoint_request(writer, &NodeId::TwoByte(0), 1, &endpoint_url);
        })
        .await?;
    assert_eq!(
        parse_err(&endpoint_fault)?,
        STATUS_BAD_TCP_SECURE_CHANNEL_UNKNOWN
    );

    let mut wrong = Client::connect_ready(address).await?;
    wrong.token = wrong.token.wrapping_add(100);
    let token_fault = wrong
        .send_message(protocol::SERVICE_GET_ENDPOINTS_REQUEST, |writer| {
            write_endpoint_request(writer, &NodeId::TwoByte(0), 1, &endpoint_url);
        })
        .await?;
    assert_eq!(
        parse_err(&token_fault)?,
        protocol::STATUS_BAD_SECURE_CHANNEL_TOKEN_UNKNOWN
    );

    // Session closed by disconnect releases its slot.
    let session = create_session(&mut client, address).await?;
    assert!(!session.token.is_null());
    let mut second = Client::connect_ready(address).await?;
    let second_session = create_session(&mut second, address).await?;
    assert_ne!(session.token, second_session.token);
    Ok(())
}

#[tokio::test]
async fn limits_and_malformed_transport_frames() -> Result<()> {
    let project = test_project()?;

    // HEL validation errors.
    let (address, _device) = start_server(&project, false, Limits::default()).await?;
    let mut client = Client::connect(address).await?;
    let mut hel = Writer::new();
    hel.u32(1);
    hel.u32(65_535);
    hel.u32(65_535);
    hel.u32(0);
    hel.u32(0);
    hel.string("opc.tcp://localhost:4840");
    send_chunk(&mut client.stream, MSG_HEL, hel.as_slice()).await?;
    assert_eq!(
        parse_err(&read_chunk(&mut client.stream).await?)?,
        STATUS_BAD_PROTOCOL_VERSION_UNSUPPORTED
    );

    let mut client = Client::connect(address).await?;
    let mut hel = Writer::new();
    hel.u32(0);
    hel.u32(1024);
    hel.u32(65_535);
    hel.u32(0);
    hel.u32(0);
    hel.string("opc.tcp://localhost:4840");
    send_chunk(&mut client.stream, MSG_HEL, hel.as_slice()).await?;
    assert_eq!(
        parse_err(&read_chunk(&mut client.stream).await?)?,
        STATUS_BAD_TCP_NOT_ENOUGH_RESOURCES
    );

    let mut client = Client::connect(address).await?;
    let huge_endpoint = "x".repeat(5000);
    let mut hel = Writer::new();
    hel.u32(0);
    hel.u32(65_535);
    hel.u32(65_535);
    hel.u32(0);
    hel.u32(0);
    hel.string(&huge_endpoint);
    send_chunk(&mut client.stream, MSG_HEL, hel.as_slice()).await?;
    assert_eq!(
        parse_err(&read_chunk(&mut client.stream).await?)?,
        STATUS_BAD_TCP_ENDPOINT_URL_INVALID
    );

    // Unknown message type and non-final chunk are rejected by the transport.
    let mut client = Client::connect(address).await?;
    send_chunk(&mut client.stream, *b"XYZ", b"data").await?;
    assert_eq!(
        parse_err(&read_chunk(&mut client.stream).await?)?,
        STATUS_BAD_TCP_MESSAGE_TYPE_INVALID
    );
    let mut client = Client::connect(address).await?;
    let frame = protocol::encode_chunk(MSG_HEL, b'C', b"data").ok_or_else(|| anyhow!("frame"))?;
    timeout(TIMEOUT, client.stream.write_all(&frame)).await??;
    assert_eq!(
        parse_err(&read_chunk(&mut client.stream).await?)?,
        STATUS_BAD_TCP_MESSAGE_TYPE_INVALID
    );

    // Oversized message is rejected before allocation.
    let (small_address, _device) = start_server(
        &project,
        false,
        Limits {
            max_message_size: 512,
            ..Limits::default()
        },
    )
    .await?;
    let mut client = Client::connect(small_address).await?;
    let endpoint = format!("opc.tcp://{small_address}");
    assert_eq!(client.hel(&endpoint).await?.kind, "ACK");
    let mut oversized = vec![0_u8; 600];
    oversized[..4].copy_from_slice(b"MSGF");
    let size = u32::try_from(oversized.len()).unwrap_or(0);
    oversized[4..8].copy_from_slice(&size.to_le_bytes());
    timeout(TIMEOUT, client.stream.write_all(&oversized)).await??;
    assert_eq!(
        parse_err(&read_chunk(&mut client.stream).await?)?,
        STATUS_BAD_TCP_MESSAGE_TOO_LARGE
    );

    // Session cap: one session at a time, and closing frees the slot.
    let (session_address, _device) = start_server(
        &project,
        false,
        Limits {
            max_sessions: 1,
            ..Limits::default()
        },
    )
    .await?;
    let mut client = Client::connect_ready(session_address).await?;
    let first = create_session(&mut client, session_address).await?;
    let chunk = client
        .send_message(protocol::SERVICE_CREATE_SESSION_REQUEST, |writer| {
            write_create_session_request(writer, &format!("opc.tcp://{session_address}"), 50);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_TOO_MANY_SESSIONS);
    close_session(&mut client, &first.token).await?;
    let second = create_session(&mut client, session_address).await?;
    assert_ne!(first.token, second.token);

    // Connection cap: the extra client is dropped and a slot reopens after disconnect.
    let (connection_address, _device) = start_server(
        &project,
        false,
        Limits {
            max_connections: 1,
            ..Limits::default()
        },
    )
    .await?;
    let mut first = Client::connect(connection_address).await?;
    let endpoint = format!("opc.tcp://{connection_address}");
    assert_eq!(first.hel(&endpoint).await?.kind, "ACK");
    let mut extra = Client::connect(connection_address).await?;
    let dropped = extra.hel(&endpoint).await;
    assert!(dropped.is_err() || matches!(dropped, Ok(Chunk { ref kind, .. }) if kind == "ERR"));
    drop(first);
    let mut accepted = false;
    for _ in 0..40 {
        if let Ok(mut retry) = Client::connect(connection_address).await
            && let Ok(ack) = retry.hel(&endpoint).await
            && ack.kind == "ACK"
        {
            accepted = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(accepted, "conexão não foi liberada");

    // Rate limit closes a flooding connection and resets on a new connection.
    let (rate_address, _device) = start_server(
        &project,
        false,
        Limits {
            max_requests_per_second: 1,
            ..Limits::default()
        },
    )
    .await?;
    let mut client = Client::connect(rate_address).await?;
    let endpoint = format!("opc.tcp://{rate_address}");
    assert_eq!(client.hel(&endpoint).await?.kind, "ACK");
    let reply = client
        .opn(SECURITY_POLICY_NONE, protocol::SECURITY_MODE_NONE, 0, 0)
        .await?;
    assert_eq!(parse_err(&reply)?, STATUS_BAD_TCP_NOT_ENOUGH_RESOURCES);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let mut retry = Client::connect(rate_address).await?;
    let ack = retry.hel(&endpoint).await?;
    assert_eq!(ack.kind, "ACK");
    Ok(())
}

#[tokio::test]
async fn abrupt_disconnect_releases_sessions() -> Result<()> {
    let project = test_project()?;
    let (address, _device) = start_server(
        &project,
        false,
        Limits {
            max_sessions: 1,
            ..Limits::default()
        },
    )
    .await?;
    let mut client = Client::connect_ready(address).await?;
    let session = create_session(&mut client, address).await?;
    assert!(!session.token.is_null());
    drop(client);
    let mut accepted = false;
    for _ in 0..40 {
        if let Ok(mut retry) = Client::connect_ready(address).await
            && create_session(&mut retry, address).await.is_ok()
        {
            accepted = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(accepted, "sessão não foi liberada ao desconectar");
    Ok(())
}

enum TestWriteVariant {
    Null,
    Bool(bool),
    Int16(i16),
    Int32(i32),
    Float(f32),
    Double(f64),
    Int64(i64),
    Text(String),
    Int16Array(Vec<i16>),
    Int16ArrayWithDimensions(Vec<i16>),
}

impl TestWriteVariant {
    fn encode(&self, writer: &mut Writer) {
        match self {
            Self::Null => writer.u8(0),
            Self::Bool(value) => {
                writer.u8(1);
                writer.bool(*value);
            }
            Self::Int16(value) => {
                writer.u8(4);
                writer.i16(*value);
            }
            Self::Int32(value) => {
                writer.u8(6);
                writer.i32(*value);
            }
            Self::Float(value) => {
                writer.u8(10);
                writer.f32(*value);
            }
            Self::Double(value) => {
                writer.u8(11);
                writer.f64(*value);
            }
            Self::Int64(value) => {
                writer.u8(8);
                writer.i64(*value);
            }
            Self::Text(value) => {
                writer.u8(12);
                writer.string(value);
            }
            Self::Int16Array(values) => {
                writer.u8(0x80 | 4);
                writer.i32(i32::try_from(values.len()).unwrap_or(i32::MAX));
                for value in values {
                    writer.i16(*value);
                }
            }
            Self::Int16ArrayWithDimensions(values) => {
                writer.u8(0xC0 | 4);
                writer.i32(i32::try_from(values.len()).unwrap_or(i32::MAX));
                for value in values {
                    writer.i16(*value);
                }
                writer.i32(1);
                writer.i32(i32::try_from(values.len()).unwrap_or(i32::MAX));
            }
        }
    }
}

struct WriteInput {
    node: NodeId,
    attribute: u32,
    index_range: String,
    value: Option<TestWriteVariant>,
    with_metadata: bool,
}

impl WriteInput {
    fn value(tag: &str, value: TestWriteVariant) -> Self {
        Self::at(tag_node(tag), 13, Some(value))
    }

    fn at(node: NodeId, attribute: u32, value: Option<TestWriteVariant>) -> Self {
        Self {
            node,
            attribute,
            index_range: String::new(),
            value,
            with_metadata: false,
        }
    }

    fn range(mut self, range: &str) -> Self {
        self.index_range = range.to_owned();
        self
    }

    fn metadata(mut self) -> Self {
        self.with_metadata = true;
        self
    }

    fn encode(&self, writer: &mut Writer) {
        writer.node_id(&self.node);
        writer.u32(self.attribute);
        writer.string(&self.index_range);
        match &self.value {
            Some(value) if self.with_metadata => {
                writer.u8(0x3F);
                value.encode(writer);
                writer.u32(STATUS_BAD_NOT_WRITABLE);
                writer.i64(111);
                writer.u16(7);
                writer.i64(222);
                writer.u16(9);
            }
            Some(value) => {
                writer.u8(0x01);
                value.encode(writer);
            }
            None => writer.u8(0x00),
        }
    }
}

async fn write_values(
    client: &mut Client,
    token: &NodeId,
    items: &[WriteInput],
) -> Result<Vec<u32>> {
    let chunk = client
        .send_message(protocol::SERVICE_WRITE_REQUEST, |writer| {
            request_header(writer, token, 30);
            writer.i32(i32::try_from(items.len()).unwrap_or(i32::MAX));
            for item in items {
                item.encode(writer);
            }
        })
        .await?;
    let mut decoded = decode_msg(&chunk)?;
    if decoded.service_id != protocol::SERVICE_WRITE_RESPONSE || decoded.status != STATUS_GOOD {
        bail!(
            "Write falhou: serviço {} status 0x{:08x}",
            decoded.service_id,
            decoded.status
        );
    }
    let count = decoded.reader.count()?;
    if count != items.len() {
        bail!("quantidade de resultados de Write diverge");
    }
    let mut results = Vec::with_capacity(count);
    for _ in 0..count {
        results.push(decoded.reader.u32()?);
    }
    let diagnostics = decoded.reader.count()?;
    if diagnostics != 0 {
        bail!("diagnósticos inesperados em Write");
    }
    decoded.reader.finish()?;
    Ok(results)
}

fn power_event(powered: bool) -> Result<clp_scenario::Event> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/scenarios/motor.toml");
    let mut source = std::fs::read_to_string(path)?;
    source.push_str(if powered {
        "\n[[events]]\nat_ms = 0\naction = \"clear\"\ntarget = \"power\"\n"
    } else {
        "\n[[events]]\nat_ms = 0\naction = \"fault\"\ntarget = \"power\"\nfault = \"power_loss\"\n"
    });
    let scenario = Scenario::parse(&source)?;
    scenario
        .events
        .last()
        .cloned()
        .context("evento de energia ausente")
}

fn apply_power_event(device: &Device, powered: bool) -> Result<()> {
    let event = power_event(powered)?;
    let result = device.with_sim(|sim| -> Result<()> {
        sim.event(&event)?;
        Ok(())
    });
    result.context("simulação indisponível")?
}

#[test]
fn write_data_value_decodes_scalars_skips_other_types_and_rejects_bad_input() -> Result<()> {
    let parse = |bytes: &[u8]| -> Result<Option<WriteVariant>> {
        let mut reader = Reader::new(bytes);
        let value = reader.write_data_value()?;
        reader.finish()?;
        Ok(value)
    };
    let single = |build: &dyn Fn(&mut Writer)| -> Vec<u8> {
        let mut writer = Writer::new();
        writer.u8(0x01);
        build(&mut writer);
        writer.into_bytes()
    };

    assert_eq!(parse(&[0x00])?, None);
    assert_eq!(
        parse(&single(&|writer| {
            writer.u8(1);
            writer.bool(true);
        }))?,
        Some(WriteVariant::Boolean(true))
    );
    assert_eq!(
        parse(&single(&|writer| {
            writer.u8(4);
            writer.i16(-1234);
        }))?,
        Some(WriteVariant::Int16(-1234))
    );
    assert_eq!(
        parse(&single(&|writer| {
            writer.u8(6);
            writer.i32(123_456_789);
        }))?,
        Some(WriteVariant::Int32(123_456_789))
    );
    assert_eq!(
        parse(&single(&|writer| {
            writer.u8(10);
            writer.f32(2.5);
        }))?,
        Some(WriteVariant::Float(2.5))
    );
    let nan = parse(&single(&|writer| {
        writer.u8(10);
        writer.f32(f32::NAN);
    }))?;
    assert!(matches!(nan, Some(WriteVariant::Float(value)) if value.is_nan()));

    // Status, timestamps and picoseconds are validated and ignored.
    let mut metadata = Writer::new();
    metadata.u8(0x3F);
    metadata.u8(1);
    metadata.bool(true);
    metadata.u32(STATUS_BAD_NOT_WRITABLE);
    metadata.i64(111);
    metadata.u16(7);
    metadata.i64(222);
    metadata.u16(9);
    assert_eq!(
        parse(metadata.as_slice())?,
        Some(WriteVariant::Boolean(true))
    );

    // Unsupported scalar types, arrays and nested structures become Other.
    for bytes in [
        single(&|writer| {
            writer.u8(0);
        }),
        single(&|writer| {
            writer.u8(8);
            writer.i64(5);
        }),
        single(&|writer| {
            writer.u8(12);
            writer.string("abc");
        }),
        single(&|writer| {
            writer.u8(17);
            writer.node_id(&NodeId::numeric(2, 7));
        }),
        single(&|writer| {
            writer.u8(21);
            writer.u8(0);
        }),
        single(&|writer| {
            writer.u8(22);
            writer.null_extension_object();
        }),
        single(&|writer| {
            writer.u8(23);
            writer.u8(0x01);
            writer.u8(6);
            writer.i32(1);
        }),
        single(&|writer| {
            writer.u8(24);
            writer.u8(1);
            writer.bool(true);
        }),
        single(&|writer| {
            writer.u8(25);
            writer.u8(0x7F);
            for _ in 0..4 {
                writer.i32(0);
            }
            writer.string("x");
            writer.u32(0);
            writer.u8(0);
        }),
        single(&|writer| {
            writer.u8(0x80 | 4);
            writer.i32(2);
            writer.i16(1);
            writer.i16(2);
        }),
        single(&|writer| {
            writer.u8(0x80 | 12);
            writer.i32(1);
            writer.string("a");
        }),
        single(&|writer| {
            writer.u8(0x80 | 24);
            writer.i32(1);
            writer.u8(1);
            writer.bool(false);
        }),
        single(&|writer| {
            writer.u8(0xC0 | 4);
            writer.i32(2);
            writer.i16(1);
            writer.i16(2);
            writer.i32(1);
            writer.i32(2);
        }),
        single(&|writer| {
            writer.u8(0xC0 | 12);
            writer.i32(1);
            writer.string("a");
            writer.i32(1);
            writer.i32(1);
        }),
    ] {
        assert_eq!(parse(&bytes)?, Some(WriteVariant::Other));
    }

    // Two values back to back consume exactly their own bytes.
    let mut pair = Writer::new();
    pair.u8(0x3F);
    pair.u8(1);
    pair.bool(true);
    pair.u32(0);
    pair.i64(1);
    pair.u16(2);
    pair.i64(3);
    pair.u16(4);
    pair.u8(0x01);
    pair.u8(4);
    pair.i16(-2);
    let mut reader = Reader::new(pair.as_slice());
    assert_eq!(
        reader.write_data_value()?,
        Some(WriteVariant::Boolean(true))
    );
    assert_eq!(reader.write_data_value()?, Some(WriteVariant::Int16(-2)));
    assert!(reader.write_data_value().is_err());

    for bad in [
        vec![0x40],
        vec![0x01],
        vec![0x01, 0x40],
        vec![0x01, 26],
        vec![0x01, 4, 0x12],
        vec![0x01, 12, 0x05, 0x00, 0x00, 0x00, b'a'],
        vec![0x01, 0x80 | 6, 0x10, 0x00, 0x00, 0x00],
        vec![0x01, 0x80 | 6, 0xFE, 0xFF, 0xFF, 0xFF],
        vec![0x01, 0x40 | 4, 2, 0, 0, 0, 1, 0, 2, 0],
        vec![0x01, 0xC0 | 4, 2, 0, 0, 0, 1, 0, 2, 0, 1, 0, 0, 0],
        vec![0x01, 0xC0 | 1, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0x7F],
        vec![0x01, 0x80, 0, 0, 0, 0],
        vec![0x01, 0x3F, 0x01, 0x01],
        vec![0x01, 24, 24, 24, 24, 24, 24, 24, 24, 24, 24, 1, 1],
    ] {
        assert!(parse(&bad).is_err(), "aceitou bytes inválidos {bad:?}");
    }
    Ok(())
}

#[tokio::test]
async fn write_requires_flag_and_updates_tags_between_scans() -> Result<()> {
    let project = test_project()?;

    // Read-only server: the Write service stays unsupported and data is untouched.
    let (read_only_address, _) = start_server(&project, false, Limits::default()).await?;
    let mut read_only = Client::connect_ready(read_only_address).await?;
    let read_only_session = create_session(&mut read_only, read_only_address).await?;
    activate_session(&mut read_only, &read_only_session.token).await?;
    let chunk = read_only
        .send_message(protocol::SERVICE_WRITE_REQUEST, |writer| {
            request_header(writer, &read_only_session.token, 30);
            writer.i32(1);
            WriteInput::value("FLAG", TestWriteVariant::Bool(true)).encode(writer);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_SERVICE_UNSUPPORTED);
    let values = read_attributes(
        &mut read_only,
        &read_only_session.token,
        3,
        &[
            (tag_node("FLAG"), 13),
            (tag_node("FLAG"), 17),
            (tag_node("FLAG"), 18),
            (tag_node("START"), 17),
            (tag_node("LAMP"), 17),
        ],
    )
    .await?;
    assert_eq!(values[0].value, Some(TestValue::Bool(false)));
    for level in &values[1..] {
        assert_eq!(level.value, Some(TestValue::Byte(1)));
    }

    // With --write, memory and command tags expose CurrentWrite; outputs and
    // plant sensor inputs stay read-only.
    let (address, device) = start_server(&project, true, Limits::default()).await?;
    let mut client = Client::connect_ready(address).await?;
    let session = create_session(&mut client, address).await?;
    let chunk = client
        .send_message(protocol::SERVICE_WRITE_REQUEST, |writer| {
            request_header(writer, &session.token, 30);
            writer.i32(1);
            WriteInput::value("FLAG", TestWriteVariant::Bool(true)).encode(writer);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_SESSION_NOT_ACTIVATED);
    activate_session(&mut client, &session.token).await?;

    let access = read_attributes(
        &mut client,
        &session.token,
        3,
        &[
            (tag_node("FLAG"), 17),
            (tag_node("FLAG"), 18),
            (tag_node("COUNT"), 17),
            (tag_node("TOTAL"), 17),
            (tag_node("LEVEL"), 17),
            (tag_node("DELAY"), 17),
            (tag_node("START"), 17),
            (tag_node("STOP"), 17),
            (tag_node("PERMIT"), 17),
            (tag_node("LAMP"), 17),
            (tag_node("KM"), 17),
            (tag_node("RUN_LAMP"), 17),
            (tag_node("THERMAL"), 17),
            (tag_node("RUNNING"), 17),
        ],
    )
    .await?;
    for (view, expected) in access
        .iter()
        .zip([3, 3, 3, 3, 3, 3, 3, 3, 3, 1, 1, 1, 1, 1])
    {
        assert_eq!(view.value, Some(TestValue::Byte(expected)));
    }

    let results = write_values(
        &mut client,
        &session.token,
        &[
            WriteInput::value("FLAG", TestWriteVariant::Bool(true)).metadata(),
            WriteInput::value("COUNT", TestWriteVariant::Int16(-1234)),
            WriteInput::value("TOTAL", TestWriteVariant::Int32(123_456_789)),
            WriteInput::value("LEVEL", TestWriteVariant::Float(2.5)),
            WriteInput::value("DELAY", TestWriteVariant::Int32(1500)),
            WriteInput::value("START", TestWriteVariant::Bool(true)),
        ],
    )
    .await?;
    assert_eq!(results, vec![STATUS_GOOD; 6]);

    let values = read_attributes(
        &mut client,
        &session.token,
        3,
        &[
            (tag_node("FLAG"), 13),
            (tag_node("COUNT"), 13),
            (tag_node("TOTAL"), 13),
            (tag_node("LEVEL"), 13),
            (tag_node("DELAY"), 13),
        ],
    )
    .await?;
    assert_eq!(values[0].value, Some(TestValue::Bool(true)));
    assert_eq!(values[1].value, Some(TestValue::Int16(-1234)));
    assert_eq!(values[2].value, Some(TestValue::Int32(123_456_789)));
    assert_eq!(values[3].value, Some(TestValue::Float(2.5)));
    assert_eq!(values[4].value, Some(TestValue::Int32(1500)));

    // Writes happen between scans: the next scan latches the new START, turns
    // KM on and keeps FLAG.
    device.tick(&mut VecDeque::new())?;
    let scanned = read_attributes(
        &mut client,
        &session.token,
        3,
        &[
            (tag_node("FLAG"), 13),
            (tag_node("START"), 13),
            (tag_node("KM"), 13),
        ],
    )
    .await?;
    assert_eq!(scanned[0].value, Some(TestValue::Bool(true)));
    assert_eq!(scanned[1].value, Some(TestValue::Bool(true)));
    assert_eq!(scanned[2].value, Some(TestValue::Bool(true)));

    let results = write_values(
        &mut client,
        &session.token,
        &[WriteInput::value("STOP", TestWriteVariant::Bool(true))],
    )
    .await?;
    assert_eq!(results, vec![STATUS_GOOD]);
    device.tick(&mut VecDeque::new())?;
    let stopped = read_attributes(&mut client, &session.token, 3, &[(tag_node("KM"), 13)]).await?;
    assert_eq!(stopped[0].value, Some(TestValue::Bool(false)));

    // TIME accepts the full signed Int32 range, including i32::MAX.
    let results = write_values(
        &mut client,
        &session.token,
        &[WriteInput::value(
            "DELAY",
            TestWriteVariant::Int32(i32::MAX),
        )],
    )
    .await?;
    assert_eq!(results, vec![STATUS_GOOD]);
    let delay = read_attributes(&mut client, &session.token, 3, &[(tag_node("DELAY"), 13)]).await?;
    assert_eq!(delay[0].value, Some(TestValue::Int32(i32::MAX)));
    Ok(())
}

#[tokio::test]
async fn write_reports_errors_protects_tags_and_refuses_power_loss() -> Result<()> {
    let project = test_project()?;
    let (address, device) = start_server(&project, true, Limits::default()).await?;
    let mut client = Client::connect_ready(address).await?;
    let session = create_session(&mut client, address).await?;
    activate_session(&mut client, &session.token).await?;

    // Malformed DataValue fails the whole service before any item is applied.
    let mut tail = Writer::new();
    request_header(&mut tail, &session.token, 32);
    tail.i32(2);
    WriteInput::value("FLAG", TestWriteVariant::Bool(true)).encode(&mut tail);
    tail.node_id(&tag_node("COUNT"));
    tail.u32(13);
    tail.string("");
    tail.u8(0x01);
    tail.u8(4); // Int16 without its two bytes.
    let chunk = client
        .send_raw_message(protocol::SERVICE_WRITE_REQUEST, tail.as_slice())
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_DECODING_ERROR);
    let flag = read_attributes(&mut client, &session.token, 3, &[(tag_node("FLAG"), 13)]).await?;
    assert_eq!(flag[0].value, Some(TestValue::Bool(false)));

    // Service-level count checks.
    let chunk = client
        .send_message(protocol::SERVICE_WRITE_REQUEST, |writer| {
            request_header(writer, &session.token, 33);
            writer.i32(0);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_NOTHING_TO_DO);
    let mut tail = Writer::new();
    request_header(&mut tail, &session.token, 34);
    tail.i32(i32::try_from(protocol::MAX_OPERATIONS + 1)?);
    let chunk = client
        .send_raw_message(protocol::SERVICE_WRITE_REQUEST, tail.as_slice())
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_TOO_MANY_OPERATIONS);

    // Unknown nodes, attributes and index ranges are reported per item.
    let results = write_values(
        &mut client,
        &session.token,
        &[
            WriteInput::at(tag_node("MISSING"), 13, Some(TestWriteVariant::Bool(true))),
            WriteInput::at(tag_node("FLAG"), 99, Some(TestWriteVariant::Bool(true))),
            WriteInput::at(tag_node("FLAG"), 1, None),
            WriteInput::at(tag_node("FLAG"), 14, None),
            WriteInput::at(
                map::CLPSIM_FOLDER.clone(),
                13,
                Some(TestWriteVariant::Bool(true)),
            ),
            WriteInput::at(map::CLPSIM_FOLDER.clone(), 1, None),
            WriteInput::at(standard(85), 1, None),
            WriteInput::at(standard(85), 13, Some(TestWriteVariant::Bool(true))),
            WriteInput::at(standard(2254), 13, Some(TestWriteVariant::Bool(true))),
            WriteInput::at(standard(2254), 99, None),
            WriteInput::at(standard(61), 13, Some(TestWriteVariant::Bool(true))),
            WriteInput::at(standard(61), 8, Some(TestWriteVariant::Bool(true))),
            WriteInput::value("FLAG", TestWriteVariant::Bool(true)).range("0"),
        ],
    )
    .await?;
    assert_eq!(
        results,
        vec![
            STATUS_BAD_NODE_ID_UNKNOWN,
            STATUS_BAD_ATTRIBUTE_ID_INVALID,
            STATUS_BAD_NOT_WRITABLE,
            STATUS_BAD_NOT_WRITABLE,
            STATUS_BAD_ATTRIBUTE_ID_INVALID,
            STATUS_BAD_NOT_WRITABLE,
            STATUS_BAD_NOT_WRITABLE,
            STATUS_BAD_ATTRIBUTE_ID_INVALID,
            STATUS_BAD_NOT_WRITABLE,
            STATUS_BAD_ATTRIBUTE_ID_INVALID,
            STATUS_BAD_ATTRIBUTE_ID_INVALID,
            STATUS_BAD_NOT_WRITABLE,
            STATUS_BAD_INDEX_RANGE_INVALID,
        ]
    );

    // Missing, null variants, arrays with dimensions and mismatched types do
    // not write and do not break later items.
    let results = write_values(
        &mut client,
        &session.token,
        &[
            WriteInput::at(tag_node("FLAG"), 13, None),
            WriteInput::value("FLAG", TestWriteVariant::Null),
            WriteInput::value("FLAG", TestWriteVariant::Int32(1)),
            WriteInput::value("COUNT", TestWriteVariant::Double(1.0)),
            WriteInput::value("COUNT", TestWriteVariant::Int16Array(vec![1, 2])),
            WriteInput::value(
                "COUNT",
                TestWriteVariant::Int16ArrayWithDimensions(vec![1, 2]),
            ),
            WriteInput::value("LEVEL", TestWriteVariant::Int64(7)),
            WriteInput::value("TOTAL", TestWriteVariant::Text("abc".into())),
            WriteInput::value("FLAG", TestWriteVariant::Bool(true)),
        ],
    )
    .await?;
    assert_eq!(
        results,
        vec![
            STATUS_BAD_TYPE_MISMATCH,
            STATUS_BAD_TYPE_MISMATCH,
            STATUS_BAD_TYPE_MISMATCH,
            STATUS_BAD_TYPE_MISMATCH,
            STATUS_BAD_TYPE_MISMATCH,
            STATUS_BAD_TYPE_MISMATCH,
            STATUS_BAD_TYPE_MISMATCH,
            STATUS_BAD_TYPE_MISMATCH,
            STATUS_GOOD,
        ]
    );
    let written = read_attributes(
        &mut client,
        &session.token,
        3,
        &[
            (tag_node("FLAG"), 13),
            (tag_node("COUNT"), 13),
            (tag_node("TOTAL"), 13),
            (tag_node("LEVEL"), 13),
        ],
    )
    .await?;
    assert_eq!(written[0].value, Some(TestValue::Bool(true)));
    assert_eq!(written[1].value, Some(TestValue::Int16(0)));
    assert_eq!(written[2].value, Some(TestValue::Int32(0)));
    assert_eq!(written[3].value, Some(TestValue::Float(0.0)));

    // NaN/infinity and negative TIME are out of range.
    let results = write_values(
        &mut client,
        &session.token,
        &[
            WriteInput::value("LEVEL", TestWriteVariant::Float(f32::NAN)),
            WriteInput::value("LEVEL", TestWriteVariant::Float(f32::INFINITY)),
            WriteInput::value("LEVEL", TestWriteVariant::Float(f32::NEG_INFINITY)),
            WriteInput::value("DELAY", TestWriteVariant::Int32(-1)),
        ],
    )
    .await?;
    assert_eq!(results, vec![STATUS_BAD_OUT_OF_RANGE; 4]);
    let unchanged = read_attributes(
        &mut client,
        &session.token,
        3,
        &[(tag_node("LEVEL"), 13), (tag_node("DELAY"), 13)],
    )
    .await?;
    assert_eq!(unchanged[0].value, Some(TestValue::Float(0.0)));
    assert_eq!(unchanged[1].value, Some(TestValue::Int32(0)));

    // Outputs and plant sensors are protected even with --write.
    let results = write_values(
        &mut client,
        &session.token,
        &[
            WriteInput::value("LAMP", TestWriteVariant::Bool(true)),
            WriteInput::value("KM", TestWriteVariant::Bool(true)),
            WriteInput::value("THERMAL", TestWriteVariant::Bool(true)),
            WriteInput::value("RUNNING", TestWriteVariant::Bool(true)),
        ],
    )
    .await?;
    assert_eq!(results, vec![STATUS_BAD_NOT_WRITABLE; 4]);
    let protected = read_attributes(
        &mut client,
        &session.token,
        3,
        &[
            (tag_node("LAMP"), 13),
            (tag_node("KM"), 13),
            (tag_node("THERMAL"), 13),
            (tag_node("RUNNING"), 13),
        ],
    )
    .await?;
    for view in protected {
        assert_eq!(view.value, Some(TestValue::Bool(false)));
    }

    // Mixed batches apply valid items and report each failure separately.
    let results = write_values(
        &mut client,
        &session.token,
        &[
            WriteInput::value("FLAG", TestWriteVariant::Bool(false)),
            WriteInput::at(tag_node("MISSING"), 13, Some(TestWriteVariant::Bool(true))),
            WriteInput::value("LAMP", TestWriteVariant::Bool(true)),
            WriteInput::value("COUNT", TestWriteVariant::Int16(42)),
        ],
    )
    .await?;
    assert_eq!(
        results,
        vec![
            STATUS_GOOD,
            STATUS_BAD_NODE_ID_UNKNOWN,
            STATUS_BAD_NOT_WRITABLE,
            STATUS_GOOD,
        ]
    );
    let mixed = read_attributes(
        &mut client,
        &session.token,
        3,
        &[(tag_node("FLAG"), 13), (tag_node("COUNT"), 13)],
    )
    .await?;
    assert_eq!(mixed[0].value, Some(TestValue::Bool(false)));
    assert_eq!(mixed[1].value, Some(TestValue::Int16(42)));

    // A powered-off plant refuses every tag write with BadInvalidState,
    // including outputs and sensors; non-tag attributes stay BadNotWritable.
    apply_power_event(&device, false)?;
    let results = write_values(
        &mut client,
        &session.token,
        &[
            WriteInput::value("FLAG", TestWriteVariant::Bool(true)),
            WriteInput::value("LAMP", TestWriteVariant::Bool(true)),
            WriteInput::value("THERMAL", TestWriteVariant::Bool(true)),
            WriteInput::at(map::CLPSIM_FOLDER.clone(), 1, None),
        ],
    )
    .await?;
    assert_eq!(
        results,
        vec![
            STATUS_BAD_INVALID_STATE,
            STATUS_BAD_INVALID_STATE,
            STATUS_BAD_INVALID_STATE,
            STATUS_BAD_NOT_WRITABLE,
        ]
    );
    let powered_off = read_attributes(
        &mut client,
        &session.token,
        3,
        &[
            (tag_node("FLAG"), 13),
            (tag_node("LAMP"), 13),
            (tag_node("THERMAL"), 13),
        ],
    )
    .await?;
    for view in powered_off {
        assert_eq!(view.value, Some(TestValue::Bool(false)));
    }

    apply_power_event(&device, true)?;
    let results = write_values(
        &mut client,
        &session.token,
        &[WriteInput::value("FLAG", TestWriteVariant::Bool(true))],
    )
    .await?;
    assert_eq!(results, vec![STATUS_GOOD]);
    let restored =
        read_attributes(&mut client, &session.token, 3, &[(tag_node("FLAG"), 13)]).await?;
    assert_eq!(restored[0].value, Some(TestValue::Bool(true)));
    Ok(())
}

#[tokio::test]
async fn numeric_node_ids_accept_non_canonical_encodings() -> Result<()> {
    let project = test_project()?;
    let (address, _device) = start_server(&project, false, Limits::default()).await?;
    let (mut client, token) = open_session(address).await?;
    let objects_four_byte = NodeId::FourByte {
        namespace: 0,
        id: 85,
    };
    let objects_numeric = NodeId::Numeric {
        namespace: 0,
        id: 85,
    };
    let folder_numeric = NodeId::Numeric {
        namespace: 1,
        id: 1,
    };
    let server_array_numeric = NodeId::Numeric {
        namespace: 0,
        id: 2254,
    };
    let values = read_attributes(
        &mut client,
        &token,
        3,
        &[
            (objects_four_byte, 1),
            (objects_numeric, 2),
            (folder_numeric.clone(), 3),
            (server_array_numeric, 13),
        ],
    )
    .await?;
    assert_eq!(values[0].status, STATUS_GOOD);
    assert_eq!(
        values[0].value,
        Some(TestValue::NodeId(NodeId::TwoByte(85)))
    );
    assert_eq!(values[1].status, STATUS_GOOD);
    assert_eq!(values[1].value, Some(TestValue::Int32(1)));
    assert_eq!(values[2].status, STATUS_GOOD);
    assert_eq!(
        values[2].value,
        Some(TestValue::QualifiedName(NAMESPACE_INDEX, "clpsim".into()))
    );
    assert_eq!(values[3].status, STATUS_GOOD);
    assert_eq!(
        values[3].value,
        Some(TestValue::StringArray(vec![
            protocol::APPLICATION_URI.into()
        ]))
    );

    let result = browse(
        &mut client,
        &token,
        &folder_numeric,
        0,
        &NodeId::FourByte {
            namespace: 0,
            id: 33,
        },
        true,
        0,
        63,
        0,
    )
    .await?;
    assert_eq!(result.status, STATUS_GOOD);
    assert!(
        result
            .references
            .iter()
            .any(|reference| reference.node_id == Some(tag_node("FLAG")))
    );
    Ok(())
}

#[tokio::test]
async fn browse_continuation_points_are_bounded_per_session() -> Result<()> {
    let project = test_project()?;
    let (address, _device) = start_server(&project, false, Limits::default()).await?;
    let (mut client, token) = open_session(address).await?;
    let mut points = Vec::new();
    for _ in 0..protocol::MAX_CONTINUATIONS_PER_SESSION {
        let page = browse(
            &mut client,
            &token,
            &map::CLPSIM_FOLDER,
            0,
            &standard(33),
            true,
            0,
            63,
            1,
        )
        .await?;
        assert_eq!(page.status, STATUS_GOOD);
        assert_eq!(page.references.len(), 1);
        points.push(
            page.continuation
                .ok_or_else(|| anyhow!("continuation point missing"))?,
        );
    }

    // A new point beyond the per-session cap is refused by the service.
    let chunk = client
        .send_message(protocol::SERVICE_BROWSE_REQUEST, |writer| {
            request_header(writer, &token, 26);
            writer.node_id(&NodeId::TwoByte(0));
            writer.i64(0);
            writer.u32(0);
            writer.u32(1);
            writer.i32(1);
            write_browse_description(writer, &map::CLPSIM_FOLDER, 0, &standard(33), true, 0, 63);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_NO_CONTINUATION_POINTS);
    assert_eq!(decoded.request_handle, 26);

    // The refusal did not consume or invalidate the existing points.
    let next = browse_next(&mut client, &token, false, &[Some(points[0].as_slice())]).await?;
    assert_eq!(next[0].status, STATUS_GOOD);
    assert!(!next[0].references.is_empty());

    // Releasing one point frees its slot for a new Browse.
    let released = browse_next(&mut client, &token, true, &[Some(points[1].as_slice())]).await?;
    assert_eq!(released[0].status, STATUS_GOOD);
    let page = browse(
        &mut client,
        &token,
        &map::CLPSIM_FOLDER,
        0,
        &standard(33),
        true,
        0,
        63,
        1,
    )
    .await?;
    assert_eq!(page.status, STATUS_GOOD);
    assert!(page.continuation.is_some());
    Ok(())
}

#[tokio::test]
async fn oversized_responses_fail_without_closing_the_connection() -> Result<()> {
    let project = test_project()?;
    let (address, _device) = start_server(&project, false, Limits::default()).await?;
    let (mut client, token) = open_session(address).await?;
    let max_references = u32::try_from(protocol::MAX_BROWSE_REFERENCES)?;
    let max_operations = i32::try_from(protocol::MAX_OPERATIONS)?;
    let chunk = client
        .send_message(protocol::SERVICE_BROWSE_REQUEST, |writer| {
            request_header(writer, &token, 27);
            writer.node_id(&NodeId::TwoByte(0));
            writer.i64(0);
            writer.u32(0);
            writer.u32(max_references);
            writer.i32(max_operations);
            for _ in 0..protocol::MAX_OPERATIONS {
                write_browse_description(writer, &tag_node("FLAG"), 2, &standard(31), true, 0, 63);
            }
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_RESPONSE_TOO_LARGE);
    assert_eq!(decoded.request_handle, 27);

    let values = read_attributes(&mut client, &token, 3, &[(tag_node("FLAG"), 13)]).await?;
    assert_eq!(values[0].status, STATUS_GOOD);
    assert_eq!(values[0].value, Some(TestValue::Bool(false)));

    // An oversized paged Browse fails on the response size before committing
    // continuation points, so the session is not filled by the failed call.
    let chunk = client
        .send_message(protocol::SERVICE_BROWSE_REQUEST, |writer| {
            request_header(writer, &token, 28);
            writer.node_id(&NodeId::TwoByte(0));
            writer.i64(0);
            writer.u32(0);
            writer.u32(8);
            writer.i32(300);
            for _ in 0..300 {
                write_browse_description(
                    writer,
                    &map::CLPSIM_FOLDER,
                    2,
                    &standard(31),
                    true,
                    0,
                    63,
                );
            }
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_RESPONSE_TOO_LARGE);
    let page = browse(
        &mut client,
        &token,
        &map::CLPSIM_FOLDER,
        0,
        &standard(33),
        true,
        0,
        63,
        1,
    )
    .await?;
    assert_eq!(page.status, STATUS_GOOD);
    assert!(page.continuation.is_some());
    Ok(())
}

#[tokio::test]
async fn oversized_browse_next_keeps_continuation_points_until_response_fits() -> Result<()> {
    let mut project = test_project()?;
    for index in 0..140 {
        project.tags.insert(
            format!("TAG_LONGA_PARA_BROWSE_{index:03}"),
            project.profile.format(Address::new(Area::Marker, index)),
        );
    }
    let (address, _device) = start_server(&project, false, Limits::default()).await?;
    let (mut client, token) = open_session(address).await?;
    let max_references = u32::try_from(protocol::MAX_BROWSE_REFERENCES)?;
    let mut points = Vec::new();
    for _ in 0..protocol::MAX_CONTINUATIONS_PER_SESSION {
        let page = browse(
            &mut client,
            &token,
            &map::CLPSIM_FOLDER,
            0,
            &standard(33),
            true,
            0,
            63,
            max_references,
        )
        .await?;
        assert_eq!(page.status, STATUS_GOOD);
        assert_eq!(page.references.len(), protocol::MAX_BROWSE_REFERENCES);
        points.push(
            page.continuation
                .ok_or_else(|| anyhow!("continuation point missing"))?,
        );
    }

    // 16 points times 64 long references exceed the 64 KiB response ceiling.
    // The failed BrowseNext must neither consume nor replace any of the points.
    let count = i32::try_from(points.len())?;
    for handle in [29, 30] {
        let chunk = client
            .send_message(protocol::SERVICE_BROWSE_NEXT_REQUEST, |writer| {
                request_header(writer, &token, handle);
                writer.bool(false);
                writer.i32(count);
                for point in &points {
                    writer.byte_string(point);
                }
            })
            .await?;
        let decoded = decode_msg(&chunk)?;
        assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
        assert_eq!(decoded.status, STATUS_BAD_RESPONSE_TOO_LARGE);
        assert_eq!(decoded.request_handle, handle);
    }

    // A smaller BrowseNext still finds the original point and advances it.
    let page = browse_next(&mut client, &token, false, &[Some(points[1].as_slice())]).await?;
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].status, STATUS_GOOD);
    assert_eq!(page[0].references.len(), protocol::MAX_BROWSE_REFERENCES);
    assert!(page[0].continuation.is_some());
    Ok(())
}

#[tokio::test]
async fn session_tokens_belong_to_their_connection() -> Result<()> {
    let project = test_project()?;
    let (address, _) = start_server(&project, true, Limits::default()).await?;
    let mut first = Client::connect_ready(address).await?;
    let session = create_session(&mut first, address).await?;
    activate_session(&mut first, &session.token).await?;
    let mut second = Client::connect_ready(address).await?;

    let read = second
        .send_message(protocol::SERVICE_READ_REQUEST, |writer| {
            request_header(writer, &session.token, 40);
            writer.f64(0.0);
            writer.u32(3);
            writer.i32(1);
            writer.node_id(&tag_node("FLAG"));
            writer.u32(13);
            writer.string("");
            writer.qualified_name(0, "");
        })
        .await?;
    let decoded = decode_msg(&read)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_SESSION_ID_INVALID);

    let write = second
        .send_message(protocol::SERVICE_WRITE_REQUEST, |writer| {
            request_header(writer, &session.token, 41);
            writer.i32(1);
            WriteInput::value("FLAG", TestWriteVariant::Bool(true)).encode(writer);
        })
        .await?;
    let decoded = decode_msg(&write)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_SESSION_ID_INVALID);

    let close = second
        .send_message(protocol::SERVICE_CLOSE_SESSION_REQUEST, |writer| {
            request_header(writer, &session.token, 42);
            writer.bool(true);
        })
        .await?;
    let decoded = decode_msg(&close)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_SESSION_ID_INVALID);

    // The owner connection still drives its session and token.
    let flag = read_attributes(&mut first, &session.token, 3, &[(tag_node("FLAG"), 13)]).await?;
    assert_eq!(flag[0].value, Some(TestValue::Bool(false)));
    let results = write_values(
        &mut first,
        &session.token,
        &[WriteInput::value("FLAG", TestWriteVariant::Bool(true))],
    )
    .await?;
    assert_eq!(results, vec![STATUS_GOOD]);
    close_session(&mut first, &session.token).await?;

    let chunk = first
        .send_message(protocol::SERVICE_WRITE_REQUEST, |writer| {
            request_header(writer, &session.token, 43);
            writer.i32(1);
            WriteInput::value("FLAG", TestWriteVariant::Bool(false)).encode(writer);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_SESSION_ID_INVALID);
    Ok(())
}

#[derive(Debug)]
struct SubscriptionReply {
    id: u32,
    revised_interval: f64,
    revised_lifetime: u32,
    revised_keep_alive: u32,
}

struct CreateSubscriptionParams {
    interval: f64,
    lifetime: u32,
    keep_alive: u32,
    max_notifications: u32,
    enabled: bool,
}

fn write_create_subscription(
    writer: &mut Writer,
    token: &NodeId,
    handle: u32,
    params: &CreateSubscriptionParams,
) {
    request_header(writer, token, handle);
    writer.f64(params.interval);
    writer.u32(params.lifetime);
    writer.u32(params.keep_alive);
    writer.u32(params.max_notifications);
    writer.bool(params.enabled);
    writer.u8(0);
}

async fn create_subscription(
    client: &mut Client,
    token: &NodeId,
    interval: f64,
    lifetime: u32,
    keep_alive: u32,
    max_notifications: u32,
    enabled: bool,
) -> Result<SubscriptionReply> {
    let chunk = client
        .send_message(protocol::SERVICE_CREATE_SUBSCRIPTION_REQUEST, |writer| {
            write_create_subscription(
                writer,
                token,
                60,
                &CreateSubscriptionParams {
                    interval,
                    lifetime,
                    keep_alive,
                    max_notifications,
                    enabled,
                },
            );
        })
        .await?;
    let mut decoded = decode_msg(&chunk)?;
    if decoded.status != STATUS_GOOD {
        bail!("CreateSubscription falhou: 0x{:08x}", decoded.status);
    }
    if decoded.service_id != protocol::SERVICE_CREATE_SUBSCRIPTION_RESPONSE {
        bail!("resposta inesperada de CreateSubscription");
    }
    let reply = SubscriptionReply {
        id: decoded.reader.u32()?,
        revised_interval: decoded.reader.f64()?,
        revised_lifetime: decoded.reader.u32()?,
        revised_keep_alive: decoded.reader.u32()?,
    };
    decoded.reader.finish()?;
    Ok(reply)
}

#[derive(Clone)]
struct MonitoredRequest {
    node: NodeId,
    attribute: u32,
    index_range: String,
    encoding: String,
    mode: u32,
    client_handle: u32,
    sampling_interval: f64,
    filter: Option<(NodeId, Vec<u8>)>,
    queue_size: u32,
    discard_oldest: bool,
}

impl MonitoredRequest {
    fn tag(name: &str, client_handle: u32) -> Self {
        Self {
            node: tag_node(name),
            attribute: 13,
            index_range: String::new(),
            encoding: String::new(),
            mode: 2,
            client_handle,
            sampling_interval: 0.0,
            filter: None,
            queue_size: 1,
            discard_oldest: true,
        }
    }

    fn filter(mut self, filter_type: NodeId, body: Vec<u8>) -> Self {
        self.filter = Some((filter_type, body));
        self
    }

    fn trigger(mut self, trigger: u32) -> Self {
        let mut body = Writer::new();
        body.u32(trigger);
        body.u32(0);
        body.f64(0.0);
        self.filter = Some((
            standard(protocol::DATA_CHANGE_FILTER_ENCODING_BINARY),
            body.into_bytes(),
        ));
        self
    }
}

fn write_monitoring_parameters(writer: &mut Writer, request: &MonitoredRequest) {
    writer.u32(request.client_handle);
    writer.f64(request.sampling_interval);
    match &request.filter {
        Some((filter_type, body)) => {
            writer.node_id(filter_type);
            writer.u8(1);
            writer.byte_string(body);
        }
        None => writer.null_extension_object(),
    }
    writer.u32(request.queue_size);
    writer.bool(request.discard_oldest);
}

fn write_monitored_request(writer: &mut Writer, request: &MonitoredRequest) {
    writer.node_id(&request.node);
    writer.u32(request.attribute);
    writer.string(&request.index_range);
    writer.qualified_name(0, &request.encoding);
    writer.u32(request.mode);
    write_monitoring_parameters(writer, request);
}

#[derive(Debug)]
struct MonitoredItemReply {
    status: u32,
    id: u32,
    sampling: f64,
    queue_size: u32,
}

async fn create_monitored_items(
    client: &mut Client,
    token: &NodeId,
    subscription_id: u32,
    timestamps: u32,
    requests: &[MonitoredRequest],
) -> Result<Vec<MonitoredItemReply>> {
    let chunk = client
        .send_message(protocol::SERVICE_CREATE_MONITORED_ITEMS_REQUEST, |writer| {
            request_header(writer, token, 61);
            writer.u32(subscription_id);
            writer.u32(timestamps);
            writer.i32(i32::try_from(requests.len()).unwrap_or(i32::MAX));
            for request in requests {
                write_monitored_request(writer, request);
            }
        })
        .await?;
    let mut decoded = decode_msg(&chunk)?;
    if decoded.status != STATUS_GOOD {
        bail!("CreateMonitoredItems falhou: 0x{:08x}", decoded.status);
    }
    if decoded.service_id != protocol::SERVICE_CREATE_MONITORED_ITEMS_RESPONSE {
        bail!("resposta inesperada de CreateMonitoredItems");
    }
    let count = decoded.reader.count()?;
    let mut results = Vec::with_capacity(count);
    for _ in 0..count {
        let status = decoded.reader.u32()?;
        let id = decoded.reader.u32()?;
        let sampling = decoded.reader.f64()?;
        let queue_size = decoded.reader.u32()?;
        let (filter_type, filter_body) = decoded.reader.extension_object()?;
        if !filter_type.is_null() || filter_body.is_some() {
            bail!("filterResult inesperado");
        }
        results.push(MonitoredItemReply {
            status,
            id,
            sampling,
            queue_size,
        });
    }
    let diagnostics = decoded.reader.count()?;
    if diagnostics != 0 {
        bail!("diagnósticos inesperados em CreateMonitoredItems");
    }
    decoded.reader.finish()?;
    Ok(results)
}

async fn send_publish_pending(client: &mut Client, token: &NodeId, handle: u32) -> Result<()> {
    client
        .send_only(protocol::SERVICE_PUBLISH_REQUEST, |writer| {
            request_header(writer, token, handle);
            writer.i32(0);
        })
        .await
}

#[derive(Debug)]
struct PublishReplyView {
    request_handle: u32,
    subscription_id: u32,
    available_sequences: Vec<u32>,
    more_notifications: bool,
    sequence_number: u32,
    publish_time: i64,
    notifications: Vec<(u32, DataValueView)>,
    results: Vec<u32>,
}

type NotificationParts = (u32, i64, Vec<(u32, DataValueView)>);

fn read_notification_message(reader: &mut Reader<'_>) -> Result<NotificationParts> {
    let sequence_number = reader.u32()?;
    let publish_time = reader.i64()?;
    let notification_data = reader.count()?;
    let mut notifications = Vec::new();
    for _ in 0..notification_data {
        let type_id = reader.node_id()?;
        let encoding = reader.u8()?;
        if type_id != NodeId::numeric(0, protocol::DATA_CHANGE_NOTIFICATION_ENCODING_BINARY)
            || encoding != 1
        {
            bail!("notificationData inesperado: {type_id:?}/{encoding}");
        }
        let body = reader
            .byte_string_opt()?
            .ok_or_else(|| anyhow!("corpo ausente na notificação"))?;
        let mut body = Reader::new(body);
        let count = body.count()?;
        for _ in 0..count {
            let client_handle = body.u32()?;
            let value = read_data_value(&mut body)?;
            notifications.push((client_handle, value));
        }
        let diagnostics = body.count()?;
        if diagnostics != 0 {
            bail!("diagnósticos inesperados na notificação");
        }
        body.finish()?;
    }
    Ok((sequence_number, publish_time, notifications))
}

fn parse_publish_reply(chunk: &Chunk) -> Result<PublishReplyView> {
    let mut decoded = decode_msg(chunk)?;
    if decoded.status != STATUS_GOOD {
        bail!("Publish falhou: 0x{:08x}", decoded.status);
    }
    if decoded.service_id != protocol::SERVICE_PUBLISH_RESPONSE {
        bail!("resposta inesperada de Publish");
    }
    let request_handle = decoded.request_handle;
    let subscription_id = decoded.reader.u32()?;
    let available = decoded.reader.count()?;
    let mut available_sequences = Vec::with_capacity(available);
    for _ in 0..available {
        available_sequences.push(decoded.reader.u32()?);
    }
    let more_notifications = decoded.reader.bool()?;
    let (sequence_number, publish_time, notifications) =
        read_notification_message(&mut decoded.reader)?;
    let result_count = decoded.reader.count()?;
    let mut results = Vec::with_capacity(result_count);
    for _ in 0..result_count {
        results.push(decoded.reader.u32()?);
    }
    let diagnostics = decoded.reader.count()?;
    if diagnostics != 0 {
        bail!("diagnósticos inesperados em Publish");
    }
    decoded.reader.finish()?;
    Ok(PublishReplyView {
        request_handle,
        subscription_id,
        available_sequences,
        more_notifications,
        sequence_number,
        publish_time,
        notifications,
        results,
    })
}

struct RepublishReplyView {
    request_handle: u32,
    sequence_number: u32,
    publish_time: i64,
    notifications: Vec<(u32, DataValueView)>,
}

fn parse_republish_reply(chunk: &Chunk) -> Result<RepublishReplyView> {
    let mut decoded = decode_msg(chunk)?;
    if decoded.status != STATUS_GOOD {
        bail!("Republish falhou: 0x{:08x}", decoded.status);
    }
    if decoded.service_id != protocol::SERVICE_REPUBLISH_RESPONSE {
        bail!("resposta inesperada de Republish");
    }
    let request_handle = decoded.request_handle;
    let (sequence_number, publish_time, notifications) =
        read_notification_message(&mut decoded.reader)?;
    decoded.reader.finish()?;
    Ok(RepublishReplyView {
        request_handle,
        sequence_number,
        publish_time,
        notifications,
    })
}

fn device_now(device: &Device) -> Result<u64> {
    let sim = device
        .sim
        .lock()
        .map_err(|_| anyhow!("simulação indisponível"))?;
    Ok(sim.now_ms)
}

fn tick_until(device: &Device, target_ms: u64) -> Result<()> {
    for _ in 0..10_000 {
        if device_now(device)? >= target_ms {
            return Ok(());
        }
        device.tick(&mut VecDeque::new())?;
    }
    bail!("tempo virtual não avançou até {target_ms} ms");
}

#[tokio::test]
async fn subscriptions_report_data_changes_and_keep_alives() -> Result<()> {
    let project = test_project()?;
    let (address, device) = start_server(&project, false, Limits::default()).await?;
    let (mut client, token) = open_session(address).await?;

    let subscription = create_subscription(&mut client, &token, 1.0, 0, 2, 0, true).await?;
    assert_eq!(subscription.id, 1);
    assert_eq!(subscription.revised_interval, 50.0);
    assert_eq!(subscription.revised_keep_alive, 2);
    assert_eq!(subscription.revised_lifetime, 6);

    let created = create_monitored_items(
        &mut client,
        &token,
        subscription.id,
        0,
        &[
            MonitoredRequest::tag("FLAG", 11),
            MonitoredRequest::tag("COUNT", 12),
        ],
    )
    .await?;
    assert_eq!(created.len(), 2);
    assert_eq!(created[0].id, 1);
    assert_eq!(created[1].id, 2);
    for result in &created {
        assert_eq!(result.status, STATUS_GOOD);
        assert_eq!(result.sampling, 50.0);
        assert_eq!(result.queue_size, 1);
    }

    send_publish_pending(&mut client, &token, 100).await?;
    // A pending Publish does not block another request on the same connection.
    let values = read_attributes(&mut client, &token, 3, &[(tag_node("FLAG"), 13)]).await?;
    assert_eq!(values[0].status, STATUS_GOOD);
    assert_eq!(values[0].value, Some(TestValue::Bool(false)));

    tick_until(&device, 50)?;
    let reply = parse_publish_reply(&read_chunk(&mut client.stream).await?)?;
    assert_eq!(reply.request_handle, 100);
    assert_eq!(reply.subscription_id, subscription.id);
    assert_eq!(reply.sequence_number, 1);
    assert_eq!(reply.publish_time, datetime_from_ms(50));
    assert!(!reply.more_notifications);
    assert_eq!(reply.available_sequences, vec![1]);
    assert_eq!(reply.results, vec![STATUS_GOOD]);
    assert_eq!(reply.notifications.len(), 2);
    let flag = reply
        .notifications
        .iter()
        .find(|(handle, _)| *handle == 11)
        .ok_or_else(|| anyhow!("FLAG ausente na notificação"))?
        .1
        .clone();
    assert_eq!(flag.value, Some(TestValue::Bool(false)));
    assert_eq!(flag.status, STATUS_GOOD);
    assert_eq!(flag.source_timestamp, Some(datetime_from_ms(0)));
    let count = reply
        .notifications
        .iter()
        .find(|(handle, _)| *handle == 12)
        .ok_or_else(|| anyhow!("COUNT ausente na notificação"))?
        .1
        .clone();
    assert_eq!(count.value, Some(TestValue::Int16(0)));
    assert_eq!(count.status, STATUS_GOOD);

    set_memory(&device, "FLAG", Value::Bool(true))?;
    set_memory(&device, "COUNT", Value::Int(7))?;
    send_publish_pending(&mut client, &token, 101).await?;
    tick_until(&device, 100)?;
    let reply = parse_publish_reply(&read_chunk(&mut client.stream).await?)?;
    assert_eq!(reply.request_handle, 101);
    assert_eq!(reply.sequence_number, 2);
    assert_eq!(reply.publish_time, datetime_from_ms(100));
    assert_eq!(reply.available_sequences, vec![1, 2]);
    assert_eq!(reply.results, vec![STATUS_GOOD]);
    assert_eq!(reply.notifications.len(), 2);
    let flag = reply
        .notifications
        .iter()
        .find(|(handle, _)| *handle == 11)
        .ok_or_else(|| anyhow!("FLAG ausente na segunda notificação"))?
        .1
        .clone();
    assert_eq!(flag.value, Some(TestValue::Bool(true)));
    assert_eq!(flag.source_timestamp, Some(datetime_from_ms(100)));
    let count = reply
        .notifications
        .iter()
        .find(|(handle, _)| *handle == 12)
        .ok_or_else(|| anyhow!("COUNT ausente na segunda notificação"))?
        .1
        .clone();
    assert_eq!(count.value, Some(TestValue::Int16(7)));

    // No changes for maxKeepAliveCount cycles produce a keep-alive with the
    // next sequence number and empty notification data.
    send_publish_pending(&mut client, &token, 102).await?;
    tick_until(&device, 200)?;
    let reply = parse_publish_reply(&read_chunk(&mut client.stream).await?)?;
    assert_eq!(reply.request_handle, 102);
    assert_eq!(reply.subscription_id, subscription.id);
    assert_eq!(reply.sequence_number, 3);
    assert_eq!(reply.publish_time, datetime_from_ms(200));
    assert!(reply.notifications.is_empty());
    assert!(reply.results.is_empty());
    assert_eq!(reply.available_sequences, vec![1, 2]);
    Ok(())
}

fn parse_status_array(chunk: &Chunk, service_id: u32) -> Result<Vec<u32>> {
    let mut decoded = decode_msg(chunk)?;
    if decoded.status != STATUS_GOOD {
        bail!("serviço de assinatura falhou: 0x{:08x}", decoded.status);
    }
    if decoded.service_id != service_id {
        bail!("resposta inesperada de assinatura: {}", decoded.service_id);
    }
    let count = decoded.reader.count()?;
    let mut results = Vec::with_capacity(count);
    for _ in 0..count {
        results.push(decoded.reader.u32()?);
    }
    let diagnostics = decoded.reader.count()?;
    if diagnostics != 0 {
        bail!("diagnósticos inesperados na assinatura");
    }
    decoded.reader.finish()?;
    Ok(results)
}

#[tokio::test]
async fn pending_publish_does_not_block_scan_or_other_clients() -> Result<()> {
    let project = test_project()?;
    let (address, device) = start_server(&project, false, Limits::default()).await?;
    let (mut client, token) = open_session(address).await?;
    let subscription = create_subscription(&mut client, &token, 50.0, 0, 10, 0, true).await?;
    let created = create_monitored_items(
        &mut client,
        &token,
        subscription.id,
        0,
        &[MonitoredRequest::tag("FLAG", 1)],
    )
    .await?;
    assert_eq!(created[0].status, STATUS_GOOD);

    send_publish_pending(&mut client, &token, 200).await?;
    let values = read_attributes(&mut client, &token, 3, &[(tag_node("FLAG"), 13)]).await?;
    assert_eq!(values[0].value, Some(TestValue::Bool(false)));

    let (mut other, other_token) = open_session(address).await?;
    let other_values =
        read_attributes(&mut other, &other_token, 3, &[(tag_node("COUNT"), 13)]).await?;
    assert_eq!(other_values[0].value, Some(TestValue::Int16(0)));

    let ticker = {
        let device = Arc::clone(&device);
        tokio::spawn(async move {
            while device_now(&device)? < 50 {
                tokio::time::sleep(Duration::from_millis(5)).await;
                device.tick(&mut VecDeque::new())?;
            }
            device_now(&device)
        })
    };
    let chunk = timeout(Duration::from_secs(2), read_chunk(&mut client.stream)).await??;
    let reply = parse_publish_reply(&chunk)?;
    assert_eq!(reply.request_handle, 200);
    assert_eq!(reply.subscription_id, subscription.id);
    assert_eq!(reply.notifications.len(), 1);
    assert_eq!(reply.notifications[0].1.value, Some(TestValue::Bool(false)));
    let now = ticker.await??;
    assert!(now >= 50, "o relógio virtual parou em {now} ms");

    let values = read_attributes(&mut client, &token, 3, &[(tag_node("FLAG"), 13)]).await?;
    assert_eq!(values[0].status, STATUS_GOOD);
    Ok(())
}

#[tokio::test]
async fn subscription_requests_validate_errors_and_limits() -> Result<()> {
    let project = test_project()?;
    let (address, _device) = start_server(&project, false, Limits::default()).await?;
    let mut client = Client::connect_ready(address).await?;
    let session = create_session(&mut client, address).await?;
    let token = session.token;

    // Subscription services require an activated session.
    let chunk = client
        .send_message(protocol::SERVICE_CREATE_SUBSCRIPTION_REQUEST, |writer| {
            write_create_subscription(
                writer,
                &token,
                70,
                &CreateSubscriptionParams {
                    interval: 50.0,
                    lifetime: 3,
                    keep_alive: 2,
                    max_notifications: 0,
                    enabled: true,
                },
            );
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_SESSION_NOT_ACTIVATED);
    activate_session(&mut client, &token).await?;

    // Publish without any subscription fails at service level.
    let chunk = client
        .send_message(protocol::SERVICE_PUBLISH_REQUEST, |writer| {
            request_header(writer, &token, 71);
            writer.i32(0);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_NO_SUBSCRIPTION);

    // Publishing interval, lifetime and keep-alive counts are revised.
    let first = create_subscription(&mut client, &token, -5.0, 0, 50, 0, true).await?;
    assert_eq!(first.revised_interval, 50.0);
    assert_eq!(first.revised_keep_alive, 50);
    assert_eq!(first.revised_lifetime, 150);
    let second = create_subscription(&mut client, &token, f64::NAN, 1, 0, 0, true).await?;
    assert_eq!(second.revised_interval, 50.0);
    assert_eq!(second.revised_keep_alive, 1);
    assert_eq!(second.revised_lifetime, 3);
    let third = create_subscription(&mut client, &token, 999_999.0, 500, 101, 0, true).await?;
    assert_eq!(third.revised_interval, 60_000.0);
    assert_eq!(third.revised_keep_alive, 100);
    assert_eq!(third.revised_lifetime, 500);
    let fourth = create_subscription(&mut client, &token, 100.0, 20, 5, 0, true).await?;
    assert_eq!(fourth.revised_interval, 100.0);
    assert_eq!(fourth.revised_keep_alive, 5);
    assert_eq!(fourth.revised_lifetime, 20);

    let chunk = client
        .send_message(protocol::SERVICE_CREATE_SUBSCRIPTION_REQUEST, |writer| {
            write_create_subscription(
                writer,
                &token,
                72,
                &CreateSubscriptionParams {
                    interval: 50.0,
                    lifetime: 3,
                    keep_alive: 2,
                    max_notifications: 0,
                    enabled: true,
                },
            );
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_TOO_MANY_SUBSCRIPTIONS);

    let chunk = client
        .send_message(protocol::SERVICE_DELETE_SUBSCRIPTIONS_REQUEST, |writer| {
            request_header(writer, &token, 73);
            writer.i32(2);
            writer.u32(second.id);
            writer.u32(999);
        })
        .await?;
    assert_eq!(
        parse_status_array(&chunk, protocol::SERVICE_DELETE_SUBSCRIPTIONS_RESPONSE)?,
        vec![STATUS_GOOD, STATUS_BAD_SUBSCRIPTION_ID_INVALID]
    );

    // Deleting freed a slot and deleting all subscriptions clears the session.
    let fifth = create_subscription(&mut client, &token, 50.0, 10, 2, 0, true).await?;
    assert_eq!(fifth.id, 5);
    let chunk = client
        .send_message(protocol::SERVICE_SET_PUBLISHING_MODE_REQUEST, |writer| {
            request_header(writer, &token, 74);
            writer.bool(false);
            writer.i32(2);
            writer.u32(first.id);
            writer.u32(999);
        })
        .await?;
    assert_eq!(
        parse_status_array(&chunk, protocol::SERVICE_SET_PUBLISHING_MODE_RESPONSE)?,
        vec![STATUS_GOOD, STATUS_BAD_SUBSCRIPTION_ID_INVALID]
    );
    let chunk = client
        .send_message(protocol::SERVICE_SET_PUBLISHING_MODE_REQUEST, |writer| {
            request_header(writer, &token, 75);
            writer.bool(true);
            writer.i32(1);
            writer.u32(first.id);
        })
        .await?;
    assert_eq!(
        parse_status_array(&chunk, protocol::SERVICE_SET_PUBLISHING_MODE_RESPONSE)?,
        vec![STATUS_GOOD]
    );

    // CreateMonitoredItems errors are per item and leave valid siblings alive.
    let chunk = client
        .send_message(protocol::SERVICE_CREATE_MONITORED_ITEMS_REQUEST, |writer| {
            request_header(writer, &token, 76);
            writer.u32(first.id);
            writer.u32(0);
            writer.i32(0);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_NOTHING_TO_DO);

    let chunk = client
        .send_message(protocol::SERVICE_CREATE_MONITORED_ITEMS_REQUEST, |writer| {
            request_header(writer, &token, 77);
            writer.u32(999);
            writer.u32(0);
            writer.i32(1);
            write_monitored_request(writer, &MonitoredRequest::tag("FLAG", 1));
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_SUBSCRIPTION_ID_INVALID);

    let chunk = client
        .send_message(protocol::SERVICE_CREATE_MONITORED_ITEMS_REQUEST, |writer| {
            request_header(writer, &token, 78);
            writer.u32(first.id);
            writer.u32(4);
            writer.i32(1);
            write_monitored_request(writer, &MonitoredRequest::tag("FLAG", 1));
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_TIMESTAMPS_TO_RETURN_INVALID);

    let unknown = MonitoredRequest {
        node: tag_node("NOPE"),
        ..MonitoredRequest::tag("FLAG", 2)
    };
    let objects = MonitoredRequest {
        node: map::OBJECTS_FOLDER.clone(),
        ..MonitoredRequest::tag("FLAG", 3)
    };
    let wrong_attribute = MonitoredRequest {
        attribute: 14,
        ..MonitoredRequest::tag("FLAG", 4)
    };
    let index_range = MonitoredRequest {
        index_range: "0:1".into(),
        ..MonitoredRequest::tag("FLAG", 5)
    };
    let encoding = MonitoredRequest {
        encoding: "Default Binary".into(),
        ..MonitoredRequest::tag("FLAG", 6)
    };
    let wrong_mode = MonitoredRequest {
        mode: 3,
        ..MonitoredRequest::tag("FLAG", 7)
    };
    let unsupported_filter = MonitoredRequest::tag("FLAG", 8).filter(standard(999), Vec::new());
    let bad_trigger = MonitoredRequest::tag("FLAG", 9).trigger(3);
    let mut deadband_body = Writer::new();
    deadband_body.u32(1);
    deadband_body.u32(1);
    deadband_body.f64(0.0);
    let deadband = MonitoredRequest::tag("FLAG", 10).filter(
        standard(protocol::DATA_CHANGE_FILTER_ENCODING_BINARY),
        deadband_body.into_bytes(),
    );
    let malformed = MonitoredRequest::tag("FLAG", 11).filter(
        standard(protocol::DATA_CHANGE_FILTER_ENCODING_BINARY),
        vec![1, 0],
    );
    let timestamp_trigger = MonitoredRequest::tag("FLAG", 12).trigger(2);
    let sampling = MonitoredRequest {
        mode: 1,
        queue_size: 5,
        discard_oldest: false,
        ..MonitoredRequest::tag("FLAG", 13)
    };
    let disabled = MonitoredRequest {
        mode: 0,
        ..MonitoredRequest::tag("FLAG", 14)
    };
    let status_trigger = MonitoredRequest::tag("FLAG", 15).trigger(0);
    let requests = [
        MonitoredRequest::tag("FLAG", 1),
        unknown,
        objects,
        wrong_attribute,
        index_range,
        encoding,
        wrong_mode,
        unsupported_filter,
        bad_trigger,
        deadband,
        malformed,
        timestamp_trigger,
        sampling,
        disabled,
        status_trigger,
    ];
    let results = create_monitored_items(&mut client, &token, first.id, 0, &requests).await?;
    let statuses: Vec<_> = results.iter().map(|result| result.status).collect();
    assert_eq!(
        statuses,
        vec![
            STATUS_GOOD,
            STATUS_BAD_NODE_ID_UNKNOWN,
            STATUS_BAD_ATTRIBUTE_ID_INVALID,
            STATUS_BAD_ATTRIBUTE_ID_INVALID,
            STATUS_BAD_INDEX_RANGE_INVALID,
            STATUS_BAD_DATA_ENCODING_UNSUPPORTED,
            STATUS_BAD_MONITORING_MODE_INVALID,
            STATUS_BAD_MONITORED_ITEM_FILTER_UNSUPPORTED,
            STATUS_BAD_MONITORED_ITEM_FILTER_INVALID,
            STATUS_BAD_DEADBAND_FILTER_INVALID,
            STATUS_BAD_MONITORED_ITEM_FILTER_INVALID,
            STATUS_GOOD,
            STATUS_GOOD,
            STATUS_GOOD,
            STATUS_GOOD,
        ]
    );
    assert_eq!(
        results
            .iter()
            .filter(|r| r.status == STATUS_GOOD)
            .map(|r| r.id)
            .collect::<Vec<_>>(),
        vec![1, 2, 3, 4, 5]
    );
    assert!(
        results
            .iter()
            .filter(|r| r.status == STATUS_GOOD)
            .all(|r| r.queue_size == 1)
    );

    let chunk = client
        .send_message(protocol::SERVICE_DELETE_MONITORED_ITEMS_REQUEST, |writer| {
            request_header(writer, &token, 79);
            writer.u32(999);
            writer.i32(1);
            writer.u32(1);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_SUBSCRIPTION_ID_INVALID);
    let chunk = client
        .send_message(protocol::SERVICE_DELETE_MONITORED_ITEMS_REQUEST, |writer| {
            request_header(writer, &token, 80);
            writer.u32(first.id);
            writer.i32(2);
            writer.u32(1);
            writer.u32(999);
        })
        .await?;
    assert_eq!(
        parse_status_array(&chunk, protocol::SERVICE_DELETE_MONITORED_ITEMS_RESPONSE)?,
        vec![STATUS_GOOD, STATUS_BAD_MONITORED_ITEM_ID_INVALID]
    );

    // Closing the session drops its subscriptions; a new session starts clean.
    close_session(&mut client, &token).await?;
    let renewed = create_session(&mut client, address).await?;
    activate_session(&mut client, &renewed.token).await?;
    let chunk = client
        .send_message(protocol::SERVICE_DELETE_SUBSCRIPTIONS_REQUEST, |writer| {
            request_header(writer, &renewed.token, 81);
            writer.i32(1);
            writer.u32(first.id);
        })
        .await?;
    assert_eq!(
        parse_status_array(&chunk, protocol::SERVICE_DELETE_SUBSCRIPTIONS_RESPONSE)?,
        vec![STATUS_BAD_SUBSCRIPTION_ID_INVALID]
    );
    Ok(())
}

#[tokio::test]
async fn subscription_monitored_item_and_publish_queues_are_bounded() -> Result<()> {
    let project = test_project()?;
    let (address, _device) = start_server(&project, false, Limits::default()).await?;
    let (mut client, token) = open_session(address).await?;
    let subscription = create_subscription(&mut client, &token, 50.0, 0, 10, 0, true).await?;
    let requests: Vec<_> = (0..257)
        .map(|index| MonitoredRequest::tag("FLAG", 1000 + index))
        .collect();
    let results =
        create_monitored_items(&mut client, &token, subscription.id, 0, &requests).await?;
    assert_eq!(results.len(), 257);
    assert!(results[..256].iter().all(|r| r.status == STATUS_GOOD));
    assert_eq!(results[255].id, 256);
    assert_eq!(results[256].status, STATUS_BAD_TOO_MANY_MONITORED_ITEMS);
    assert_eq!(results[256].id, 0);
    let refused = create_monitored_items(
        &mut client,
        &token,
        subscription.id,
        0,
        &[MonitoredRequest::tag("FLAG", 1)],
    )
    .await?;
    assert_eq!(refused[0].status, STATUS_BAD_TOO_MANY_MONITORED_ITEMS);

    let chunk = client
        .send_message(protocol::SERVICE_DELETE_MONITORED_ITEMS_REQUEST, |writer| {
            request_header(writer, &token, 90);
            writer.u32(subscription.id);
            writer.i32(1);
            writer.u32(1);
        })
        .await?;
    assert_eq!(
        parse_status_array(&chunk, protocol::SERVICE_DELETE_MONITORED_ITEMS_RESPONSE)?,
        vec![STATUS_GOOD]
    );
    let created = create_monitored_items(
        &mut client,
        &token,
        subscription.id,
        0,
        &[MonitoredRequest::tag("FLAG", 1)],
    )
    .await?;
    assert_eq!(created[0].status, STATUS_GOOD);
    assert_eq!(created[0].id, 257);

    // A session can hold at most eight queued Publish requests.
    let second = create_subscription(&mut client, &token, 50.0, 0, 50, 0, true).await?;
    for handle in 0..8 {
        send_publish_pending(&mut client, &token, 120 + handle).await?;
    }
    let chunk = client
        .send_message(protocol::SERVICE_PUBLISH_REQUEST, |writer| {
            request_header(writer, &token, 128);
            writer.i32(0);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_TOO_MANY_PUBLISH_REQUESTS);
    assert_eq!(decoded.request_handle, 128);
    assert_ne!(second.id, subscription.id);
    Ok(())
}

#[tokio::test]
async fn set_publishing_mode_and_sampling_mode_gate_data_changes() -> Result<()> {
    let project = test_project()?;
    let (address, device) = start_server(&project, false, Limits::default()).await?;
    let (mut client, token) = open_session(address).await?;
    let subscription = create_subscription(&mut client, &token, 50.0, 0, 2, 0, true).await?;
    let created = create_monitored_items(
        &mut client,
        &token,
        subscription.id,
        0,
        &[
            MonitoredRequest::tag("FLAG", 1),
            MonitoredRequest {
                mode: 1,
                ..MonitoredRequest::tag("COUNT", 2)
            },
        ],
    )
    .await?;
    assert_eq!(created[0].status, STATUS_GOOD);
    assert_eq!(created[1].status, STATUS_GOOD);

    send_publish_pending(&mut client, &token, 300).await?;
    tick_until(&device, 50)?;
    let reply = parse_publish_reply(&read_chunk(&mut client.stream).await?)?;
    assert_eq!(reply.sequence_number, 1);
    assert_eq!(reply.notifications.len(), 1);
    assert_eq!(reply.notifications[0].0, 1);

    let chunk = client
        .send_message(protocol::SERVICE_SET_PUBLISHING_MODE_REQUEST, |writer| {
            request_header(writer, &token, 301);
            writer.bool(false);
            writer.i32(1);
            writer.u32(subscription.id);
        })
        .await?;
    assert_eq!(
        parse_status_array(&chunk, protocol::SERVICE_SET_PUBLISHING_MODE_RESPONSE)?,
        vec![STATUS_GOOD]
    );

    set_memory(&device, "FLAG", Value::Bool(true))?;
    send_publish_pending(&mut client, &token, 302).await?;
    tick_until(&device, 150)?;
    let reply = parse_publish_reply(&read_chunk(&mut client.stream).await?)?;
    assert_eq!(reply.request_handle, 302);
    assert_eq!(reply.sequence_number, 2);
    assert!(reply.notifications.is_empty());
    assert!(reply.results.is_empty());

    let chunk = client
        .send_message(protocol::SERVICE_SET_PUBLISHING_MODE_REQUEST, |writer| {
            request_header(writer, &token, 303);
            writer.bool(true);
            writer.i32(1);
            writer.u32(subscription.id);
        })
        .await?;
    assert_eq!(
        parse_status_array(&chunk, protocol::SERVICE_SET_PUBLISHING_MODE_RESPONSE)?,
        vec![STATUS_GOOD]
    );
    send_publish_pending(&mut client, &token, 304).await?;
    tick_until(&device, 250)?;
    let reply = parse_publish_reply(&read_chunk(&mut client.stream).await?)?;
    assert_eq!(reply.request_handle, 304);
    assert_eq!(reply.sequence_number, 2);
    assert_eq!(reply.notifications.len(), 1);
    assert_eq!(reply.notifications[0].0, 1);
    assert_eq!(reply.notifications[0].1.value, Some(TestValue::Bool(true)));
    Ok(())
}

#[tokio::test]
async fn max_notifications_per_publish_splits_messages() -> Result<()> {
    let project = test_project()?;
    let (address, device) = start_server(&project, false, Limits::default()).await?;
    let (mut client, token) = open_session(address).await?;
    let subscription = create_subscription(&mut client, &token, 50.0, 0, 10, 1, true).await?;
    let created = create_monitored_items(
        &mut client,
        &token,
        subscription.id,
        0,
        &[
            MonitoredRequest::tag("FLAG", 11),
            MonitoredRequest::tag("COUNT", 12),
        ],
    )
    .await?;
    assert!(created.iter().all(|r| r.status == STATUS_GOOD));

    send_publish_pending(&mut client, &token, 500).await?;
    tick_until(&device, 50)?;
    let reply = parse_publish_reply(&read_chunk(&mut client.stream).await?)?;
    assert_eq!(reply.request_handle, 500);
    assert_eq!(reply.sequence_number, 1);
    assert_eq!(reply.notifications.len(), 1);
    assert_eq!(reply.notifications[0].0, 11);
    assert_eq!(reply.results, vec![STATUS_GOOD]);
    assert!(reply.more_notifications);

    send_publish_pending(&mut client, &token, 501).await?;
    tick_until(&device, 100)?;
    let reply = parse_publish_reply(&read_chunk(&mut client.stream).await?)?;
    assert_eq!(reply.request_handle, 501);
    assert_eq!(reply.sequence_number, 2);
    assert_eq!(reply.notifications.len(), 1);
    assert_eq!(reply.notifications[0].0, 12);
    assert_eq!(reply.results, vec![STATUS_GOOD]);
    assert!(!reply.more_notifications);
    Ok(())
}

#[tokio::test]
async fn set_publishing_mode_disable_keeps_unsent_initial_change_and_sequence() -> Result<()> {
    let project = test_project()?;
    let (address, device) = start_server(&project, false, Limits::default()).await?;
    let (mut client, token) = open_session(address).await?;
    let subscription = create_subscription(&mut client, &token, 50.0, 0, 2, 0, true).await?;
    let created = create_monitored_items(
        &mut client,
        &token,
        subscription.id,
        0,
        &[MonitoredRequest::tag("FLAG", 11)],
    )
    .await?;
    assert_eq!(created[0].status, STATUS_GOOD);

    // Let the server build the initial DataChange without any Publish pending.
    tick_until(&device, 50)?;
    let _ = read_attributes(&mut client, &token, 3, &[(tag_node("FLAG"), 13)]).await?;

    // Disabling drops the unsent message, resamples the item and does not
    // consume sequence number 1.
    let chunk = client
        .send_message(protocol::SERVICE_SET_PUBLISHING_MODE_REQUEST, |writer| {
            request_header(writer, &token, 900);
            writer.bool(false);
            writer.i32(1);
            writer.u32(subscription.id);
        })
        .await?;
    assert_eq!(
        parse_status_array(&chunk, protocol::SERVICE_SET_PUBLISHING_MODE_RESPONSE)?,
        vec![STATUS_GOOD]
    );
    send_publish_pending(&mut client, &token, 901).await?;
    tick_until(&device, 150)?;
    let reply = parse_publish_reply(&read_chunk(&mut client.stream).await?)?;
    assert_eq!(reply.request_handle, 901);
    assert_eq!(reply.sequence_number, 1);
    assert!(reply.notifications.is_empty());
    assert!(reply.results.is_empty());

    // Re-enabling reports the resampled value as the first DataChange (seq 1).
    let chunk = client
        .send_message(protocol::SERVICE_SET_PUBLISHING_MODE_REQUEST, |writer| {
            request_header(writer, &token, 902);
            writer.bool(true);
            writer.i32(1);
            writer.u32(subscription.id);
        })
        .await?;
    assert_eq!(
        parse_status_array(&chunk, protocol::SERVICE_SET_PUBLISHING_MODE_RESPONSE)?,
        vec![STATUS_GOOD]
    );
    send_publish_pending(&mut client, &token, 903).await?;
    tick_until(&device, 250)?;
    let reply = parse_publish_reply(&read_chunk(&mut client.stream).await?)?;
    assert_eq!(reply.request_handle, 903);
    assert_eq!(reply.sequence_number, 1);
    assert_eq!(reply.results, vec![STATUS_GOOD]);
    assert_eq!(reply.notifications.len(), 1);
    assert_eq!(reply.notifications[0].0, 11);
    assert_eq!(reply.notifications[0].1.value, Some(TestValue::Bool(false)));
    Ok(())
}

#[tokio::test]
async fn republish_and_acknowledgements_manage_retransmission() -> Result<()> {
    let project = test_project()?;
    let (address, device) = start_server(&project, false, Limits::default()).await?;
    let (mut client, token) = open_session(address).await?;
    let subscription = create_subscription(&mut client, &token, 50.0, 0, 10, 0, true).await?;
    let created = create_monitored_items(
        &mut client,
        &token,
        subscription.id,
        0,
        &[MonitoredRequest::tag("FLAG", 11)],
    )
    .await?;
    assert_eq!(created[0].status, STATUS_GOOD);

    send_publish_pending(&mut client, &token, 600).await?;
    tick_until(&device, 50)?;
    let first = parse_publish_reply(&read_chunk(&mut client.stream).await?)?;
    assert_eq!(first.sequence_number, 1);
    assert_eq!(first.available_sequences, vec![1]);

    let chunk = client
        .send_message(protocol::SERVICE_REPUBLISH_REQUEST, |writer| {
            request_header(writer, &token, 601);
            writer.u32(subscription.id);
            writer.u32(1);
        })
        .await?;
    let republished = parse_republish_reply(&chunk)?;
    assert_eq!(republished.request_handle, 601);
    assert_eq!(republished.sequence_number, 1);
    assert_eq!(republished.publish_time, datetime_from_ms(50));
    assert_eq!(republished.notifications.len(), 1);
    assert_eq!(republished.notifications[0].0, 11);
    assert_eq!(
        republished.notifications[0].1.value,
        Some(TestValue::Bool(false))
    );

    // Acknowledge sequence 1 and change FLAG: the next Publish response drops
    // the acknowledged sequence and carries the new one.
    set_memory(&device, "FLAG", Value::Bool(true))?;
    client
        .send_only(protocol::SERVICE_PUBLISH_REQUEST, |writer| {
            request_header(writer, &token, 602);
            writer.i32(1);
            writer.u32(subscription.id);
            writer.u32(1);
        })
        .await?;
    tick_until(&device, 100)?;
    let second = parse_publish_reply(&read_chunk(&mut client.stream).await?)?;
    assert_eq!(second.request_handle, 602);
    assert_eq!(second.sequence_number, 2);
    assert_eq!(second.available_sequences, vec![2]);
    assert_eq!(second.notifications.len(), 1);
    assert_eq!(second.notifications[0].1.value, Some(TestValue::Bool(true)));

    let chunk = client
        .send_message(protocol::SERVICE_REPUBLISH_REQUEST, |writer| {
            request_header(writer, &token, 603);
            writer.u32(subscription.id);
            writer.u32(1);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_MESSAGE_NOT_AVAILABLE);
    assert_eq!(decoded.request_handle, 603);

    let chunk = client
        .send_message(protocol::SERVICE_REPUBLISH_REQUEST, |writer| {
            request_header(writer, &token, 604);
            writer.u32(subscription.id);
            writer.u32(2);
        })
        .await?;
    let republished = parse_republish_reply(&chunk)?;
    assert_eq!(republished.sequence_number, 2);
    assert_eq!(republished.notifications.len(), 1);

    let chunk = client
        .send_message(protocol::SERVICE_REPUBLISH_REQUEST, |writer| {
            request_header(writer, &token, 605);
            writer.u32(999);
            writer.u32(1);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_SUBSCRIPTION_ID_INVALID);
    Ok(())
}

#[tokio::test]
async fn modify_subscription_and_monitored_items_and_monitoring_mode() -> Result<()> {
    let project = test_project()?;
    let (address, device) = start_server(&project, false, Limits::default()).await?;
    let (mut client, token) = open_session(address).await?;
    let subscription = create_subscription(&mut client, &token, 50.0, 0, 2, 0, true).await?;

    // ModifySubscription revises the same limits as CreateSubscription.
    let chunk = client
        .send_message(protocol::SERVICE_MODIFY_SUBSCRIPTION_REQUEST, |writer| {
            request_header(writer, &token, 700);
            writer.u32(subscription.id);
            writer.f64(999_999.0);
            writer.u32(0);
            writer.u32(101);
            writer.u32(5);
            writer.u8(0);
        })
        .await?;
    let mut decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.status, STATUS_GOOD);
    assert_eq!(
        decoded.service_id,
        protocol::SERVICE_MODIFY_SUBSCRIPTION_RESPONSE
    );
    assert_eq!(decoded.reader.f64()?, 60_000.0);
    assert_eq!(decoded.reader.u32()?, 300);
    assert_eq!(decoded.reader.u32()?, 100);
    decoded.reader.finish()?;

    let chunk = client
        .send_message(protocol::SERVICE_MODIFY_SUBSCRIPTION_REQUEST, |writer| {
            request_header(writer, &token, 701);
            writer.u32(subscription.id);
            writer.f64(50.0);
            writer.u32(10);
            writer.u32(2);
            writer.u32(0);
            writer.u8(0);
        })
        .await?;
    let mut decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.status, STATUS_GOOD);
    assert_eq!(decoded.reader.f64()?, 50.0);
    assert_eq!(decoded.reader.u32()?, 10);
    assert_eq!(decoded.reader.u32()?, 2);
    decoded.reader.finish()?;

    let chunk = client
        .send_message(protocol::SERVICE_MODIFY_SUBSCRIPTION_REQUEST, |writer| {
            request_header(writer, &token, 702);
            writer.u32(999);
            writer.f64(50.0);
            writer.u32(10);
            writer.u32(2);
            writer.u32(0);
            writer.u8(0);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_SUBSCRIPTION_ID_INVALID);

    let created = create_monitored_items(
        &mut client,
        &token,
        subscription.id,
        0,
        &[MonitoredRequest::tag("FLAG", 7)],
    )
    .await?;
    assert_eq!(created[0].status, STATUS_GOOD);
    assert_eq!(created[0].id, 1);

    // ModifyMonitoredItems updates clientHandle, sampling interval, filter and
    // timestampsToReturn; unknown ids fail per item.
    let modified = MonitoredRequest {
        client_handle: 77,
        sampling_interval: 2.0,
        queue_size: 5,
        discard_oldest: false,
        ..MonitoredRequest::tag("FLAG", 77)
    };
    let bad_filter = MonitoredRequest::tag("FLAG", 88).trigger(9);
    let chunk = client
        .send_message(protocol::SERVICE_MODIFY_MONITORED_ITEMS_REQUEST, |writer| {
            request_header(writer, &token, 703);
            writer.u32(subscription.id);
            writer.u32(1);
            writer.i32(3);
            writer.u32(1);
            write_monitoring_parameters(writer, &modified);
            writer.u32(999);
            write_monitoring_parameters(writer, &modified);
            writer.u32(1);
            write_monitoring_parameters(writer, &bad_filter);
        })
        .await?;
    let mut decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.status, STATUS_GOOD);
    assert_eq!(
        decoded.service_id,
        protocol::SERVICE_MODIFY_MONITORED_ITEMS_RESPONSE
    );
    let count = decoded.reader.count()?;
    assert_eq!(count, 3);
    assert_eq!(decoded.reader.u32()?, STATUS_GOOD);
    assert_eq!(decoded.reader.f64()?, 50.0);
    assert_eq!(decoded.reader.u32()?, 1);
    let (filter_type, filter_body) = decoded.reader.extension_object()?;
    assert!(filter_type.is_null() && filter_body.is_none());
    assert_eq!(decoded.reader.u32()?, STATUS_BAD_MONITORED_ITEM_ID_INVALID);
    assert_eq!(decoded.reader.f64()?, 0.0);
    assert_eq!(decoded.reader.u32()?, 0);
    let _ = decoded.reader.extension_object()?;
    assert_eq!(
        decoded.reader.u32()?,
        STATUS_BAD_MONITORED_ITEM_FILTER_INVALID
    );
    assert_eq!(decoded.reader.f64()?, 0.0);
    assert_eq!(decoded.reader.u32()?, 0);
    let _ = decoded.reader.extension_object()?;
    assert_eq!(decoded.reader.count()?, 0);
    decoded.reader.finish()?;

    let chunk = client
        .send_message(protocol::SERVICE_MODIFY_MONITORED_ITEMS_REQUEST, |writer| {
            request_header(writer, &token, 704);
            writer.u32(999);
            writer.u32(1);
            writer.i32(1);
            writer.u32(1);
            write_monitoring_parameters(writer, &modified);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_SUBSCRIPTION_ID_INVALID);

    // The modified item reports with the new clientHandle and server timestamp.
    send_publish_pending(&mut client, &token, 705).await?;
    tick_until(&device, 50)?;
    let reply = parse_publish_reply(&read_chunk(&mut client.stream).await?)?;
    assert_eq!(reply.request_handle, 705);
    assert_eq!(reply.sequence_number, 1);
    assert_eq!(reply.notifications.len(), 1);
    assert_eq!(reply.notifications[0].0, 77);
    assert_eq!(reply.notifications[0].1.value, Some(TestValue::Bool(false)));
    assert!(reply.notifications[0].1.source_timestamp.is_none());
    assert!(reply.notifications[0].1.server_timestamp.is_some());

    // SetMonitoringMode: invalid mode/id/subscription and mode transitions.
    let chunk = client
        .send_message(protocol::SERVICE_SET_MONITORING_MODE_REQUEST, |writer| {
            request_header(writer, &token, 706);
            writer.u32(subscription.id);
            writer.u32(3);
            writer.i32(1);
            writer.u32(1);
        })
        .await?;
    let decoded = decode_msg(&chunk)?;
    assert_eq!(decoded.service_id, protocol::SERVICE_FAULT);
    assert_eq!(decoded.status, STATUS_BAD_MONITORING_MODE_INVALID);

    let chunk = client
        .send_message(protocol::SERVICE_SET_MONITORING_MODE_REQUEST, |writer| {
            request_header(writer, &token, 707);
            writer.u32(subscription.id);
            writer.u32(1);
            writer.i32(2);
            writer.u32(1);
            writer.u32(999);
        })
        .await?;
    assert_eq!(
        parse_status_array(&chunk, protocol::SERVICE_SET_MONITORING_MODE_RESPONSE)?,
        vec![STATUS_GOOD, STATUS_BAD_MONITORED_ITEM_ID_INVALID]
    );

    // Sampling mode suppresses the change; the next two cycles keep-alive.
    set_memory(&device, "FLAG", Value::Bool(true))?;
    send_publish_pending(&mut client, &token, 708).await?;
    tick_until(&device, 150)?;
    let reply = parse_publish_reply(&read_chunk(&mut client.stream).await?)?;
    assert_eq!(reply.request_handle, 708);
    assert_eq!(reply.sequence_number, 2);
    assert!(reply.notifications.is_empty());
    assert!(reply.results.is_empty());

    let chunk = client
        .send_message(protocol::SERVICE_SET_MONITORING_MODE_REQUEST, |writer| {
            request_header(writer, &token, 709);
            writer.u32(subscription.id);
            writer.u32(2);
            writer.i32(1);
            writer.u32(1);
        })
        .await?;
    assert_eq!(
        parse_status_array(&chunk, protocol::SERVICE_SET_MONITORING_MODE_RESPONSE)?,
        vec![STATUS_GOOD]
    );
    send_publish_pending(&mut client, &token, 710).await?;
    tick_until(&device, 200)?;
    let reply = parse_publish_reply(&read_chunk(&mut client.stream).await?)?;
    assert_eq!(reply.request_handle, 710);
    assert_eq!(reply.sequence_number, 2);
    assert_eq!(reply.notifications.len(), 1);
    assert_eq!(reply.notifications[0].0, 77);
    assert_eq!(reply.notifications[0].1.value, Some(TestValue::Bool(true)));
    Ok(())
}

#[tokio::test]
async fn deleting_monitored_item_drops_unsent_notifications() -> Result<()> {
    let project = test_project()?;
    let (address, device) = start_server(&project, false, Limits::default()).await?;
    let (mut client, token) = open_session(address).await?;
    let subscription = create_subscription(&mut client, &token, 50.0, 0, 5, 0, true).await?;
    let created = create_monitored_items(
        &mut client,
        &token,
        subscription.id,
        0,
        &[
            MonitoredRequest::tag("FLAG", 11),
            MonitoredRequest::tag("COUNT", 12),
        ],
    )
    .await?;
    assert!(created.iter().all(|r| r.status == STATUS_GOOD));

    // Build the initial DataChange without a pending Publish, then delete FLAG
    // before the queued message is sent.
    tick_until(&device, 50)?;
    let _ = read_attributes(&mut client, &token, 3, &[(tag_node("FLAG"), 13)]).await?;
    let chunk = client
        .send_message(protocol::SERVICE_DELETE_MONITORED_ITEMS_REQUEST, |writer| {
            request_header(writer, &token, 950);
            writer.u32(subscription.id);
            writer.i32(1);
            writer.u32(created[0].id);
        })
        .await?;
    assert_eq!(
        parse_status_array(&chunk, protocol::SERVICE_DELETE_MONITORED_ITEMS_RESPONSE)?,
        vec![STATUS_GOOD]
    );

    send_publish_pending(&mut client, &token, 951).await?;
    let reply = parse_publish_reply(&read_chunk(&mut client.stream).await?)?;
    assert_eq!(reply.request_handle, 951);
    assert_eq!(reply.sequence_number, 1);
    assert_eq!(reply.notifications.len(), 1);
    assert_eq!(reply.notifications[0].0, 12);
    Ok(())
}
