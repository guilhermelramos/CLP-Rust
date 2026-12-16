//! Answers malformed requests with exception 03 instead of dropping the connection.
//!
//! The `tokio-modbus` decoder refuses some frames (a coil value other than `FF00`/`0000`, a byte
//! count that does not match the quantity) and the server loop then closes the socket. The
//! specification (V1.1b3, section 7) asks for exception 03 (Illegal Data Value) and a live
//! connection. Each client socket therefore goes through a bridge: well-formed frames pass to the
//! service unchanged, and an invalid data field is answered here.
use std::net::SocketAddr;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex},
    net::TcpStream,
};

const HEADER: usize = 7;
const MAX_PDU: usize = 253;
const ILLEGAL_DATA_VALUE: u8 = 0x03;
const PIPE: usize = 64 * 1024;

/// Whether the next bytes of a stream form a frame this layer can judge.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// More bytes are needed.
    Wait,
    /// The bytes are not a Modbus TCP frame; the service decides what to do with them.
    Raw,
    /// One complete frame, with its length in bytes.
    Frame(usize),
}

fn next_frame(buffer: &[u8]) -> Next {
    if buffer.len() < HEADER {
        return Next::Wait;
    }
    let protocol = u16::from_be_bytes([buffer[2], buffer[3]]);
    let rest = usize::from(u16::from_be_bytes([buffer[4], buffer[5]]));
    if protocol != 0 || !(2..=MAX_PDU + 1).contains(&rest) {
        return Next::Raw;
    }
    let total = HEADER - 1 + rest;
    if buffer.len() < total {
        Next::Wait
    } else {
        Next::Frame(total)
    }
}

fn word(pdu: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*pdu.get(at)?, *pdu.get(at + 1)?]))
}

/// True when the data field of a complete request breaks the rules of the specification.
fn has_illegal_data(pdu: &[u8]) -> bool {
    let Some(&function) = pdu.first() else {
        return false;
    };
    let quantity = word(pdu, 3);
    let in_range = |max: u16| quantity.is_some_and(|q| (1..=max).contains(&q));
    match function {
        0x01 | 0x02 => pdu.len() == 5 && !in_range(2000),
        0x03 | 0x04 => pdu.len() == 5 && !in_range(125),
        0x05 => pdu.len() == 5 && !matches!(word(pdu, 3), Some(0x0000 | 0xFF00)),
        0x0F | 0x10 if pdu.len() >= 6 => {
            let (max, bytes) = match (function, quantity) {
                (0x0F, Some(q)) => (1968, usize::from(q).div_ceil(8)),
                (_, Some(q)) => (123, usize::from(q) * 2),
                _ => return false,
            };
            !in_range(max) || usize::from(pdu[5]) != bytes || pdu.len() != 6 + bytes
        }
        _ => false,
    }
}

fn exception(frame: &[u8]) -> [u8; 9] {
    [
        frame[0],
        frame[1],
        0,
        0,
        0,
        3,
        frame[6],
        frame[7] | 0x80,
        ILLEGAL_DATA_VALUE,
    ]
}

/// Put the bridge between a client socket and the Modbus service; returns the service's end.
pub(super) fn guarded(stream: TcpStream, peer: SocketAddr) -> DuplexStream {
    let (service, bridge) = duplex(PIPE);
    tokio::spawn(async move {
        if let Err(error) = relay(stream, bridge).await {
            eprintln!("Conexão Modbus {peer}: {error}");
        }
    });
    service
}

async fn relay(mut client: TcpStream, mut service: DuplexStream) -> std::io::Result<()> {
    let mut pending: Vec<u8> = vec![];
    let mut inbound = [0_u8; 2048];
    let mut outbound = [0_u8; 2048];
    loop {
        tokio::select! {
            read = client.read(&mut inbound) => {
                let read = read?;
                if read == 0 {
                    return Ok(());
                }
                pending.extend_from_slice(&inbound[..read]);
                loop {
                    match next_frame(&pending) {
                        Next::Wait => break,
                        Next::Raw => {
                            service.write_all(&pending).await?;
                            pending.clear();
                            break;
                        }
                        Next::Frame(total) => {
                            let frame: Vec<u8> = pending.drain(..total).collect();
                            if has_illegal_data(&frame[HEADER..]) {
                                client.write_all(&exception(&frame)).await?;
                            } else {
                                service.write_all(&frame).await?;
                            }
                        }
                    }
                }
            }
            read = service.read(&mut outbound) => {
                let read = read?;
                if read == 0 {
                    return Ok(());
                }
                client.write_all(&outbound[..read]).await?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(pdu: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0, 7, 0, 0, 0, 0, 1];
        bytes[5] = (pdu.len() + 1) as u8;
        bytes.extend_from_slice(pdu);
        bytes
    }

    #[test]
    fn frames_are_split_on_the_length_field() {
        let bytes = frame(&[0x03, 0, 0, 0, 1]);
        assert_eq!(next_frame(&bytes[..4]), Next::Wait);
        assert_eq!(next_frame(&bytes[..bytes.len() - 1]), Next::Wait);
        assert_eq!(next_frame(&bytes), Next::Frame(bytes.len()));
        let mut foreign = bytes.clone();
        foreign[3] = 1;
        assert_eq!(next_frame(&foreign), Next::Raw);
    }

    #[test]
    fn invalid_data_fields_are_flagged() {
        assert!(has_illegal_data(&[0x05, 0x03, 0xE8, 0x12, 0x34]));
        assert!(!has_illegal_data(&[0x05, 0x03, 0xE8, 0xFF, 0x00]));
        assert!(!has_illegal_data(&[0x05, 0x03, 0xE8, 0x00, 0x00]));
        assert!(has_illegal_data(&[0x10, 0, 0, 0, 2, 3, 0, 1, 0]));
        assert!(!has_illegal_data(&[0x10, 0, 0, 0, 2, 4, 0, 1, 0, 2]));
        assert!(has_illegal_data(&[0x10, 0, 0, 0, 124, 248]));
        assert!(has_illegal_data(&[0x0F, 0, 0, 0, 9, 1, 0xFF]));
        assert!(!has_illegal_data(&[0x0F, 0, 0, 0, 9, 2, 0xFF, 1]));
        assert!(has_illegal_data(&[0x03, 0, 0, 0, 126]));
        assert!(has_illegal_data(&[0x01, 0, 0, 0, 0]));
        assert!(!has_illegal_data(&[0x03, 0, 0, 0, 125]));
        assert!(!has_illegal_data(&[0x2B, 1, 2]));
    }

    #[test]
    fn the_exception_echoes_transaction_unit_and_function() {
        let bytes = frame(&[0x05, 0x03, 0xE8, 0x12, 0x34]);
        assert_eq!(exception(&bytes), [0, 7, 0, 0, 0, 3, 1, 0x85, 3]);
    }
}
