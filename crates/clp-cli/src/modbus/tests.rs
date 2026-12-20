use super::*;
use clp_scenario::LESSONS;
use tokio_modbus::ExceptionCode::*;

fn lesson(id: &str) -> Result<Project> {
    Ok(LESSONS
        .iter()
        .find(|item| item.id == id)
        .context("lesson")?
        .project()?)
}

fn request(device: &Device, req: Request<'static>) -> Result<Response, ExceptionCode> {
    device.call(req).into_inner()
}

#[test]
fn scan_publishes_the_seal_and_protects_outputs() -> Result<()> {
    let device = Device::new(&lesson("motor")?, true)?;
    let mut queue = VecDeque::new();
    device.tick(&mut queue)?;
    assert_eq!(
        request(&device, Request::WriteSingleCoil(0, true)),
        Err(IllegalDataAddress)
    );
    assert_eq!(
        request(&device, Request::WriteSingleCoil(1000, true))?,
        Response::WriteSingleCoil(1000, true)
    );
    assert_eq!(
        request(&device, Request::ReadDiscreteInputs(0, 2))?,
        Response::ReadDiscreteInputs(vec![true, false])
    );
    assert_eq!(
        request(&device, Request::ReadCoils(0, 1))?,
        Response::ReadCoils(vec![false])
    );
    device.tick(&mut queue)?;
    request(
        &device,
        Request::WriteMultipleCoils(1000, vec![false, false].into()),
    )?;
    device.tick(&mut queue)?;
    assert_eq!(
        request(&device, Request::ReadCoils(0, 1))?,
        Response::ReadCoils(vec![true])
    );
    request(&device, Request::WriteSingleCoil(1001, true))?;
    device.tick(&mut queue)?;
    assert_eq!(
        request(&device, Request::ReadCoils(0, 1))?,
        Response::ReadCoils(vec![false])
    );
    Ok(())
}

#[test]
fn invalid_writes_are_atomic_and_read_only_is_default() -> Result<()> {
    let project = lesson("motor")?;
    let read_only = Device::new(&project, false)?;
    assert_eq!(
        request(&read_only, Request::WriteSingleRegister(0, 81)),
        Err(IllegalFunction)
    );
    let device = Device::new(&project, true)?;
    // The third input is a sensor. The other switches must remain unchanged.
    assert_eq!(
        request(
            &device,
            Request::WriteMultipleCoils(1000, vec![true; 3].into())
        ),
        Err(IllegalDataAddress)
    );
    assert_eq!(
        request(&device, Request::ReadCoils(1000, 2))?,
        Response::ReadCoils(vec![false; 2])
    );
    assert_eq!(
        request(
            &device,
            Request::WriteMultipleRegisters(2000, vec![0x3f80, 0, 0x7fc0, 0].into())
        ),
        Err(IllegalDataValue)
    );
    assert_eq!(
        request(&device, Request::ReadHoldingRegisters(2000, 4))?,
        Response::ReadHoldingRegisters(vec![0; 4])
    );
    assert_eq!(
        request(&device, Request::WriteSingleRegister(1000, 5)),
        Err(IllegalDataValue)
    );
    assert_eq!(
        request(&device, Request::ReadHoldingRegisters(65535, 2)),
        Err(IllegalDataAddress)
    );
    assert_eq!(
        request(&device, Request::ReadDiscreteInputs(0, 0)),
        Err(IllegalDataValue)
    );
    assert_eq!(
        request(&device, Request::ReadInputRegisters(0, 126)),
        Err(IllegalDataValue)
    );
    Ok(())
}

#[test]
fn most_significant_register_first_and_control_readback() -> Result<()> {
    let device = Device::new(&lesson("oven")?, true)?;
    device.tick(&mut VecDeque::new())?;
    request(&device, Request::WriteSingleRegister(0, 0xffff))?;
    for (base, words) in [
        (1000, vec![0x8000, 0x0001]),
        (2000, vec![0xc020, 0]),
        (4000, vec![0x4220, 0]),
        (5000, vec![0, 1, 2, 3]),
    ] {
        request(
            &device,
            Request::WriteMultipleRegisters(base, words.clone().into()),
        )?;
        assert_eq!(
            request(
                &device,
                Request::ReadHoldingRegisters(base, words.len() as u16)
            )?,
            Response::ReadHoldingRegisters(words)
        );
    }
    assert_eq!(
        request(&device, Request::ReadInputRegisters(1, 3))?,
        Response::ReadInputRegisters(vec![0, 0x4316, 0])
    );
    assert_eq!(
        request(
            &device,
            Request::WriteMultipleRegisters(4004, vec![0; 2].into())
        ),
        Err(IllegalDataAddress)
    );
    let sim = device.sim.lock().map_err(|_| anyhow::anyhow!("lock"))?;
    for (key, expected) in [
        ("MW0", -1.0),
        ("MD0", -2147483647.0),
        ("MR0", -2.5),
        ("AI0", 40.0),
        ("MT0", 4295098371.0),
    ] {
        let var = sim.variable(key)?;
        let value = if key == "AI0" {
            sim.plant.controls()["manual"]
        } else {
            sim.observe(&var)?
        };
        assert_eq!(value.as_number(), expected);
    }
    Ok(())
}

#[test]
fn shared_playback_uses_virtual_event_times() -> Result<()> {
    let project = lesson("motor")?;
    let mut events = project.scenario()?.events.clone().into();
    let device = Arc::new(Device::new(&project, false)?);
    for t in 0..=150 {
        device.tick(&mut events)?;
        assert_eq!(
            request(&device, Request::ReadCoils(0, 1))?,
            Response::ReadCoils(vec![(10..150).contains(&t)])
        );
    }
    Ok(())
}

#[cfg(feature = "loopback-tests")]
#[tokio::test]
async fn tcp_roundtrip() -> Result<()> {
    use tokio_modbus::client::{Reader, Writer, tcp};
    let device = Arc::new(Device::new(&lesson("motor")?, true)?);
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let server = tokio::spawn(listen(listener, Arc::clone(&device)));
    let interaction = async {
        let mut client = tcp::connect(address).await?;
        client.write_single_coil(1000, true).await??;
        device.tick(&mut VecDeque::new())?;
        assert_eq!(client.read_coils(0, 1).await??, [true]);
        client
            .write_multiple_registers(1000, &[1234, 5678])
            .await??;
        assert_eq!(client.read_holding_registers(1000, 2).await??, [1234, 5678]);
        assert_eq!(
            client.write_single_coil(0, false).await?,
            Err(IllegalDataAddress)
        );
        Ok(())
    };
    let result = tokio::time::timeout(Duration::from_secs(5), interaction).await?;
    server.abort();
    result
}

/// D-32: a read-only server answers exception 01 to a write even when the value is invalid; a
/// server that accepts writes answers 03, as the specification asks for the bad value.
#[cfg(feature = "loopback-tests")]
#[tokio::test]
async fn read_only_answers_illegal_function_before_illegal_value() -> Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    for (writable, code) in [(false, 1_u8), (true, 3)] {
        let device = Arc::new(Device::new(&lesson("motor")?, writable)?);
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let server = tokio::spawn(listen(listener, device));
        let mut stream = tokio::net::TcpStream::connect(address).await?;
        // Write single coil 1000 with the invalid value 0x1234.
        stream
            .write_all(&[0, 9, 0, 0, 0, 6, 1, 0x05, 0x03, 0xE8, 0x12, 0x34])
            .await?;
        let mut answer = [0_u8; 9];
        tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut answer)).await??;
        assert_eq!(answer, [0, 9, 0, 0, 0, 3, 1, 0x85, code]);
        server.abort();
    }
    Ok(())
}

/// Regression for the Modbus TCP server after the shared Device extraction:
/// raw MBAP frames still drive the same simulation and scan loop.
#[tokio::test]
async fn modbus_tcp_loopback_keeps_serving_after_shared_device_extraction() -> Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let device = Arc::new(Device::new(&lesson("motor")?, true)?);
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let server = tokio::spawn(listen(listener, Arc::clone(&device)));
    device.tick(&mut VecDeque::new())?;
    let mut stream = tokio::net::TcpStream::connect(address).await?;
    // Write single coil 1000 (START) = true.
    stream
        .write_all(&[0, 1, 0, 0, 0, 6, 1, 0x05, 0x03, 0xE8, 0xFF, 0x00])
        .await?;
    let mut answer = [0_u8; 12];
    tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut answer)).await??;
    assert_eq!(answer, [0, 1, 0, 0, 0, 6, 1, 0x05, 0x03, 0xE8, 0xFF, 0x00]);
    device.tick(&mut VecDeque::new())?;
    // Read coils 0..1: the seal keeps output KM energized.
    stream
        .write_all(&[0, 2, 0, 0, 0, 6, 1, 0x01, 0x00, 0x00, 0x00, 0x01])
        .await?;
    let mut read = [0_u8; 10];
    tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut read)).await??;
    assert_eq!(read, [0, 2, 0, 0, 0, 4, 1, 0x01, 0x01, 0x01]);
    server.abort();
    Ok(())
}
