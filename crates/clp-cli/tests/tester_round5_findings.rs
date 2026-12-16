//! Findings from CLP-Tester round 5, kept ignored until the owners fix them.
//! Run with `cargo test -p clp-cli --test tester_round5_findings -- --ignored`.
use std::error::Error;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

type TestResult<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn free_port() -> TestResult<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

fn start_server(port: u16) -> TestResult<Server> {
    let scenario = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples")
        .join("scenarios")
        .join("motor.toml");
    let child = Command::new(env!("CARGO_BIN_EXE_clp-cli"))
        .arg("serve")
        .arg(&scenario)
        .arg("--write")
        .arg("--port")
        .arg(port.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(
            Instant::now() < deadline,
            "clp-cli serve did not open port {port}"
        );
        thread::sleep(Duration::from_millis(20));
    }
    Ok(Server(child))
}

fn adu(transaction: u16, pdu: &[u8]) -> Vec<u8> {
    let mut frame = Vec::new();
    frame.extend(transaction.to_be_bytes());
    frame.extend(0u16.to_be_bytes());
    frame.extend(((pdu.len() + 1) as u16).to_be_bytes());
    frame.push(1);
    frame.extend(pdu);
    frame
}

/// Sends one raw Modbus TCP request and returns the first response frame, if any.
fn ask(port: u16, pdu: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.write_all(&adu(1, pdu))?;
    let mut buffer = vec![0u8; 64];
    let read = stream.read(&mut buffer)?;
    buffer.truncate(read);
    Ok(buffer)
}

#[test]
#[ignore = "T-18: Modbus TCP fecha a conexão em vez de responder exceção 03 para WriteSingleCoil inválido e WriteMultipleRegisters com byte count errado"]
fn modbus_invalid_requests_answer_with_exception_instead_of_closing_the_connection() -> TestResult {
    let port = free_port()?;
    let _server = start_server(port)?;

    // Write Single Coil value must be 0x0000 or 0xFF00 (Modbus Application Protocol V1.1b3 §6.5).
    // Any other value is illegal and the server should answer exception 03 (Illegal Data Value).
    let coil = ask(port, &[0x05, 0x03, 0xE8, 0x12, 0x34]).unwrap_or_default();
    let coil_expected = adu(1, &[0x85, 0x03]);
    assert_eq!(
        coil,
        coil_expected,
        "T-18: WriteSingleCoil(1000, 0x1234) deve responder exceção 03; recebido {}",
        if coil.is_empty() {
            "fim de arquivo (conexão fechada)".to_owned()
        } else {
            format!("{coil:02x?}")
        }
    );

    // Write Multiple Registers quantity 2 requires byte count 4; 3 is an illegal value.
    let registers = ask(
        port,
        &[0x10, 0x00, 0x00, 0x00, 0x02, 0x03, 0x00, 0x01, 0x00],
    )
    .unwrap_or_default();
    let registers_expected = adu(1, &[0x90, 0x03]);
    assert_eq!(
        registers,
        registers_expected,
        "T-18: WriteMultipleRegisters com quantidade 2 e byte count 3 deve responder exceção 03; recebido {}",
        if registers.is_empty() {
            "fim de arquivo (conexão fechada)".to_owned()
        } else {
            format!("{registers:02x?}")
        }
    );
    Ok(())
}
