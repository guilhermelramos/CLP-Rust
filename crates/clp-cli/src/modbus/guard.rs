//! Answers malformed requests with exception 03 instead of dropping the connection.
//!
//! The `tokio-modbus` decoder refuses some frames (a coil value other than `FF00`/`0000`, a byte
//! count that does not match the quantity) and the server loop then closes the socket. The
//! specification (V1.1b3, section 7) asks for exception 03 (Illegal Data Value) and a live
//! connection. Each client socket therefore goes through a bridge: well-formed frames pass to the
//! service unchanged, and an invalid data field is answered here. Replies leave in the order the
//! requests arrived, as simple clients expect, even when one was answered by the bridge itself.
use std::{collections::VecDeque, net::SocketAddr};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream, duplex},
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

/// Replies owed to the client, oldest first. `None` waits for the service; `Some` is ready.
#[derive(Default)]
struct Replies(VecDeque<Option<Vec<u8>>>);

impl Replies {
    fn expect_service(&mut self) {
        self.0.push_back(None);
    }

    fn answer_now(&mut self, reply: Vec<u8>) {
        self.0.push_back(Some(reply));
    }

    /// The service answers in the order it was asked, so its reply fills the oldest open slot.
    fn service_replied(&mut self, reply: Vec<u8>) {
        match self.0.iter_mut().find(|slot| slot.is_none()) {
            Some(slot) => *slot = Some(reply),
            None => self.0.push_back(Some(reply)),
        }
    }

    /// Replies that can leave now without passing one that is still open.
    fn ready(&mut self) -> Vec<Vec<u8>> {
        let mut ready = vec![];
        while let Some(Some(_)) = self.0.front() {
            ready.extend(self.0.pop_front().flatten());
        }
        ready
    }
}

async fn relay<C>(mut client: C, mut service: DuplexStream) -> std::io::Result<()>
where
    C: AsyncRead + AsyncWrite + Unpin,
{
    let mut pending: Vec<u8> = vec![];
    let mut produced: Vec<u8> = vec![];
    let mut replies = Replies::default();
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
                                replies.answer_now(exception(&frame).to_vec());
                            } else {
                                replies.expect_service();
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
                produced.extend_from_slice(&outbound[..read]);
                loop {
                    match next_frame(&produced) {
                        Next::Wait => break,
                        Next::Raw => {
                            client.write_all(&produced).await?;
                            produced.clear();
                            break;
                        }
                        Next::Frame(total) => {
                            replies.service_replied(produced.drain(..total).collect());
                        }
                    }
                }
            }
        }
        for reply in replies.ready() {
            client.write_all(&reply).await?;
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

    #[tokio::test]
    async fn replies_keep_the_order_of_the_requests() -> std::io::Result<()> {
        let (mut client, client_end) = duplex(PIPE);
        let (mut service, bridge_end) = duplex(PIPE);
        let relaying = tokio::spawn(relay(client_end, bridge_end));
        // Valid, invalid, valid: transactions 1, 2 and 3 in a single write.
        let mut request = vec![];
        for (tx, pdu) in [
            (1_u8, [0x01, 0, 0, 0, 1]),
            (2, [0x05, 0x03, 0xE8, 0x12, 0x34]),
            (3, [0x01, 0, 0, 0, 1]),
        ] {
            let mut bytes = frame(&pdu);
            bytes[1] = tx;
            request.extend(bytes);
        }
        client.write_all(&request).await?;
        // The service answers each request it receives with a one-coil read response.
        let mut forwarded = [0_u8; 24];
        service.read_exact(&mut forwarded).await?;
        assert_eq!([forwarded[1], forwarded[13]], [1, 3]);
        for tx in [1_u8, 3] {
            service.write_all(&[0, tx, 0, 0, 0, 4, 1, 1, 1, 0]).await?;
        }
        let mut answers = [0_u8; 29];
        client.read_exact(&mut answers).await?;
        let order: Vec<u8> = [0, 10, 19].iter().map(|at| answers[at + 1]).collect();
        assert_eq!(order, [1, 2, 3]);
        assert_eq!(&answers[16..19], &[1, 0x85, 3]);
        drop(client);
        drop(service);
        relaying.await.map_err(std::io::Error::other)??;
        Ok(())
    }
}
