//! OPC UA UA-TCP binary wire primitives for the didactic CLI server.
//!
//! The subset used by `clp-cli opcua` lives here: the UA-TCP chunks (`HEL`,
//! `ACK`, `ERR`, `OPN`, `MSG`, `CLO`), the binary encodings needed by the
//! supported services (`NodeId`, `Variant`, `DataValue`, localized text,
//! extension objects) and the official service type ids and status codes. No
//! encryption is involved: the only accepted security policy is `None`.

use std::fmt;

pub(crate) const MESSAGE_HEADER_LEN: usize = 8;
pub(crate) const DEFAULT_MAX_MESSAGE_SIZE: usize = 64 * 1024;
pub(crate) const DEFAULT_MAX_SESSIONS: usize = 32;
pub(crate) const DEFAULT_MAX_CONNECTIONS: usize = 64;
pub(crate) const DEFAULT_MAX_REQUESTS_PER_SECOND: u32 = 128;
pub(crate) const MAX_OPERATIONS: usize = 1024;
pub(crate) const MAX_BROWSE_REFERENCES: usize = 64;
pub(crate) const MAX_CONTINUATIONS_PER_SESSION: usize = 16;
pub(crate) const MAX_SUBSCRIPTIONS_PER_SESSION: usize = 4;
pub(crate) const MAX_MONITORED_ITEMS_PER_SESSION: usize = 256;
pub(crate) const MAX_PENDING_PUBLISHES_PER_SESSION: usize = 8;
pub(crate) const MAX_PENDING_NOTIFICATION_MESSAGES: usize = 16;
pub(crate) const MAX_RETRANSMISSION_MESSAGES: usize = 16;
pub(crate) const MIN_PUBLISHING_INTERVAL_MS: u64 = 50;
pub(crate) const MAX_PUBLISHING_INTERVAL_MS: u64 = 60_000;
pub(crate) const MIN_SAMPLING_INTERVAL_MS: u64 = 50;
pub(crate) const MAX_SAMPLING_INTERVAL_MS: u64 = 60_000;
pub(crate) const MAX_KEEP_ALIVE_COUNT: u32 = 100;
pub(crate) const MAX_LIFETIME_COUNT: u32 = 10_000;

pub(crate) const SECURITY_POLICY_NONE: &str = "http://opcfoundation.org/UA/SecurityPolicy#None";
pub(crate) const TRANSPORT_PROFILE_URI: &str =
    "http://opcfoundation.org/UA-Profile/Transport/uatcp-uasc-uabinary";
pub(crate) const APPLICATION_URI: &str = "urn:clpsim:virtual-plc";
pub(crate) const PRODUCT_URI: &str = "urn:clpsim";
pub(crate) const APPLICATION_NAME: &str = "clpsim virtual PLC";
pub(crate) const NAMESPACE_URI: &str = "urn:clpsim:virtual-plc";
pub(crate) const NAMESPACE_INDEX: u16 = 1;
pub(crate) const USER_TOKEN_POLICY_ID: &str = "anonymous";
/// 100 ns ticks between 1601-01-01 (OPC UA `DateTime` epoch) and 1970-01-01.
pub(crate) const UA_EPOCH_1970: i64 = 116_444_736_000_000_000;

pub(crate) const SECURITY_MODE_NONE: u32 = 1;
pub(crate) const APPLICATION_TYPE_SERVER: u32 = 0;
pub(crate) const USER_TOKEN_TYPE_ANONYMOUS: u32 = 0;
pub(crate) const REQUEST_TYPE_ISSUE: u32 = 0;
pub(crate) const REQUEST_TYPE_RENEW: u32 = 1;

/// Chunk byte for a final (single-chunk) UA-TCP message.
pub(crate) const CHUNK_FINAL: u8 = b'F';

pub(crate) const MSG_HEL: [u8; 3] = *b"HEL";
pub(crate) const MSG_ACK: [u8; 3] = *b"ACK";
pub(crate) const MSG_ERR: [u8; 3] = *b"ERR";
pub(crate) const MSG_OPN: [u8; 3] = *b"OPN";
pub(crate) const MSG_MSG: [u8; 3] = *b"MSG";
pub(crate) const MSG_CLO: [u8; 3] = *b"CLO";

pub(crate) const SERVICE_FAULT: u32 = 397;
pub(crate) const SERVICE_OPEN_SECURE_CHANNEL_REQUEST: u32 = 446;
pub(crate) const SERVICE_OPEN_SECURE_CHANNEL_RESPONSE: u32 = 449;
pub(crate) const SERVICE_CLOSE_SECURE_CHANNEL_REQUEST: u32 = 452;
pub(crate) const SERVICE_CREATE_SESSION_REQUEST: u32 = 461;
pub(crate) const SERVICE_CREATE_SESSION_RESPONSE: u32 = 464;
pub(crate) const SERVICE_ACTIVATE_SESSION_REQUEST: u32 = 467;
pub(crate) const SERVICE_ACTIVATE_SESSION_RESPONSE: u32 = 470;
pub(crate) const SERVICE_CLOSE_SESSION_REQUEST: u32 = 473;
pub(crate) const SERVICE_CLOSE_SESSION_RESPONSE: u32 = 476;
pub(crate) const SERVICE_GET_ENDPOINTS_REQUEST: u32 = 428;
pub(crate) const SERVICE_GET_ENDPOINTS_RESPONSE: u32 = 431;
pub(crate) const SERVICE_BROWSE_REQUEST: u32 = 527;
pub(crate) const SERVICE_BROWSE_RESPONSE: u32 = 530;
pub(crate) const SERVICE_BROWSE_NEXT_REQUEST: u32 = 533;
pub(crate) const SERVICE_BROWSE_NEXT_RESPONSE: u32 = 536;
pub(crate) const SERVICE_READ_REQUEST: u32 = 631;
pub(crate) const SERVICE_READ_RESPONSE: u32 = 634;
pub(crate) const SERVICE_WRITE_REQUEST: u32 = 673;
pub(crate) const SERVICE_WRITE_RESPONSE: u32 = 676;
pub(crate) const SERVICE_CREATE_MONITORED_ITEMS_REQUEST: u32 = 751;
pub(crate) const SERVICE_CREATE_MONITORED_ITEMS_RESPONSE: u32 = 754;
pub(crate) const SERVICE_MODIFY_MONITORED_ITEMS_REQUEST: u32 = 763;
pub(crate) const SERVICE_MODIFY_MONITORED_ITEMS_RESPONSE: u32 = 766;
pub(crate) const SERVICE_SET_MONITORING_MODE_REQUEST: u32 = 769;
pub(crate) const SERVICE_SET_MONITORING_MODE_RESPONSE: u32 = 772;
pub(crate) const SERVICE_DELETE_MONITORED_ITEMS_REQUEST: u32 = 781;
pub(crate) const SERVICE_DELETE_MONITORED_ITEMS_RESPONSE: u32 = 784;
pub(crate) const SERVICE_CREATE_SUBSCRIPTION_REQUEST: u32 = 787;
pub(crate) const SERVICE_CREATE_SUBSCRIPTION_RESPONSE: u32 = 790;
pub(crate) const SERVICE_MODIFY_SUBSCRIPTION_REQUEST: u32 = 793;
pub(crate) const SERVICE_MODIFY_SUBSCRIPTION_RESPONSE: u32 = 796;
pub(crate) const SERVICE_SET_PUBLISHING_MODE_REQUEST: u32 = 799;
pub(crate) const SERVICE_SET_PUBLISHING_MODE_RESPONSE: u32 = 802;
pub(crate) const SERVICE_PUBLISH_REQUEST: u32 = 826;
pub(crate) const SERVICE_PUBLISH_RESPONSE: u32 = 829;
pub(crate) const SERVICE_REPUBLISH_REQUEST: u32 = 832;
pub(crate) const SERVICE_REPUBLISH_RESPONSE: u32 = 835;
pub(crate) const SERVICE_DELETE_SUBSCRIPTIONS_REQUEST: u32 = 847;
pub(crate) const SERVICE_DELETE_SUBSCRIPTIONS_RESPONSE: u32 = 850;
pub(crate) const ANONYMOUS_IDENTITY_TOKEN: u32 = 321;
pub(crate) const DATA_CHANGE_FILTER_ENCODING_BINARY: u32 = 724;
pub(crate) const DATA_CHANGE_NOTIFICATION_ENCODING_BINARY: u32 = 811;

pub(crate) const STATUS_GOOD: u32 = 0x0000_0000;
pub(crate) const STATUS_BAD_INTERNAL_ERROR: u32 = 0x8002_0000;
pub(crate) const STATUS_BAD_DECODING_ERROR: u32 = 0x8007_0000;
pub(crate) const STATUS_BAD_SERVICE_UNSUPPORTED: u32 = 0x800B_0000;
pub(crate) const STATUS_BAD_NOTHING_TO_DO: u32 = 0x800F_0000;
pub(crate) const STATUS_BAD_TOO_MANY_OPERATIONS: u32 = 0x8010_0000;
pub(crate) const STATUS_BAD_IDENTITY_TOKEN_INVALID: u32 = 0x8020_0000;
pub(crate) const STATUS_BAD_SESSION_ID_INVALID: u32 = 0x8025_0000;
pub(crate) const STATUS_BAD_SESSION_NOT_ACTIVATED: u32 = 0x8027_0000;
pub(crate) const STATUS_BAD_REQUEST_HEADER_INVALID: u32 = 0x802A_0000;
pub(crate) const STATUS_BAD_TIMESTAMPS_TO_RETURN_INVALID: u32 = 0x802B_0000;
pub(crate) const STATUS_BAD_NODE_ID_UNKNOWN: u32 = 0x8034_0000;
pub(crate) const STATUS_BAD_ATTRIBUTE_ID_INVALID: u32 = 0x8035_0000;
pub(crate) const STATUS_BAD_INDEX_RANGE_INVALID: u32 = 0x8036_0000;
pub(crate) const STATUS_BAD_DATA_ENCODING_UNSUPPORTED: u32 = 0x8039_0000;
pub(crate) const STATUS_BAD_NOT_WRITABLE: u32 = 0x803B_0000;
pub(crate) const STATUS_BAD_OUT_OF_RANGE: u32 = 0x803C_0000;
pub(crate) const STATUS_BAD_SUBSCRIPTION_ID_INVALID: u32 = 0x8028_0000;
pub(crate) const STATUS_BAD_MONITORING_MODE_INVALID: u32 = 0x8041_0000;
pub(crate) const STATUS_BAD_MONITORED_ITEM_ID_INVALID: u32 = 0x8042_0000;
pub(crate) const STATUS_BAD_MONITORED_ITEM_FILTER_INVALID: u32 = 0x8043_0000;
pub(crate) const STATUS_BAD_MONITORED_ITEM_FILTER_UNSUPPORTED: u32 = 0x8044_0000;
pub(crate) const STATUS_BAD_CONTINUATION_POINT_INVALID: u32 = 0x804A_0000;
pub(crate) const STATUS_BAD_NO_CONTINUATION_POINTS: u32 = 0x804B_0000;
pub(crate) const STATUS_BAD_TOO_MANY_SUBSCRIPTIONS: u32 = 0x8077_0000;
pub(crate) const STATUS_BAD_TOO_MANY_PUBLISH_REQUESTS: u32 = 0x8078_0000;
pub(crate) const STATUS_BAD_NO_SUBSCRIPTION: u32 = 0x8079_0000;
pub(crate) const STATUS_BAD_MESSAGE_NOT_AVAILABLE: u32 = 0x807B_0000;
pub(crate) const STATUS_BAD_DEADBAND_FILTER_INVALID: u32 = 0x808E_0000;
pub(crate) const STATUS_BAD_TOO_MANY_MONITORED_ITEMS: u32 = 0x80DB_0000;
pub(crate) const STATUS_BAD_BROWSE_DIRECTION_INVALID: u32 = 0x804D_0000;
pub(crate) const STATUS_BAD_SECURITY_MODE_REJECTED: u32 = 0x8054_0000;
pub(crate) const STATUS_BAD_SECURITY_POLICY_REJECTED: u32 = 0x8055_0000;
pub(crate) const STATUS_BAD_TOO_MANY_SESSIONS: u32 = 0x8056_0000;
pub(crate) const STATUS_BAD_TCP_MESSAGE_TYPE_INVALID: u32 = 0x807E_0000;
pub(crate) const STATUS_BAD_TCP_SECURE_CHANNEL_UNKNOWN: u32 = 0x807F_0000;
pub(crate) const STATUS_BAD_TCP_MESSAGE_TOO_LARGE: u32 = 0x8080_0000;
pub(crate) const STATUS_BAD_TCP_NOT_ENOUGH_RESOURCES: u32 = 0x8081_0000;
pub(crate) const STATUS_BAD_TCP_ENDPOINT_URL_INVALID: u32 = 0x8083_0000;
pub(crate) const STATUS_BAD_SECURE_CHANNEL_TOKEN_UNKNOWN: u32 = 0x8087_0000;
pub(crate) const STATUS_BAD_TYPE_MISMATCH: u32 = 0x8074_0000;
pub(crate) const STATUS_BAD_INVALID_STATE: u32 = 0x80AF_0000;
pub(crate) const STATUS_BAD_RESPONSE_TOO_LARGE: u32 = 0x80B9_0000;
pub(crate) const STATUS_BAD_PROTOCOL_VERSION_UNSUPPORTED: u32 = 0x80BE_0000;

/// Hard limits applied to every new OPC UA server instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Limits {
    pub(crate) max_message_size: usize,
    pub(crate) max_sessions: usize,
    pub(crate) max_connections: usize,
    pub(crate) max_requests_per_second: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_message_size: DEFAULT_MAX_MESSAGE_SIZE,
            max_sessions: DEFAULT_MAX_SESSIONS,
            max_connections: DEFAULT_MAX_CONNECTIONS,
            max_requests_per_second: DEFAULT_MAX_REQUESTS_PER_SECOND,
        }
    }
}

/// Converts virtual milliseconds to an OPC UA `DateTime` (100 ns ticks since
/// 1601-01-01), keeping responses deterministic for the same virtual time.
pub(crate) fn datetime_from_ms(ms: u64) -> i64 {
    let ticks = i64::try_from(ms).unwrap_or(i64::MAX).saturating_mul(10_000);
    UA_EPOCH_1970.saturating_add(ticks)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DecodeError;

impl fmt::Display for DecodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("mensagem OPC UA truncada ou inválida")
    }
}

impl std::error::Error for DecodeError {}

/// OPC UA `NodeId`; numeric ids are canonicalized to their shortest form when
/// built by the server or read from the wire, so equivalent encodings match.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum NodeId {
    TwoByte(u8),
    FourByte { namespace: u8, id: u16 },
    Numeric { namespace: u16, id: u32 },
    String { namespace: u16, id: String },
    Guid { namespace: u16, id: [u8; 16] },
    ByteString { namespace: u16, id: Vec<u8> },
}

impl NodeId {
    pub(crate) fn numeric(namespace: u16, id: u32) -> Self {
        if namespace == 0 && id <= 0xFF {
            Self::TwoByte(id as u8)
        } else if namespace <= 0xFF && id <= 0xFFFF {
            Self::FourByte {
                namespace: namespace as u8,
                id: id as u16,
            }
        } else {
            Self::Numeric { namespace, id }
        }
    }

    pub(crate) fn string(namespace: u16, id: impl Into<String>) -> Self {
        Self::String {
            namespace,
            id: id.into(),
        }
    }

    pub(crate) fn is_null(&self) -> bool {
        matches!(
            self,
            Self::TwoByte(0)
                | Self::FourByte {
                    namespace: 0,
                    id: 0,
                }
                | Self::Numeric {
                    namespace: 0,
                    id: 0,
                    ..
                }
        )
    }

    pub(crate) fn namespace_zero(&self) -> Option<u32> {
        match self {
            Self::TwoByte(id) => Some(u32::from(*id)),
            Self::FourByte { namespace: 0, id } => Some(u32::from(*id)),
            Self::Numeric { namespace: 0, id } => Some(*id),
            _ => None,
        }
    }
}

/// Binary reader bounded by the chunk payload already validated by the server.
pub(crate) struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    pub(crate) fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.at)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.remaining() == 0
    }

    pub(crate) fn finish(&self) -> Result<(), DecodeError> {
        if self.is_empty() {
            Ok(())
        } else {
            Err(DecodeError)
        }
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], DecodeError> {
        let end = self.at.checked_add(count).ok_or(DecodeError)?;
        let slice = self.data.get(self.at..end).ok_or(DecodeError)?;
        self.at = end;
        Ok(slice)
    }

    pub(crate) fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take(1)?[0])
    }

    pub(crate) fn bool(&mut self) -> Result<bool, DecodeError> {
        Ok(self.u8()? != 0)
    }

    pub(crate) fn u16(&mut self) -> Result<u16, DecodeError> {
        let bytes: [u8; 2] = self.take(2)?.try_into().map_err(|_| DecodeError)?;
        Ok(u16::from_le_bytes(bytes))
    }

    pub(crate) fn i32(&mut self) -> Result<i32, DecodeError> {
        let bytes: [u8; 4] = self.take(4)?.try_into().map_err(|_| DecodeError)?;
        Ok(i32::from_le_bytes(bytes))
    }

    pub(crate) fn u32(&mut self) -> Result<u32, DecodeError> {
        let bytes: [u8; 4] = self.take(4)?.try_into().map_err(|_| DecodeError)?;
        Ok(u32::from_le_bytes(bytes))
    }

    pub(crate) fn i64(&mut self) -> Result<i64, DecodeError> {
        let bytes: [u8; 8] = self.take(8)?.try_into().map_err(|_| DecodeError)?;
        Ok(i64::from_le_bytes(bytes))
    }

    pub(crate) fn f64(&mut self) -> Result<f64, DecodeError> {
        let bytes: [u8; 8] = self.take(8)?.try_into().map_err(|_| DecodeError)?;
        Ok(f64::from_le_bytes(bytes))
    }

    /// Array length: `-1` is a null array and reads as empty; other negative
    /// values are malformed.
    pub(crate) fn count(&mut self) -> Result<usize, DecodeError> {
        let count = self.i32()?;
        if count == -1 {
            Ok(0)
        } else {
            usize::try_from(count).map_err(|_| DecodeError)
        }
    }

    pub(crate) fn string_opt(&mut self) -> Result<Option<String>, DecodeError> {
        let length = self.i32()?;
        if length == -1 {
            return Ok(None);
        }
        let length = usize::try_from(length).map_err(|_| DecodeError)?;
        if length > self.remaining() {
            return Err(DecodeError);
        }
        let bytes = self.take(length)?;
        let text = std::str::from_utf8(bytes).map_err(|_| DecodeError)?;
        Ok(Some(text.to_owned()))
    }

    pub(crate) fn string(&mut self) -> Result<String, DecodeError> {
        Ok(self.string_opt()?.unwrap_or_default())
    }

    pub(crate) fn byte_string_opt(&mut self) -> Result<Option<&'a [u8]>, DecodeError> {
        let length = self.i32()?;
        if length == -1 {
            return Ok(None);
        }
        let length = usize::try_from(length).map_err(|_| DecodeError)?;
        if length > self.remaining() {
            return Err(DecodeError);
        }
        Ok(Some(self.take(length)?))
    }

    pub(crate) fn skip_byte_string(&mut self) -> Result<(), DecodeError> {
        let _ = self.byte_string_opt()?;
        Ok(())
    }

    pub(crate) fn node_id(&mut self) -> Result<NodeId, DecodeError> {
        let encoding = self.u8()?;
        let has_namespace_uri = encoding & 0x80 != 0;
        let has_server_index = encoding & 0x40 != 0;
        let kind = encoding & 0x3F;
        let node = match kind {
            0x00 => NodeId::TwoByte(self.u8()?),
            0x01 => {
                let namespace = self.u8()?;
                let id = self.u16()?;
                NodeId::numeric(u16::from(namespace), u32::from(id))
            }
            0x02 => {
                let namespace = self.u16()?;
                let id = self.u32()?;
                NodeId::numeric(namespace, id)
            }
            0x03 => NodeId::String {
                namespace: self.u16()?,
                id: self.string()?,
            },
            0x04 => {
                let namespace = self.u16()?;
                let bytes: [u8; 16] = self.take(16)?.try_into().map_err(|_| DecodeError)?;
                NodeId::Guid {
                    namespace,
                    id: bytes,
                }
            }
            0x05 => NodeId::ByteString {
                namespace: self.u16()?,
                id: self.byte_string_opt()?.unwrap_or_default().to_vec(),
            },
            _ => return Err(DecodeError),
        };
        if has_namespace_uri {
            let _ = self.string_opt()?;
        }
        if has_server_index {
            let _ = self.u32()?;
        }
        Ok(node)
    }

    pub(crate) fn qualified_name(&mut self) -> Result<(u16, String), DecodeError> {
        let namespace = self.u16()?;
        let name = self.string()?;
        Ok((namespace, name))
    }

    pub(crate) fn skip_localized_text(&mut self) -> Result<(), DecodeError> {
        let mask = self.u8()?;
        if mask & 0x01 != 0 {
            let _ = self.string_opt()?;
        }
        if mask & 0x02 != 0 {
            let _ = self.string_opt()?;
        }
        if mask & !0x03 != 0 {
            return Err(DecodeError);
        }
        Ok(())
    }

    /// Skips an `ExtensionObject` header and body, returning the type id and
    /// the raw binary body when present.
    pub(crate) fn extension_object(&mut self) -> Result<(NodeId, Option<Vec<u8>>), DecodeError> {
        let type_id = self.node_id()?;
        let encoding = self.u8()?;
        let body = match encoding {
            0 => None,
            1 | 2 => Some(self.byte_string_opt()?.unwrap_or_default().to_vec()),
            _ => return Err(DecodeError),
        };
        Ok((type_id, body))
    }

    /// Reads a `DataValue` sent in a `WriteValue`. Status and timestamps are
    /// validated and skipped (the server ignores them); the value, when
    /// present, is reduced to the scalar types the virtual PLC can write.
    pub(crate) fn write_data_value(&mut self) -> Result<Option<WriteVariant>, DecodeError> {
        let mask = self.u8()?;
        if mask & !0x3F != 0 {
            return Err(DecodeError);
        }
        let value = if mask & 0x01 != 0 {
            Some(self.write_variant(0)?)
        } else {
            None
        };
        if mask & 0x02 != 0 {
            let _ = self.u32()?;
        }
        if mask & 0x04 != 0 {
            let _ = self.i64()?;
        }
        if mask & 0x10 != 0 {
            let _ = self.u16()?;
        }
        if mask & 0x08 != 0 {
            let _ = self.i64()?;
        }
        if mask & 0x20 != 0 {
            let _ = self.u16()?;
        }
        Ok(value)
    }

    fn write_variant(&mut self, depth: u8) -> Result<WriteVariant, DecodeError> {
        if depth > MAX_VARIANT_DEPTH {
            return Err(DecodeError);
        }
        let type_id = self.u8()?;
        let array = type_id & 0x80 != 0;
        let dimensions = type_id & 0x40 != 0;
        if dimensions && !array {
            return Err(DecodeError);
        }
        if array {
            let element = type_id & 0x3F;
            if element == 0 || element > 25 {
                return Err(DecodeError);
            }
            let count = self.count()?;
            // Every built-in value consumes at least one byte, so a count
            // larger than the remaining bytes can only be a truncated payload.
            if count > self.remaining() {
                return Err(DecodeError);
            }
            for _ in 0..count {
                self.skip_builtin(element, depth)?;
            }
            if dimensions {
                self.skip_array_dimensions()?;
            }
            return Ok(WriteVariant::Other);
        }
        match type_id {
            0 => Ok(WriteVariant::Other),
            1 => Ok(WriteVariant::Boolean(self.bool()?)),
            4 => Ok(WriteVariant::Int16(self.u16()? as i16)),
            6 => Ok(WriteVariant::Int32(self.i32()?)),
            10 => Ok(WriteVariant::Float(f32::from_bits(self.u32()?))),
            other => {
                self.skip_builtin(other, depth)?;
                Ok(WriteVariant::Other)
            }
        }
    }

    /// Consumes the `ArrayDimensions` tail present when the array dimensions
    /// bit (`0x40`) is set: an `Int32` count followed by that many `Int32`.
    fn skip_array_dimensions(&mut self) -> Result<(), DecodeError> {
        let count = self.count()?;
        if count > self.remaining() / 4 {
            return Err(DecodeError);
        }
        for _ in 0..count {
            let _ = self.i32()?;
        }
        Ok(())
    }

    fn skip_builtin(&mut self, type_id: u8, depth: u8) -> Result<(), DecodeError> {
        if depth >= MAX_VARIANT_DEPTH || type_id & 0xC0 != 0 {
            return Err(DecodeError);
        }
        match type_id {
            1..=3 => {
                let _ = self.u8()?;
            }
            4 | 5 => {
                let _ = self.u16()?;
            }
            6 | 7 | 10 | 19 => {
                let _ = self.u32()?;
            }
            8 | 9 | 11 | 13 => {
                let _ = self.i64()?;
            }
            12 => {
                let _ = self.string_opt()?;
            }
            14 => {
                let _ = self.take(16)?;
            }
            15 | 16 => {
                let _ = self.byte_string_opt()?;
            }
            17 | 18 => {
                let _ = self.node_id()?;
            }
            20 => {
                let _ = self.qualified_name()?;
            }
            21 => self.skip_localized_text()?,
            22 => {
                let _ = self.extension_object()?;
            }
            23 => self.skip_data_value(depth + 1)?,
            24 => {
                let _ = self.write_variant(depth + 1)?;
            }
            25 => self.skip_diagnostic_info(depth + 1)?,
            _ => return Err(DecodeError),
        }
        Ok(())
    }

    fn skip_data_value(&mut self, depth: u8) -> Result<(), DecodeError> {
        if depth > MAX_VARIANT_DEPTH {
            return Err(DecodeError);
        }
        let mask = self.u8()?;
        if mask & !0x3F != 0 {
            return Err(DecodeError);
        }
        if mask & 0x01 != 0 {
            let _ = self.write_variant(depth)?;
        }
        if mask & 0x02 != 0 {
            let _ = self.u32()?;
        }
        if mask & 0x04 != 0 {
            let _ = self.i64()?;
        }
        if mask & 0x10 != 0 {
            let _ = self.u16()?;
        }
        if mask & 0x08 != 0 {
            let _ = self.i64()?;
        }
        if mask & 0x20 != 0 {
            let _ = self.u16()?;
        }
        Ok(())
    }

    fn skip_diagnostic_info(&mut self, depth: u8) -> Result<(), DecodeError> {
        if depth > MAX_VARIANT_DEPTH {
            return Err(DecodeError);
        }
        let mask = self.u8()?;
        if mask & !0x7F != 0 {
            return Err(DecodeError);
        }
        for bit in [0x01, 0x02, 0x04, 0x08] {
            if mask & bit != 0 {
                let _ = self.i32()?;
            }
        }
        if mask & 0x10 != 0 {
            let _ = self.string_opt()?;
        }
        if mask & 0x20 != 0 {
            let _ = self.u32()?;
        }
        if mask & 0x40 != 0 {
            self.skip_diagnostic_info(depth + 1)?;
        }
        Ok(())
    }
}

/// Binary writer that appends little-endian OPC UA values.
#[derive(Debug, Default)]
pub(crate) struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    pub(crate) fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    pub(crate) fn as_slice(&self) -> &[u8] {
        &self.bytes
    }

    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub(crate) fn raw(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    pub(crate) fn u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    pub(crate) fn bool(&mut self, value: bool) {
        self.u8(u8::from(value));
    }

    pub(crate) fn u16(&mut self, value: u16) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn i16(&mut self, value: i16) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn i32(&mut self, value: i32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn i64(&mut self, value: i64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn f32(&mut self, value: f32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn f64(&mut self, value: f64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn string(&mut self, value: &str) {
        let length = i32::try_from(value.len()).unwrap_or(i32::MAX);
        self.i32(length);
        self.bytes.extend_from_slice(value.as_bytes());
    }

    pub(crate) fn opt_string(&mut self, value: Option<&str>) {
        match value {
            Some(text) => self.string(text),
            None => self.i32(-1),
        }
    }

    pub(crate) fn byte_string(&mut self, value: &[u8]) {
        let length = i32::try_from(value.len()).unwrap_or(i32::MAX);
        self.i32(length);
        self.bytes.extend_from_slice(value);
    }

    pub(crate) fn null_byte_string(&mut self) {
        self.i32(-1);
    }

    pub(crate) fn node_id(&mut self, node: &NodeId) {
        match node {
            NodeId::TwoByte(id) => {
                self.u8(0x00);
                self.u8(*id);
            }
            NodeId::FourByte { namespace, id } => {
                self.u8(0x01);
                self.u8(*namespace);
                self.u16(*id);
            }
            NodeId::Numeric { namespace, id } => {
                self.u8(0x02);
                self.u16(*namespace);
                self.u32(*id);
            }
            NodeId::String { namespace, id } => {
                self.u8(0x03);
                self.u16(*namespace);
                self.string(id);
            }
            NodeId::Guid { namespace, id } => {
                self.u8(0x04);
                self.u16(*namespace);
                self.raw(id);
            }
            NodeId::ByteString { namespace, id } => {
                self.u8(0x05);
                self.u16(*namespace);
                self.byte_string(id);
            }
        }
    }

    pub(crate) fn expanded_node_id(&mut self, node: &NodeId) {
        self.node_id(node);
    }

    pub(crate) fn qualified_name(&mut self, namespace: u16, name: &str) {
        self.u16(namespace);
        self.string(name);
    }

    pub(crate) fn localized_text(&mut self, text: &str) {
        self.u8(0x02);
        self.string(text);
    }

    pub(crate) fn empty_localized_text(&mut self) {
        self.u8(0x00);
    }

    pub(crate) fn null_extension_object(&mut self) {
        self.node_id(&NodeId::TwoByte(0));
        self.u8(0x00);
    }

    pub(crate) fn null_diagnostic_info(&mut self) {
        self.u8(0x00);
    }

    pub(crate) fn variant(&mut self, value: &Variant) {
        value.encode(self);
    }
}

/// Maximum nesting of Variant, DataValue and DiagnosticInfo values accepted
/// while skipping write payloads, to bound recursion on hostile frames.
const MAX_VARIANT_DEPTH: u8 = 8;

/// Scalar value supplied to `Write`, reduced to the PLC-writable types.
/// The null variant and any other well-formed built-in scalar or array, with
/// or without array dimensions, is consumed and reported as `Other`, so a type
/// mismatch is a per-item error without breaking the rest of the request.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum WriteVariant {
    Boolean(bool),
    Int16(i16),
    Int32(i32),
    Float(f32),
    Other,
}

/// Scalar or one-dimensional array values used by the read services.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Variant {
    Boolean(bool),
    Int16(i16),
    Int32(i32),
    Float(f32),
    UInt32(u32),
    Byte(u8),
    Double(f64),
    DateTime(i64),
    NodeId(NodeId),
    QualifiedName { namespace: u16, name: String },
    LocalizedText(String),
    Int32Array(Vec<i32>),
    StringArray(Vec<String>),
}

impl Variant {
    fn encode(&self, writer: &mut Writer) {
        match self {
            Self::Boolean(value) => {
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
            Self::UInt32(value) => {
                writer.u8(7);
                writer.u32(*value);
            }
            Self::Float(value) => {
                writer.u8(10);
                writer.f32(*value);
            }
            Self::Double(value) => {
                writer.u8(11);
                writer.f64(*value);
            }
            Self::DateTime(value) => {
                writer.u8(13);
                writer.i64(*value);
            }
            Self::Byte(value) => {
                writer.u8(3);
                writer.u8(*value);
            }
            Self::NodeId(value) => {
                writer.u8(17);
                writer.node_id(value);
            }
            Self::QualifiedName { namespace, name } => {
                writer.u8(20);
                writer.qualified_name(*namespace, name);
            }
            Self::LocalizedText(text) => {
                writer.u8(21);
                writer.localized_text(text);
            }
            Self::Int32Array(values) => {
                writer.u8(0x80 | 6);
                writer.i32(i32::try_from(values.len()).unwrap_or(i32::MAX));
                for value in values {
                    writer.i32(*value);
                }
            }
            Self::StringArray(values) => {
                writer.u8(0x80 | 12);
                writer.i32(i32::try_from(values.len()).unwrap_or(i32::MAX));
                for value in values {
                    writer.string(value);
                }
            }
        }
    }
}

/// Encodes one UA-TCP chunk (`type` + chunk byte + length + payload).
pub(crate) fn encode_chunk(kind: [u8; 3], chunk: u8, payload: &[u8]) -> Option<Vec<u8>> {
    let size = u32::try_from(MESSAGE_HEADER_LEN.checked_add(payload.len())?).ok()?;
    let mut out = Vec::with_capacity(MESSAGE_HEADER_LEN + payload.len());
    out.extend_from_slice(&kind);
    out.push(chunk);
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(payload);
    Some(out)
}

/// Writes a standard `ResponseHeader` with an empty diagnostic block.
pub(crate) fn response_header(writer: &mut Writer, request_handle: u32, status: u32) {
    writer.i64(UA_EPOCH_1970);
    writer.u32(request_handle);
    writer.u32(status);
    writer.null_diagnostic_info();
    writer.i32(0);
    writer.null_extension_object();
}

/// Encodes a `ServiceFault` response body (type id + `ResponseHeader`).
pub(crate) fn service_fault_body(request_handle: u32, status: u32) -> Vec<u8> {
    let mut writer = Writer::new();
    writer.node_id(&NodeId::numeric(0, SERVICE_FAULT));
    response_header(&mut writer, request_handle, status);
    writer.into_bytes()
}
