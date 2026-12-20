use super::{
    map,
    protocol::{self, Limits},
    server,
};
use crate::device::Device;
use anyhow::{Context, Result, anyhow, bail};
use clp_core::{ProcessImage, Value};
use clp_scenario::{LESSONS, Project, Simulation, Variable};
use std::{
    collections::VecDeque,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
    time::timeout,
};

const CTX: [u8; 8] = *b"clpsim01";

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

struct Reply {
    header: protocol::Header,
    data: Vec<u8>,
}

fn parse_reply(raw: &[u8]) -> Result<Reply> {
    let header_bytes: [u8; protocol::HEADER_LEN] = raw
        .get(..protocol::HEADER_LEN)
        .context("short encapsulation header")?
        .try_into()
        .context("header length")?;
    let header = protocol::Header::parse(&header_bytes);
    let data = raw
        .get(protocol::HEADER_LEN..)
        .context("missing encapsulation data")?
        .to_vec();
    Ok(Reply { header, data })
}

async fn read_frame(stream: &mut TcpStream) -> Result<Vec<u8>> {
    let mut header = [0_u8; protocol::HEADER_LEN];
    timeout(Duration::from_secs(2), stream.read_exact(&mut header)).await??;
    let parsed = protocol::Header::parse(&header);
    let length = usize::from(parsed.length);
    let mut data = vec![0_u8; length];
    if length > 0 {
        timeout(Duration::from_secs(2), stream.read_exact(&mut data)).await??;
    }
    let mut frame = header.to_vec();
    frame.extend_from_slice(&data);
    Ok(frame)
}

async fn write_frame(stream: &mut TcpStream, frame: &[u8]) -> Result<()> {
    timeout(Duration::from_secs(2), stream.write_all(frame)).await??;
    Ok(())
}

async fn start_server(
    project: &Project,
    writable: bool,
    limits: Limits,
) -> Result<(SocketAddr, Arc<Device>)> {
    start_server_on(project, writable, limits, IpAddr::V4(Ipv4Addr::LOCALHOST)).await
}

async fn start_server_on(
    project: &Project,
    writable: bool,
    limits: Limits,
    bind: IpAddr,
) -> Result<(SocketAddr, Arc<Device>)> {
    let device = Arc::new(Device::new(project, writable)?);
    for _ in 0..8 {
        let tcp = TcpListener::bind(SocketAddr::new(bind, 0)).await?;
        let address = tcp.local_addr()?;
        let Ok(udp) = UdpSocket::bind(address).await else {
            continue;
        };
        let shared = Arc::new(server::Shared::new(Arc::clone(&device), limits));
        tokio::spawn(async move {
            let _ = server::serve(tcp, udp, shared).await;
        });
        return Ok((address, device));
    }
    bail!("could not bind a TCP/UDP port pair")
}

async fn open_and_register(address: SocketAddr) -> Result<(TcpStream, u32, u32, Vec<u8>)> {
    let mut stream = TcpStream::connect(address).await?;
    let request = protocol::encode(
        protocol::COMMAND_REGISTER_SESSION,
        0,
        0,
        &CTX,
        &[1, 0, 0, 0],
    )
    .context("register frame")?;
    write_frame(&mut stream, &request).await?;
    let reply = parse_reply(&read_frame(&mut stream).await?)?;
    Ok((
        stream,
        reply.header.status,
        reply.header.session,
        reply.data,
    ))
}

async fn connect_and_register(address: SocketAddr) -> Result<(TcpStream, u32)> {
    let (stream, status, session, data) = open_and_register(address).await?;
    assert_eq!(status, protocol::ENCAP_STATUS_SUCCESS);
    assert_ne!(session, 0);
    assert_eq!(data, vec![0x01, 0x00, 0x00, 0x00]);
    Ok((stream, session))
}

async fn connect_and_register_retry(address: SocketAddr) -> Result<(TcpStream, u32)> {
    for _ in 0..40 {
        if let Ok((stream, status, session, data)) = open_and_register(address).await
            && status == protocol::ENCAP_STATUS_SUCCESS
            && session != 0
            && data == [0x01, 0x00, 0x00, 0x00]
        {
            return Ok((stream, session));
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    bail!("registration did not succeed after retries")
}

async fn send_rr(stream: &mut TcpStream, session: u32, cip: &[u8]) -> Result<Vec<u8>> {
    let cpf = protocol::send_rr_data(cip).context("request CPF")?;
    let request = protocol::encode(protocol::COMMAND_SEND_RR_DATA, session, 0, &CTX, &cpf)
        .context("request frame")?;
    write_frame(stream, &request).await?;
    let reply = parse_reply(&read_frame(stream).await?)?;
    assert_eq!(reply.header.command, protocol::COMMAND_SEND_RR_DATA);
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_SUCCESS);
    assert_eq!(reply.header.session, session);
    let cip_reply =
        protocol::parse_send_rr_data(&reply.data).map_err(|_| anyhow!("malformed CPF reply"))?;
    Ok(cip_reply.to_vec())
}

async fn read_tag(stream: &mut TcpStream, session: u32, tag: &str) -> Result<Vec<u8>> {
    let request = protocol::read_tag_request(tag).with_context(|| format!("read {tag}"))?;
    send_rr(stream, session, &request).await
}

async fn write_tag(
    stream: &mut TcpStream,
    session: u32,
    tag: &str,
    type_id: u16,
    data: &[u8],
) -> Result<Vec<u8>> {
    let request =
        protocol::write_tag_request(tag, type_id, data).with_context(|| format!("write {tag}"))?;
    send_rr(stream, session, &request).await
}

fn assert_read_ok(reply: &[u8], type_id: u16, data: &[u8]) -> Result<()> {
    assert_eq!(reply.len(), 6 + data.len());
    assert_eq!(&reply[..4], &[0xCC, 0x00, 0x00, 0x00]);
    assert_eq!(u16::from_le_bytes([reply[4], reply[5]]), type_id);
    assert_eq!(&reply[6..], data);
    Ok(())
}

fn assert_cip_error(reply: &[u8], service: u8, status: u8) -> Result<()> {
    assert_eq!(reply, &[service | 0x80, 0x00, status, 0x00]);
    Ok(())
}

fn raw_read_request(tag: &str, count: u16) -> Result<Vec<u8>> {
    let path = protocol::encode_tag_path(tag).context("tag path")?;
    let words = u8::try_from(path.len() / 2).context("path words")?;
    let mut out = vec![protocol::CIP_READ_TAG, words];
    out.extend_from_slice(&path);
    out.extend_from_slice(&count.to_le_bytes());
    Ok(out)
}

#[test]
fn protocol_wire_layout_and_path_encoding() -> Result<()> {
    assert_eq!(
        protocol::encode_tag_path("Tag1").context("even path")?,
        vec![0x91, 4, b'T', b'a', b'g', b'1']
    );
    assert_eq!(
        protocol::encode_tag_path("Tag").context("odd path")?,
        vec![0x91, 3, b'T', b'a', b'g', 0]
    );
    assert!(protocol::encode_tag_path("").is_none());

    let read = protocol::read_tag_request("parts").context("read request")?;
    assert_eq!(read[0], protocol::CIP_READ_TAG);
    assert_eq!(read[1], 4);
    assert_eq!(&read[2..10], &[0x91, 5, b'p', b'a', b'r', b't', b's', 0]);
    assert_eq!(&read[10..], &[1, 0]);

    let write = protocol::write_tag_request("FLAG", protocol::CIP_TYPE_BOOL, &[0xFF])
        .context("write request")?;
    assert_eq!(write[0], protocol::CIP_WRITE_TAG);
    assert_eq!(write[1], 3);
    assert_eq!(&write[2..8], &[0x91, 4, b'F', b'L', b'A', b'G']);
    assert_eq!(&write[8..], &[0xC1, 0x00, 1, 0, 0xFF]);

    let services = protocol::list_services_data();
    assert_eq!(services.len(), 26);
    assert_eq!(u16::from_le_bytes([services[0], services[1]]), 1);
    assert_eq!(u16::from_le_bytes([services[2], services[3]]), 0x0100);
    assert_eq!(u16::from_le_bytes([services[4], services[5]]), 20);
    assert_eq!(u16::from_le_bytes([services[6], services[7]]), 1);
    assert_eq!(
        u16::from_le_bytes([services[8], services[9]]),
        protocol::CAPABILITY_CIP_TCP
    );
    assert_eq!(&services[10..26], b"Communications\0\0");

    let identity = protocol::list_identity_data(Ipv4Addr::new(127, 0, 0, 1), 44818);
    assert_eq!(identity.len(), 58);
    assert_eq!(u16::from_le_bytes([identity[0], identity[1]]), 1);
    assert_eq!(u16::from_le_bytes([identity[2], identity[3]]), 0x000C);
    assert_eq!(u16::from_le_bytes([identity[4], identity[5]]), 52);
    assert_eq!(u16::from_le_bytes([identity[6], identity[7]]), 1);
    assert_eq!(&identity[8..12], &[0x00, 0x02, 0xAF, 0x12]);
    assert_eq!(&identity[12..16], &[127, 0, 0, 1]);
    assert_eq!(&identity[16..24], &[0_u8; 8]);
    assert_eq!(
        u16::from_le_bytes([identity[24], identity[25]]),
        protocol::VENDOR_ID
    );
    assert_eq!(
        u16::from_le_bytes([identity[26], identity[27]]),
        protocol::DEVICE_TYPE_PLC
    );
    assert_eq!(&identity[30..32], &[1, 0]);
    assert_eq!(&identity[39..57], protocol::PRODUCT_NAME);
    assert_eq!(identity[57], protocol::IDENTITY_STATE_OPERATIONAL);

    let cpf = protocol::send_rr_data(&[0x4C, 0]).context("CPF")?;
    assert_eq!(cpf.len(), 18);
    assert_eq!(
        protocol::parse_send_rr_data(&cpf).map_err(|_| anyhow!("parse CPF"))?,
        &[0x4C, 0]
    );
    let mut wrong_item = cpf.clone();
    wrong_item[12] = 0xB1;
    assert!(protocol::parse_send_rr_data(&wrong_item).is_err());
    let mut dangling = cpf;
    dangling.push(0);
    assert!(protocol::parse_send_rr_data(&dangling).is_err());
    assert!(protocol::parse_send_rr_data(&[0; 15]).is_err());

    let encoded = protocol::encode(protocol::COMMAND_LIST_SERVICES, 9, 0, &CTX, &[1, 2, 3])
        .context("frame")?;
    let header_bytes: [u8; protocol::HEADER_LEN] = encoded[..protocol::HEADER_LEN].try_into()?;
    let header = protocol::Header::parse(&header_bytes);
    assert_eq!(header.command, protocol::COMMAND_LIST_SERVICES);
    assert_eq!(header.length, 3);
    assert_eq!(header.session, 9);
    assert_eq!(header.context, CTX);
    assert_eq!(header.options, 0);
    Ok(())
}

#[test]
fn map_protects_sensor_inputs_and_guards_time_overflow() -> Result<()> {
    let mut project = test_project()?;
    let probe = Simulation::new(&project)?;
    let (_, sensor_address) = probe
        .links
        .iter()
        .find_map(|(name, &address)| {
            (address.area.is_input() && !probe.plant.controls().contains_key(name))
                .then_some((name, address))
        })
        .context("motor plant should have a wired sensor input")?;
    let sensor_target = probe.profile.format(sensor_address);
    project.tags.insert("SENSOR".into(), sensor_target);
    let mut sim = Simulation::new(&project)?;
    sim.tick(false)?;

    let sensor_write = protocol::write_tag_request("SENSOR", protocol::CIP_TYPE_BOOL, &[0xFF])
        .context("sensor write")?;
    assert_eq!(
        map::handle(&mut sim, true, &sensor_write),
        vec![0xCD, 0x00, 0x0F, 0x00]
    );

    let delay = match sim.variable("DELAY")? {
        Variable::Address(address) => address,
        _ => bail!("DELAY should resolve to an address"),
    };
    let too_big = u64::try_from(i32::MAX).context("i32 max")? + 1;
    sim.plc.memory.write(delay, Value::Time(too_big))?;
    let read = protocol::read_tag_request("DELAY").context("delay read")?;
    assert_eq!(
        map::handle(&mut sim, true, &read),
        vec![0xCC, 0x00, 0x03, 0x00]
    );
    Ok(())
}

#[tokio::test]
async fn udp_discovery_answers_identity_and_services_and_ignores_other_commands() -> Result<()> {
    let project = test_project()?;
    let (address, _) = start_server(&project, false, Limits::default()).await?;
    let client = UdpSocket::bind("127.0.0.1:0").await?;
    client.connect(address).await?;
    let mut buf = [0_u8; 512];

    let request = protocol::encode(protocol::COMMAND_LIST_IDENTITY, 0, 0, &CTX, &[])
        .context("identity request")?;
    timeout(Duration::from_secs(2), client.send(&request)).await??;
    let read = timeout(Duration::from_secs(2), client.recv(&mut buf)).await??;
    let reply = parse_reply(&buf[..read])?;
    assert_eq!(reply.header.command, protocol::COMMAND_LIST_IDENTITY);
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_SUCCESS);
    assert_eq!(reply.header.context, CTX);
    assert_eq!(u16::from_le_bytes([reply.data[0], reply.data[1]]), 1);
    assert_eq!(u16::from_le_bytes([reply.data[2], reply.data[3]]), 0x000C);
    assert_eq!(&reply.data[8..10], &[0x00, 0x02]);
    assert_eq!(
        u16::from_be_bytes([reply.data[10], reply.data[11]]),
        address.port()
    );
    assert_eq!(&reply.data[12..16], &[127, 0, 0, 1]);
    assert_eq!(&reply.data[39..57], protocol::PRODUCT_NAME);
    assert_eq!(reply.data[57], 3);

    let request = protocol::encode(protocol::COMMAND_LIST_SERVICES, 0, 0, &CTX, &[])
        .context("services request")?;
    timeout(Duration::from_secs(2), client.send(&request)).await??;
    let read = timeout(Duration::from_secs(2), client.recv(&mut buf)).await??;
    let reply = parse_reply(&buf[..read])?;
    assert_eq!(reply.header.command, protocol::COMMAND_LIST_SERVICES);
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_SUCCESS);
    assert_eq!(reply.data.len(), 26);
    assert_eq!(&reply.data[10..26], b"Communications\0\0");

    let request = protocol::encode(
        protocol::COMMAND_REGISTER_SESSION,
        0,
        0,
        &CTX,
        &[1, 0, 0, 0],
    )
    .context("register request")?;
    timeout(Duration::from_secs(2), client.send(&request)).await??;
    let wait = timeout(Duration::from_millis(150), client.recv(&mut buf)).await;
    assert!(wait.is_err(), "UDP sessions are not supported");
    Ok(())
}

#[tokio::test]
async fn tcp_reads_and_writes_all_scalar_types_and_reports_cip_errors() -> Result<()> {
    let project = test_project()?;
    let (address, device) = start_server(&project, true, Limits::default()).await?;
    let (mut stream, session) = connect_and_register(address).await?;

    let list = protocol::encode(protocol::COMMAND_LIST_SERVICES, 0, 0, &CTX, &[])
        .context("list services")?;
    write_frame(&mut stream, &list).await?;
    let reply = parse_reply(&read_frame(&mut stream).await?)?;
    assert_eq!(reply.header.command, protocol::COMMAND_LIST_SERVICES);
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_SUCCESS);
    assert_eq!(reply.data.len(), 26);

    assert_read_ok(
        &read_tag(&mut stream, session, "FLAG").await?,
        protocol::CIP_TYPE_BOOL,
        &[0],
    )?;
    assert_eq!(
        write_tag(
            &mut stream,
            session,
            "FLAG",
            protocol::CIP_TYPE_BOOL,
            &[0xFF]
        )
        .await?,
        vec![0xCD, 0x00, 0x00, 0x00]
    );
    assert_read_ok(
        &read_tag(&mut stream, session, "FLAG").await?,
        protocol::CIP_TYPE_BOOL,
        &[0xFF],
    )?;

    assert_eq!(
        write_tag(
            &mut stream,
            session,
            "START",
            protocol::CIP_TYPE_BOOL,
            &[0xFF]
        )
        .await?,
        vec![0xCD, 0x00, 0x00, 0x00]
    );
    device.tick(&mut VecDeque::new())?;
    assert_read_ok(
        &read_tag(&mut stream, session, "START").await?,
        protocol::CIP_TYPE_BOOL,
        &[0xFF],
    )?;

    let int_data = (-1234_i16).to_le_bytes();
    assert_eq!(
        write_tag(
            &mut stream,
            session,
            "COUNT",
            protocol::CIP_TYPE_INT,
            &int_data
        )
        .await?,
        vec![0xCD, 0x00, 0x00, 0x00]
    );
    assert_read_ok(
        &read_tag(&mut stream, session, "COUNT").await?,
        protocol::CIP_TYPE_INT,
        &int_data,
    )?;

    let dint_data = 123_456_789_i32.to_le_bytes();
    assert_eq!(
        write_tag(
            &mut stream,
            session,
            "TOTAL",
            protocol::CIP_TYPE_DINT,
            &dint_data
        )
        .await?,
        vec![0xCD, 0x00, 0x00, 0x00]
    );
    assert_read_ok(
        &read_tag(&mut stream, session, "TOTAL").await?,
        protocol::CIP_TYPE_DINT,
        &dint_data,
    )?;

    let real_data = 2.5_f32.to_le_bytes();
    assert_eq!(
        write_tag(
            &mut stream,
            session,
            "LEVEL",
            protocol::CIP_TYPE_REAL,
            &real_data
        )
        .await?,
        vec![0xCD, 0x00, 0x00, 0x00]
    );
    assert_read_ok(
        &read_tag(&mut stream, session, "LEVEL").await?,
        protocol::CIP_TYPE_REAL,
        &real_data,
    )?;

    let time_data = 1500_i32.to_le_bytes();
    assert_eq!(
        write_tag(
            &mut stream,
            session,
            "DELAY",
            protocol::CIP_TYPE_TIME,
            &time_data
        )
        .await?,
        vec![0xCD, 0x00, 0x00, 0x00]
    );
    assert_read_ok(
        &read_tag(&mut stream, session, "DELAY").await?,
        protocol::CIP_TYPE_TIME,
        &time_data,
    )?;

    assert_cip_error(
        &read_tag(&mut stream, session, "MISSING").await?,
        protocol::CIP_READ_TAG,
        protocol::CIP_STATUS_UNKNOWN_TAG,
    )?;
    assert_cip_error(
        &write_tag(
            &mut stream,
            session,
            "MISSING",
            protocol::CIP_TYPE_BOOL,
            &[0],
        )
        .await?,
        protocol::CIP_WRITE_TAG,
        protocol::CIP_STATUS_UNKNOWN_TAG,
    )?;
    assert_cip_error(
        &send_rr(&mut stream, session, &[0x0E, 0x00]).await?,
        0x0E,
        protocol::CIP_STATUS_SERVICE_UNSUPPORTED,
    )?;
    assert_cip_error(
        &write_tag(
            &mut stream,
            session,
            "LAMP",
            protocol::CIP_TYPE_BOOL,
            &[0xFF],
        )
        .await?,
        protocol::CIP_WRITE_TAG,
        protocol::CIP_STATUS_PRIVILEGE,
    )?;
    assert_cip_error(
        &write_tag(
            &mut stream,
            session,
            "COUNT",
            protocol::CIP_TYPE_DINT,
            &[1, 0, 0, 0],
        )
        .await?,
        protocol::CIP_WRITE_TAG,
        protocol::CIP_STATUS_INVALID_VALUE,
    )?;
    let path = protocol::encode_tag_path("COUNT").context("COUNT path")?;
    let mut count_two = vec![protocol::CIP_WRITE_TAG, u8::try_from(path.len() / 2)?];
    count_two.extend_from_slice(&path);
    count_two.extend_from_slice(&protocol::CIP_TYPE_INT.to_le_bytes());
    count_two.extend_from_slice(&2_u16.to_le_bytes());
    count_two.extend_from_slice(&int_data);
    assert_cip_error(
        &send_rr(&mut stream, session, &count_two).await?,
        protocol::CIP_WRITE_TAG,
        protocol::CIP_STATUS_INVALID_VALUE,
    )?;
    assert_cip_error(
        &write_tag(
            &mut stream,
            session,
            "LEVEL",
            protocol::CIP_TYPE_REAL,
            &f32::NAN.to_le_bytes(),
        )
        .await?,
        protocol::CIP_WRITE_TAG,
        protocol::CIP_STATUS_INVALID_VALUE,
    )?;
    assert_cip_error(
        &write_tag(
            &mut stream,
            session,
            "DELAY",
            protocol::CIP_TYPE_TIME,
            &(-1_i32).to_le_bytes(),
        )
        .await?,
        protocol::CIP_WRITE_TAG,
        protocol::CIP_STATUS_INVALID_VALUE,
    )?;

    let truncated = raw_read_request("FLAG", 1)?;
    assert_cip_error(
        &send_rr(&mut stream, session, &truncated[..truncated.len() - 2]).await?,
        protocol::CIP_READ_TAG,
        protocol::CIP_STATUS_INVALID_VALUE,
    )?;
    let mut wrong_segment = raw_read_request("FLAG", 1)?;
    wrong_segment[2] = 0x20;
    assert_cip_error(
        &send_rr(&mut stream, session, &wrong_segment).await?,
        protocol::CIP_READ_TAG,
        protocol::CIP_STATUS_PATH_SYNTAX,
    )?;
    let long_name = "A".repeat(map::MAX_TAG_BYTES + 1);
    let long_path = protocol::encode_tag_path(&long_name).context("long path")?;
    let mut too_long = vec![protocol::CIP_READ_TAG, u8::try_from(long_path.len() / 2)?];
    too_long.extend_from_slice(&long_path);
    too_long.extend_from_slice(&1_u16.to_le_bytes());
    assert_cip_error(
        &send_rr(&mut stream, session, &too_long).await?,
        protocol::CIP_READ_TAG,
        protocol::CIP_STATUS_PATH_SYNTAX,
    )?;

    let malformed = protocol::encode(protocol::COMMAND_SEND_RR_DATA, session, 0, &CTX, &[0_u8; 8])
        .context("malformed CPF")?;
    write_frame(&mut stream, &malformed).await?;
    let reply = parse_reply(&read_frame(&mut stream).await?)?;
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_MALFORMED);
    assert_read_ok(
        &read_tag(&mut stream, session, "FLAG").await?,
        protocol::CIP_TYPE_BOOL,
        &[0xFF],
    )?;
    Ok(())
}

#[tokio::test]
async fn read_only_refuses_writes_without_changing_state() -> Result<()> {
    let project = test_project()?;
    let (address, _) = start_server(&project, false, Limits::default()).await?;
    let (mut stream, session) = connect_and_register(address).await?;
    assert_cip_error(
        &write_tag(
            &mut stream,
            session,
            "FLAG",
            protocol::CIP_TYPE_BOOL,
            &[0xFF],
        )
        .await?,
        protocol::CIP_WRITE_TAG,
        protocol::CIP_STATUS_PRIVILEGE,
    )?;
    assert_cip_error(
        &write_tag(
            &mut stream,
            session,
            "FLAG",
            protocol::CIP_TYPE_DINT,
            &[1, 2, 3, 4],
        )
        .await?,
        protocol::CIP_WRITE_TAG,
        protocol::CIP_STATUS_PRIVILEGE,
    )?;
    assert_read_ok(
        &read_tag(&mut stream, session, "FLAG").await?,
        protocol::CIP_TYPE_BOOL,
        &[0],
    )?;
    Ok(())
}

#[tokio::test]
async fn session_and_frame_limits_are_enforced() -> Result<()> {
    let project = test_project()?;
    let limits = Limits {
        max_frame_data: 128,
        max_sessions: 1,
        max_connections: 2,
        ..Limits::default()
    };
    let address = start_server(&project, true, limits).await?.0;
    let (mut first, first_session) = connect_and_register(address).await?;

    let mut second = TcpStream::connect(address).await?;
    let register = protocol::encode(
        protocol::COMMAND_REGISTER_SESSION,
        0,
        0,
        &CTX,
        &[1, 0, 0, 0],
    )
    .context("register")?;
    write_frame(&mut second, &register).await?;
    let reply = parse_reply(&read_frame(&mut second).await?)?;
    assert_eq!(
        reply.header.status,
        protocol::ENCAP_STATUS_INSUFFICIENT_MEMORY
    );
    assert_eq!(reply.header.session, 0);

    let read = protocol::read_tag_request("FLAG").context("read FLAG")?;
    let cpf = protocol::send_rr_data(&read).context("CPF")?;
    let borrowed = protocol::encode(protocol::COMMAND_SEND_RR_DATA, first_session, 0, &CTX, &cpf)
        .context("borrowed session")?;
    write_frame(&mut second, &borrowed).await?;
    let reply = parse_reply(&read_frame(&mut second).await?)?;
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_INVALID_SESSION);
    let no_session = protocol::encode(protocol::COMMAND_SEND_RR_DATA, 0, 0, &CTX, &cpf)
        .context("zero session")?;
    write_frame(&mut second, &no_session).await?;
    let reply = parse_reply(&read_frame(&mut second).await?)?;
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_INVALID_SESSION);

    let unit = protocol::encode(
        protocol::COMMAND_SEND_UNIT_DATA,
        first_session,
        0,
        &CTX,
        &[],
    )
    .context("unit data")?;
    write_frame(&mut first, &unit).await?;
    let reply = parse_reply(&read_frame(&mut first).await?)?;
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_INVALID_COMMAND);
    let unknown = protocol::encode(0x0099, 0, 0, &CTX, &[]).context("unknown")?;
    write_frame(&mut first, &unknown).await?;
    let reply = parse_reply(&read_frame(&mut first).await?)?;
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_INVALID_COMMAND);

    let bad_version = protocol::encode(
        protocol::COMMAND_REGISTER_SESSION,
        0,
        0,
        &CTX,
        &[2, 0, 0, 0],
    )
    .context("bad version")?;
    write_frame(&mut second, &bad_version).await?;
    let reply = parse_reply(&read_frame(&mut second).await?)?;
    assert_eq!(
        reply.header.status,
        protocol::ENCAP_STATUS_UNSUPPORTED_PROTOCOL
    );
    let bad_flags = protocol::encode(
        protocol::COMMAND_REGISTER_SESSION,
        0,
        0,
        &CTX,
        &[1, 0, 1, 0],
    )
    .context("bad flags")?;
    write_frame(&mut second, &bad_flags).await?;
    let reply = parse_reply(&read_frame(&mut second).await?)?;
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_MALFORMED);
    let short_register = protocol::encode(protocol::COMMAND_REGISTER_SESSION, 0, 0, &CTX, &[1, 0])
        .context("short register")?;
    write_frame(&mut second, &short_register).await?;
    let reply = parse_reply(&read_frame(&mut second).await?)?;
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_MALFORMED);

    let unregister = protocol::encode(
        protocol::COMMAND_UNREGISTER_SESSION,
        first_session,
        0,
        &CTX,
        &[],
    )
    .context("unregister")?;
    write_frame(&mut first, &unregister).await?;
    let mut byte = [0_u8; 1];
    let read = timeout(Duration::from_secs(2), first.read(&mut byte)).await??;
    assert_eq!(read, 0, "unregister closes the connection without a reply");

    write_frame(&mut second, &register).await?;
    let reply = parse_reply(&read_frame(&mut second).await?)?;
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_SUCCESS);
    let second_session = reply.header.session;
    assert_ne!(second_session, 0);

    let mut oversized = Vec::new();
    oversized.extend_from_slice(&protocol::COMMAND_SEND_RR_DATA.to_le_bytes());
    oversized.extend_from_slice(&129_u16.to_le_bytes());
    oversized.extend_from_slice(&second_session.to_le_bytes());
    oversized.extend_from_slice(&0_u32.to_le_bytes());
    oversized.extend_from_slice(&CTX);
    oversized.extend_from_slice(&0_u32.to_le_bytes());
    write_frame(&mut second, &oversized).await?;
    let reply = parse_reply(&read_frame(&mut second).await?)?;
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_INVALID_LENGTH);
    let read = timeout(Duration::from_secs(2), second.read(&mut byte)).await??;
    assert_eq!(read, 0);
    Ok(())
}

#[tokio::test]
async fn connection_limit_rejects_extra_clients_and_recovers_after_disconnect() -> Result<()> {
    let project = test_project()?;
    let limits = Limits {
        max_frame_data: 1024,
        max_sessions: 2,
        max_connections: 1,
        ..Limits::default()
    };
    let address = start_server(&project, true, limits).await?.0;
    let (mut first, session) = connect_and_register(address).await?;

    let mut second = TcpStream::connect(address).await?;
    let register = protocol::encode(
        protocol::COMMAND_REGISTER_SESSION,
        0,
        0,
        &CTX,
        &[1, 0, 0, 0],
    )
    .context("register")?;
    let _ = write_frame(&mut second, &register).await;
    let mut header = [0_u8; protocol::HEADER_LEN];
    let result = timeout(Duration::from_secs(2), second.read(&mut header)).await?;
    assert!(
        matches!(result, Ok(0) | Err(_)),
        "extra connection should be closed by the server"
    );

    let list =
        protocol::encode(protocol::COMMAND_LIST_SERVICES, 0, 0, &CTX, &[]).context("list")?;
    write_frame(&mut first, &list).await?;
    let reply = parse_reply(&read_frame(&mut first).await?)?;
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_SUCCESS);
    assert_eq!(reply.data.len(), 26);
    assert_read_ok(
        &read_tag(&mut first, session, "FLAG").await?,
        protocol::CIP_TYPE_BOOL,
        &[0],
    )?;

    drop(first);
    let (mut third, third_session) = connect_and_register_retry(address).await?;
    assert_ne!(third_session, 0);
    assert_read_ok(
        &read_tag(&mut third, third_session, "FLAG").await?,
        protocol::CIP_TYPE_BOOL,
        &[0],
    )?;
    Ok(())
}

#[tokio::test]
async fn malformed_frames_and_abrupt_disconnect_release_sessions() -> Result<()> {
    let project = test_project()?;
    let limits = Limits {
        max_frame_data: 1024,
        max_sessions: 1,
        max_connections: 4,
        ..Limits::default()
    };
    let address = start_server(&project, true, limits).await?.0;
    let (mut first, first_session) = connect_and_register(address).await?;
    let register = protocol::encode(
        protocol::COMMAND_REGISTER_SESSION,
        0,
        0,
        &CTX,
        &[1, 0, 0, 0],
    )
    .context("register")?;
    write_frame(&mut first, &register).await?;
    let reply = parse_reply(&read_frame(&mut first).await?)?;
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_INVALID_COMMAND);

    let malformed = protocol::encode(
        protocol::COMMAND_SEND_RR_DATA,
        first_session,
        0,
        &CTX,
        &[0_u8; 8],
    )
    .context("malformed")?;
    write_frame(&mut first, &malformed).await?;
    let reply = parse_reply(&read_frame(&mut first).await?)?;
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_MALFORMED);
    assert_read_ok(
        &read_tag(&mut first, first_session, "FLAG").await?,
        protocol::CIP_TYPE_BOOL,
        &[0],
    )?;

    let mut second = TcpStream::connect(address).await?;
    write_frame(&mut second, &register).await?;
    let reply = parse_reply(&read_frame(&mut second).await?)?;
    assert_eq!(
        reply.header.status,
        protocol::ENCAP_STATUS_INSUFFICIENT_MEMORY
    );

    drop(first);
    let mut second_session = None;
    for _ in 0..40 {
        write_frame(&mut second, &register).await?;
        let reply = parse_reply(&read_frame(&mut second).await?)?;
        if reply.header.status == protocol::ENCAP_STATUS_SUCCESS {
            second_session = Some(reply.header.session);
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let second_session = second_session.context("abrupt disconnect should release the session")?;
    assert_ne!(second_session, 0);
    assert_read_ok(
        &read_tag(&mut second, second_session, "FLAG").await?,
        protocol::CIP_TYPE_BOOL,
        &[0],
    )?;

    let mut partial = Vec::new();
    partial.extend_from_slice(&protocol::COMMAND_SEND_RR_DATA.to_le_bytes());
    partial.extend_from_slice(&4_u16.to_le_bytes());
    partial.extend_from_slice(&second_session.to_le_bytes());
    partial.extend_from_slice(&0_u32.to_le_bytes());
    partial.extend_from_slice(&CTX);
    partial.extend_from_slice(&0_u32.to_le_bytes());
    partial.extend_from_slice(&[0, 0]);
    write_frame(&mut second, &partial).await?;
    drop(second);
    tokio::time::sleep(Duration::from_millis(50)).await;

    let (mut third, third_session) = connect_and_register_retry(address).await?;
    assert_read_ok(
        &read_tag(&mut third, third_session, "FLAG").await?,
        protocol::CIP_TYPE_BOOL,
        &[0],
    )?;
    Ok(())
}

#[test]
fn rate_limit_token_buckets_bound_burst_refill_and_peer_table() {
    let start = Instant::now();
    let mut bucket = server::TokenBucket::new(2, start);
    assert!(bucket.allow_at(start));
    assert!(bucket.allow_at(start));
    assert!(!bucket.allow_at(start));
    let half = start + Duration::from_millis(500);
    assert!(bucket.allow_at(half));
    assert!(!bucket.allow_at(half));
    let much_later = start + Duration::from_secs(10);
    assert!(bucket.allow_at(much_later));
    assert!(bucket.allow_at(much_later));
    assert!(!bucket.allow_at(much_later));

    let mut limiter = server::UdpRateLimiter::new(2);
    let peer_a = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
    let peer_b = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 2));
    assert!(limiter.allow_at(peer_a, start));
    assert!(limiter.allow_at(peer_a, start));
    assert!(!limiter.allow_at(peer_a, start));
    assert!(limiter.allow_at(peer_b, start));
    assert!(limiter.allow_at(peer_a, half));
    for index in 0..140_u32 {
        let peer = IpAddr::V4(Ipv4Addr::from(0x0A00_0000 + index));
        assert!(limiter.allow_at(peer, much_later));
    }
    assert_eq!(limiter.tracked_peers(), server::MAX_UDP_PEERS);
}

#[tokio::test]
async fn wildcard_bind_identity_reports_routed_interface_ip() -> Result<()> {
    let project = test_project()?;
    let (bound, _) = start_server_on(
        &project,
        false,
        Limits::default(),
        IpAddr::V4(Ipv4Addr::UNSPECIFIED),
    )
    .await?;
    assert!(bound.ip().is_unspecified());
    let target = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), bound.port());
    let client = UdpSocket::bind("127.0.0.1:0").await?;
    client.connect(target).await?;
    let mut buf = [0_u8; 512];
    let request = protocol::encode(protocol::COMMAND_LIST_IDENTITY, 0, 0, &CTX, &[])
        .context("identity request")?;
    timeout(Duration::from_secs(2), client.send(&request)).await??;
    let read = timeout(Duration::from_secs(2), client.recv(&mut buf)).await??;
    let reply = parse_reply(&buf[..read])?;
    assert_eq!(reply.header.command, protocol::COMMAND_LIST_IDENTITY);
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_SUCCESS);
    assert_eq!(&reply.data[12..16], &[127, 0, 0, 1]);
    assert_eq!(
        u16::from_be_bytes([reply.data[10], reply.data[11]]),
        bound.port()
    );
    Ok(())
}

#[tokio::test]
async fn rate_limits_close_flooding_tcp_connection_and_reset_per_connection() -> Result<()> {
    let project = test_project()?;
    let limits = Limits {
        max_requests_per_second: 1,
        ..Limits::default()
    };
    let address = start_server(&project, false, limits).await?.0;
    let mut stream = TcpStream::connect(address).await?;
    let mut pipelined = protocol::encode(
        protocol::COMMAND_REGISTER_SESSION,
        0,
        0,
        &CTX,
        &[1, 0, 0, 0],
    )
    .context("register")?;
    let list =
        protocol::encode(protocol::COMMAND_LIST_SERVICES, 0, 0, &CTX, &[]).context("list")?;
    pipelined.extend_from_slice(&list);
    write_frame(&mut stream, &pipelined).await?;
    let reply = parse_reply(&read_frame(&mut stream).await?)?;
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_SUCCESS);
    let mut byte = [0_u8; 1];
    let read = timeout(Duration::from_secs(2), stream.read(&mut byte)).await??;
    assert_eq!(
        read, 0,
        "request above the token bucket closes the connection"
    );

    let (_fresh, session) = connect_and_register(address).await?;
    assert_ne!(session, 0);
    Ok(())
}

#[tokio::test]
async fn rate_limits_udp_discovery_per_source_ip() -> Result<()> {
    let project = test_project()?;
    let limits = Limits {
        max_discovery_per_second: 1,
        ..Limits::default()
    };
    let address = start_server(&project, false, limits).await?.0;
    let client = UdpSocket::bind("127.0.0.1:0").await?;
    client.connect(address).await?;
    let mut buf = [0_u8; 512];
    let request =
        protocol::encode(protocol::COMMAND_LIST_SERVICES, 0, 0, &CTX, &[]).context("list")?;
    timeout(Duration::from_secs(2), client.send(&request)).await??;
    let read = timeout(Duration::from_secs(2), client.recv(&mut buf)).await??;
    let reply = parse_reply(&buf[..read])?;
    assert_eq!(reply.header.status, protocol::ENCAP_STATUS_SUCCESS);
    timeout(Duration::from_secs(2), client.send(&request)).await??;
    let wait = timeout(Duration::from_millis(150), client.recv(&mut buf)).await;
    assert!(
        wait.is_err(),
        "datagrams above the token bucket are dropped"
    );
    Ok(())
}
