//! Findings from CLP-Tester round 17. This test reproduces a confirmed Modbus TCP defect and
//! stays `#[ignore]` until the CLI owner fixes it; run with
//! `cargo test -p clp-cli --test tester_round17_findings -- --ignored`.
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
    let deadline = Instant::now() + Duration::from_secs(10);
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(
            Instant::now() < deadline,
            "clp-cli serve não abriu a porta {port}"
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

/// T-53: `guard::has_illegal_data` only recognizes a few exact request lengths (FC05 with five
/// bytes, FC10 with a byte count). Every other malformed PDU is forwarded to the tokio-modbus
/// decoder, which closes the TCP connection. A SCADA client gets EOF instead of Modbus exception
/// 03 (Illegal Data Value). Even FC05 answers correctly only for a five-byte PDU with a bad
/// value; a short FC05 closes the connection like the others.
#[test]
#[ignore]
fn malformed_read_and_single_register_writes_answer_exception_instead_of_closing() -> TestResult {
    let port = free_port()?;
    let _server = start_server(port)?;

    let cases: [(&str, &[u8]); 4] = [
        (
            "Read Coils (FC01) com 2 bytes de dados",
            &[0x01, 0x00, 0x00],
        ),
        (
            "Read Holding Registers (FC03) com 2 bytes de dados",
            &[0x03, 0x00, 0x00],
        ),
        (
            "Write Single Register (FC06) com 2 bytes de dados",
            &[0x06, 0x00, 0x00],
        ),
        (
            "Write Single Coil (FC05) com 2 bytes de dados",
            &[0x05, 0x00, 0x00],
        ),
    ];

    let mut failures = Vec::new();
    for (label, pdu) in cases {
        let reply = ask(port, pdu).unwrap_or_default();
        let expected = adu(1, &[pdu[0] | 0x80, 0x03]);
        if reply != expected {
            failures.push(format!(
                "{label}: esperado {:02x?} (exceção 03), recebido {}",
                expected,
                if reply.is_empty() {
                    "fim de arquivo (conexão fechada)".to_owned()
                } else {
                    format!("{reply:02x?}")
                }
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "T-53: requisições malformadas devem responder exceção 03, não fechar a conexão: {}",
        failures.join("; ")
    );
    Ok(())
}
