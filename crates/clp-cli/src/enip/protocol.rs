//! EtherNet/IP encapsulation and CIP explicit-message wire primitives.
//!
//! All multi-byte fields are little-endian except the IPv4 socket address
//! carried inside a ListIdentity item, which follows network byte order.
use std::net::Ipv4Addr;

pub(crate) const HEADER_LEN: usize = 24;
pub(crate) const DEFAULT_PORT: u16 = 44818;
pub(crate) const PROTOCOL_VERSION: u16 = 1;

/// Default hard limits applied to every new CLI server.
pub(crate) const DEFAULT_MAX_FRAME_DATA: usize = 1024;
pub(crate) const DEFAULT_MAX_SESSIONS: usize = 32;
pub(crate) const DEFAULT_MAX_CONNECTIONS: usize = 64;
/// Token-bucket capacity and refill rate for TCP requests per connection.
pub(crate) const DEFAULT_MAX_REQUESTS_PER_SECOND: u32 = 128;
/// Token-bucket capacity and refill rate for UDP discovery per source IP.
pub(crate) const DEFAULT_MAX_DISCOVERY_PER_SECOND: u32 = 32;

pub(crate) const COMMAND_NOP: u16 = 0x0000;
pub(crate) const COMMAND_LIST_SERVICES: u16 = 0x0004;
pub(crate) const COMMAND_LIST_IDENTITY: u16 = 0x0063;
pub(crate) const COMMAND_REGISTER_SESSION: u16 = 0x0065;
pub(crate) const COMMAND_UNREGISTER_SESSION: u16 = 0x0066;
pub(crate) const COMMAND_SEND_RR_DATA: u16 = 0x006F;
pub(crate) const COMMAND_SEND_UNIT_DATA: u16 = 0x0070;

pub(crate) const ENCAP_STATUS_SUCCESS: u32 = 0x0000;
pub(crate) const ENCAP_STATUS_INVALID_COMMAND: u32 = 0x0001;
pub(crate) const ENCAP_STATUS_INSUFFICIENT_MEMORY: u32 = 0x0002;
pub(crate) const ENCAP_STATUS_MALFORMED: u32 = 0x0003;
pub(crate) const ENCAP_STATUS_INVALID_SESSION: u32 = 0x0064;
pub(crate) const ENCAP_STATUS_INVALID_LENGTH: u32 = 0x0065;
pub(crate) const ENCAP_STATUS_UNSUPPORTED_PROTOCOL: u32 = 0x0069;

pub(crate) const CIP_READ_TAG: u8 = 0x4C;
pub(crate) const CIP_WRITE_TAG: u8 = 0x4D;

pub(crate) const CIP_STATUS_SUCCESS: u8 = 0x00;
pub(crate) const CIP_STATUS_INVALID_VALUE: u8 = 0x03;
pub(crate) const CIP_STATUS_PATH_SYNTAX: u8 = 0x04;
pub(crate) const CIP_STATUS_UNKNOWN_TAG: u8 = 0x05;
pub(crate) const CIP_STATUS_SERVICE_UNSUPPORTED: u8 = 0x08;
pub(crate) const CIP_STATUS_PRIVILEGE: u8 = 0x0F;
pub(crate) const CIP_STATUS_STATE_CONFLICT: u8 = 0x10;

pub(crate) const CIP_TYPE_BOOL: u16 = 0x00C1;
pub(crate) const CIP_TYPE_INT: u16 = 0x00C3;
pub(crate) const CIP_TYPE_DINT: u16 = 0x00C4;
pub(crate) const CIP_TYPE_REAL: u16 = 0x00CA;
pub(crate) const CIP_TYPE_TIME: u16 = 0x00DB;

pub(crate) const ITEM_NULL_ADDRESS: u16 = 0x0000;
pub(crate) const ITEM_UNCONNECTED_DATA: u16 = 0x00B2;
pub(crate) const ITEM_CIP_IDENTITY: u16 = 0x000C;
pub(crate) const ITEM_CIP_SERVICES: u16 = 0x0100;
pub(crate) const SYMBOLIC_SEGMENT: u8 = 0x91;

pub(crate) const VENDOR_ID: u16 = 0x1337;
pub(crate) const DEVICE_TYPE_PLC: u16 = 0x000E;
pub(crate) const PRODUCT_CODE: u16 = 0x0001;
pub(crate) const REVISION_MAJOR: u8 = 1;
pub(crate) const REVISION_MINOR: u8 = 0;
pub(crate) const SERIAL_NUMBER: u32 = 1;
pub(crate) const PRODUCT_NAME: &[u8] = b"clpsim virtual PLC";
pub(crate) const IDENTITY_STATE_OPERATIONAL: u8 = 3;
pub(crate) const CAPABILITY_CIP_TCP: u16 = 0x0020;
pub(crate) const SERVICE_NAME: &[u8] = b"Communications";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Limits {
    pub(crate) max_frame_data: usize,
    pub(crate) max_sessions: usize,
    pub(crate) max_connections: usize,
    pub(crate) max_requests_per_second: u32,
    pub(crate) max_discovery_per_second: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_frame_data: DEFAULT_MAX_FRAME_DATA,
            max_sessions: DEFAULT_MAX_SESSIONS,
            max_connections: DEFAULT_MAX_CONNECTIONS,
            max_requests_per_second: DEFAULT_MAX_REQUESTS_PER_SECOND,
            max_discovery_per_second: DEFAULT_MAX_DISCOVERY_PER_SECOND,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Header {
    pub(crate) command: u16,
    pub(crate) length: u16,
    pub(crate) session: u32,
    pub(crate) status: u32,
    pub(crate) context: [u8; 8],
    pub(crate) options: u32,
}

impl Header {
    pub(crate) fn parse(bytes: &[u8; HEADER_LEN]) -> Self {
        let mut context = [0_u8; 8];
        context.copy_from_slice(&bytes[12..20]);
        Self {
            command: u16::from_le_bytes([bytes[0], bytes[1]]),
            length: u16::from_le_bytes([bytes[2], bytes[3]]),
            session: u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            status: u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
            context,
            options: u32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]),
        }
    }
}

/// Encodes one encapsulation frame. Returns `None` only if the data does not
/// fit the 16-bit encapsulation length field.
pub(crate) fn encode(
    command: u16,
    session: u32,
    status: u32,
    context: &[u8; 8],
    data: &[u8],
) -> Option<Vec<u8>> {
    let length = u16::try_from(data.len()).ok()?;
    let mut out = Vec::with_capacity(HEADER_LEN + data.len());
    out.extend_from_slice(&command.to_le_bytes());
    out.extend_from_slice(&length.to_le_bytes());
    out.extend_from_slice(&session.to_le_bytes());
    out.extend_from_slice(&status.to_le_bytes());
    out.extend_from_slice(context);
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(data);
    Some(out)
}

/// CPF payload for SendRRData with a null address item and one unconnected
/// (UCMM) CIP data item. Used both by the server reply and by tests.
pub(crate) fn send_rr_data(cip: &[u8]) -> Option<Vec<u8>> {
    let length = u16::try_from(cip.len()).ok()?;
    let mut out = Vec::with_capacity(16 + cip.len());
    out.extend_from_slice(&0_u32.to_le_bytes()); // interface handle = CIP
    out.extend_from_slice(&0_u16.to_le_bytes()); // timeout
    out.extend_from_slice(&2_u16.to_le_bytes()); // item count
    out.extend_from_slice(&ITEM_NULL_ADDRESS.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&ITEM_UNCONNECTED_DATA.to_le_bytes());
    out.extend_from_slice(&length.to_le_bytes());
    out.extend_from_slice(cip);
    Some(out)
}

/// Extracts the CIP message from a SendRRData payload, requiring exactly the
/// null address item followed by one non-empty unconnected data item.
pub(crate) fn parse_send_rr_data(data: &[u8]) -> Result<&[u8], ()> {
    if data.len() < 16 {
        return Err(());
    }
    let interface = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    let count = u16::from_le_bytes([data[6], data[7]]);
    if interface != 0 || count != 2 {
        return Err(());
    }
    let address_type = u16::from_le_bytes([data[8], data[9]]);
    let address_len = u16::from_le_bytes([data[10], data[11]]);
    if address_type != ITEM_NULL_ADDRESS || address_len != 0 {
        return Err(());
    }
    let item_type = u16::from_le_bytes([data[12], data[13]]);
    let item_len = usize::from(u16::from_le_bytes([data[14], data[15]]));
    if item_type != ITEM_UNCONNECTED_DATA || item_len < 2 {
        return Err(());
    }
    let start = 16_usize;
    let end = start.checked_add(item_len).ok_or(())?;
    if end != data.len() {
        return Err(());
    }
    Ok(&data[start..end])
}

/// ListServices reply payload advertising CIP over TCP only.
pub(crate) fn list_services_data() -> Vec<u8> {
    let mut out = Vec::with_capacity(26);
    out.extend_from_slice(&1_u16.to_le_bytes()); // item count
    out.extend_from_slice(&ITEM_CIP_SERVICES.to_le_bytes());
    out.extend_from_slice(&20_u16.to_le_bytes()); // item length
    out.extend_from_slice(&PROTOCOL_VERSION.to_le_bytes());
    out.extend_from_slice(&CAPABILITY_CIP_TCP.to_le_bytes());
    let mut name = [0_u8; 16];
    let len = SERVICE_NAME.len().min(name.len());
    name[..len].copy_from_slice(&SERVICE_NAME[..len]);
    out.extend_from_slice(&name);
    out
}

/// ListIdentity reply payload with the minimal CIP Identity item.
pub(crate) fn list_identity_data(ip: Ipv4Addr, port: u16) -> Vec<u8> {
    let name_len = u8::try_from(PRODUCT_NAME.len()).unwrap_or(0);
    let item_len = u16::try_from(34 + PRODUCT_NAME.len()).unwrap_or(0);
    let mut out = Vec::with_capacity(40 + PRODUCT_NAME.len());
    out.extend_from_slice(&1_u16.to_le_bytes()); // item count
    out.extend_from_slice(&ITEM_CIP_IDENTITY.to_le_bytes());
    out.extend_from_slice(&item_len.to_le_bytes());
    out.extend_from_slice(&PROTOCOL_VERSION.to_le_bytes());
    out.extend_from_slice(&[0x00, 0x02]); // AF_INET in network byte order
    out.extend_from_slice(&port.to_be_bytes());
    out.extend_from_slice(&ip.octets());
    out.extend_from_slice(&[0_u8; 8]); // sin_zero
    out.extend_from_slice(&VENDOR_ID.to_le_bytes());
    out.extend_from_slice(&DEVICE_TYPE_PLC.to_le_bytes());
    out.extend_from_slice(&PRODUCT_CODE.to_le_bytes());
    out.push(REVISION_MAJOR);
    out.push(REVISION_MINOR);
    out.extend_from_slice(&0_u16.to_le_bytes()); // status word
    out.extend_from_slice(&SERIAL_NUMBER.to_le_bytes());
    out.push(name_len);
    out.extend_from_slice(PRODUCT_NAME);
    out.push(IDENTITY_STATE_OPERATIONAL);
    out
}

/// Encodes one ANSI Extended Symbol segment (`0x91`) padded to a 16-bit word.
#[cfg(test)]
pub(crate) fn encode_tag_path(tag: &str) -> Option<Vec<u8>> {
    let bytes = tag.as_bytes();
    if bytes.is_empty() || bytes.len() > usize::from(u8::MAX) {
        return None;
    }
    let mut path = Vec::with_capacity(2 + bytes.len() + bytes.len() % 2);
    path.push(SYMBOLIC_SEGMENT);
    path.push(u8::try_from(bytes.len()).ok()?);
    path.extend_from_slice(bytes);
    if bytes.len() % 2 == 1 {
        path.push(0);
    }
    Some(path)
}

#[cfg(test)]
fn cip_request(service: u8, tag: &str, tail: &[u8]) -> Option<Vec<u8>> {
    let path = encode_tag_path(tag)?;
    let words = u8::try_from(path.len() / 2).ok()?;
    let mut out = Vec::with_capacity(2 + path.len() + tail.len());
    out.push(service);
    out.push(words);
    out.extend_from_slice(&path);
    out.extend_from_slice(tail);
    Some(out)
}

/// Single-element Read Tag request for a symbolic project tag.
#[cfg(test)]
pub(crate) fn read_tag_request(tag: &str) -> Option<Vec<u8>> {
    cip_request(CIP_READ_TAG, tag, &1_u16.to_le_bytes())
}

/// Single-element Write Tag request for a symbolic project tag.
#[cfg(test)]
pub(crate) fn write_tag_request(tag: &str, type_id: u16, data: &[u8]) -> Option<Vec<u8>> {
    let mut tail = Vec::with_capacity(4 + data.len());
    tail.extend_from_slice(&type_id.to_le_bytes());
    tail.extend_from_slice(&1_u16.to_le_bytes());
    tail.extend_from_slice(data);
    cip_request(CIP_WRITE_TAG, tag, &tail)
}
