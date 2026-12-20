//! CIP explicit tag services mapped onto project tags and the simulation.
use super::protocol::{
    CIP_READ_TAG, CIP_STATUS_INVALID_VALUE, CIP_STATUS_PATH_SYNTAX, CIP_STATUS_PRIVILEGE,
    CIP_STATUS_SERVICE_UNSUPPORTED, CIP_STATUS_STATE_CONFLICT, CIP_STATUS_SUCCESS,
    CIP_STATUS_UNKNOWN_TAG, CIP_TYPE_BOOL, CIP_TYPE_DINT, CIP_TYPE_INT, CIP_TYPE_REAL,
    CIP_TYPE_TIME, CIP_WRITE_TAG, SYMBOLIC_SEGMENT,
};
use clp_core::{Address, DataType, ProcessImage, Value};
use clp_scenario::{Simulation, Variable};

/// Longest symbolic tag name accepted in a CIP request path.
pub(crate) const MAX_TAG_BYTES: usize = 64;

fn error_reply(service: u8, status: u8) -> Vec<u8> {
    vec![service | 0x80, 0x00, status, 0x00]
}

fn read_reply(type_id: u16, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(6 + data.len());
    out.push(CIP_READ_TAG | 0x80);
    out.extend_from_slice(&[0x00, CIP_STATUS_SUCCESS, 0x00]);
    out.extend_from_slice(&type_id.to_le_bytes());
    out.extend_from_slice(data);
    out
}

fn write_reply() -> Vec<u8> {
    vec![CIP_WRITE_TAG | 0x80, 0x00, CIP_STATUS_SUCCESS, 0x00]
}

/// Parses the single symbolic segment of a CIP request and returns the tag
/// name plus the service-specific data after the path.
fn request_path(request: &[u8]) -> Result<(&str, &[u8]), u8> {
    let words = *request.get(1).ok_or(CIP_STATUS_PATH_SYNTAX)?;
    if words == 0 {
        return Err(CIP_STATUS_PATH_SYNTAX);
    }
    let path_len = usize::from(words) * 2;
    let body_start = 2usize.checked_add(path_len).ok_or(CIP_STATUS_PATH_SYNTAX)?;
    if request.len() < body_start {
        return Err(CIP_STATUS_PATH_SYNTAX);
    }
    let path = &request[2..body_start];
    if path.first() != Some(&SYMBOLIC_SEGMENT) {
        return Err(CIP_STATUS_PATH_SYNTAX);
    }
    let name_len = usize::from(*path.get(1).ok_or(CIP_STATUS_PATH_SYNTAX)?);
    if name_len == 0 || name_len > MAX_TAG_BYTES {
        return Err(CIP_STATUS_PATH_SYNTAX);
    }
    if path.len() != 2 + name_len + name_len % 2 {
        return Err(CIP_STATUS_PATH_SYNTAX);
    }
    if name_len % 2 == 1 && path.get(2 + name_len).copied() != Some(0) {
        return Err(CIP_STATUS_PATH_SYNTAX);
    }
    let name = std::str::from_utf8(&path[2..2 + name_len]).map_err(|_| CIP_STATUS_PATH_SYNTAX)?;
    Ok((name, &request[body_start..]))
}

fn resolve_tag(sim: &Simulation, name: &str) -> Result<Address, u8> {
    if !sim.tags.contains_key(name) {
        return Err(CIP_STATUS_UNKNOWN_TAG);
    }
    match sim.variable(name) {
        Ok(Variable::Address(address)) => Ok(address),
        _ => Err(CIP_STATUS_UNKNOWN_TAG),
    }
}

fn encode_value(value: Value) -> Result<(u16, Vec<u8>), u8> {
    match value {
        Value::Bool(v) => Ok((CIP_TYPE_BOOL, vec![if v { 0xFF } else { 0x00 }])),
        Value::Int(v) => Ok((CIP_TYPE_INT, v.to_le_bytes().to_vec())),
        Value::DInt(v) => Ok((CIP_TYPE_DINT, v.to_le_bytes().to_vec())),
        Value::Real(v) => Ok((CIP_TYPE_REAL, v.to_le_bytes().to_vec())),
        Value::Time(ms) => {
            let ms = i32::try_from(ms).map_err(|_| CIP_STATUS_INVALID_VALUE)?;
            Ok((CIP_TYPE_TIME, ms.to_le_bytes().to_vec()))
        }
    }
}

fn cip_type(kind: DataType) -> u16 {
    match kind {
        DataType::Bool => CIP_TYPE_BOOL,
        DataType::Int => CIP_TYPE_INT,
        DataType::DInt => CIP_TYPE_DINT,
        DataType::Real => CIP_TYPE_REAL,
        DataType::Time => CIP_TYPE_TIME,
    }
}

fn decode_value(type_id: u16, data: &[u8]) -> Result<Value, u8> {
    match type_id {
        CIP_TYPE_BOOL => {
            let Some(byte) = data.first().copied() else {
                return Err(CIP_STATUS_INVALID_VALUE);
            };
            if data.len() != 1 {
                return Err(CIP_STATUS_INVALID_VALUE);
            }
            Ok(Value::Bool(byte != 0))
        }
        CIP_TYPE_INT => {
            let bytes: [u8; 2] = data.try_into().map_err(|_| CIP_STATUS_INVALID_VALUE)?;
            Ok(Value::Int(i16::from_le_bytes(bytes)))
        }
        CIP_TYPE_DINT => {
            let bytes: [u8; 4] = data.try_into().map_err(|_| CIP_STATUS_INVALID_VALUE)?;
            Ok(Value::DInt(i32::from_le_bytes(bytes)))
        }
        CIP_TYPE_REAL => {
            let bytes: [u8; 4] = data.try_into().map_err(|_| CIP_STATUS_INVALID_VALUE)?;
            let value = f32::from_le_bytes(bytes);
            if !value.is_finite() {
                return Err(CIP_STATUS_INVALID_VALUE);
            }
            Ok(Value::Real(value))
        }
        CIP_TYPE_TIME => {
            let bytes: [u8; 4] = data.try_into().map_err(|_| CIP_STATUS_INVALID_VALUE)?;
            let ms = i32::from_le_bytes(bytes);
            if ms < 0 {
                return Err(CIP_STATUS_INVALID_VALUE);
            }
            Ok(Value::Time(
                u64::try_from(ms).map_err(|_| CIP_STATUS_INVALID_VALUE)?,
            ))
        }
        _ => Err(CIP_STATUS_INVALID_VALUE),
    }
}

fn check_writable(sim: &Simulation, address: Address) -> Result<(), u8> {
    if address.area.is_output() {
        return Err(CIP_STATUS_PRIVILEGE);
    }
    if !sim.plant.powered() {
        return Err(CIP_STATUS_STATE_CONFLICT);
    }
    if address.area.is_input()
        && sim
            .links
            .iter()
            .any(|(name, &link)| link == address && !sim.plant.controls().contains_key(name))
    {
        return Err(CIP_STATUS_PRIVILEGE);
    }
    Ok(())
}

fn handle_read(sim: &Simulation, body: &[u8], name: &str) -> Result<Vec<u8>, u8> {
    if body.len() != 2 || u16::from_le_bytes([body[0], body[1]]) != 1 {
        return Err(CIP_STATUS_INVALID_VALUE);
    }
    let address = resolve_tag(sim, name)?;
    let value = sim
        .observe(&Variable::Address(address))
        .map_err(|_| CIP_STATUS_UNKNOWN_TAG)?;
    let (type_id, data) = encode_value(value)?;
    Ok(read_reply(type_id, &data))
}

fn handle_write(
    sim: &mut Simulation,
    writable: bool,
    body: &[u8],
    name: &str,
) -> Result<Vec<u8>, u8> {
    if !writable {
        return Err(CIP_STATUS_PRIVILEGE);
    }
    let address = resolve_tag(sim, name)?;
    check_writable(sim, address)?;
    if body.len() < 4 {
        return Err(CIP_STATUS_INVALID_VALUE);
    }
    let type_id = u16::from_le_bytes([body[0], body[1]]);
    if u16::from_le_bytes([body[2], body[3]]) != 1 {
        return Err(CIP_STATUS_INVALID_VALUE);
    }
    let current = sim
        .observe(&Variable::Address(address))
        .map_err(|_| CIP_STATUS_UNKNOWN_TAG)?;
    if type_id != cip_type(current.kind()) {
        return Err(CIP_STATUS_INVALID_VALUE);
    }
    let value = decode_value(type_id, &body[4..])?;
    if address.area.is_input() {
        sim.input(address, value)
            .map_err(|_| CIP_STATUS_INVALID_VALUE)?;
    } else {
        sim.plc
            .memory
            .write(address, value)
            .map_err(|_| CIP_STATUS_INVALID_VALUE)?;
    }
    Ok(write_reply())
}

/// Handles one unconnected CIP explicit request and returns the CIP reply
/// bytes (service reply, reserved byte, general status and optional data).
pub(crate) fn handle(sim: &mut Simulation, writable: bool, request: &[u8]) -> Vec<u8> {
    let Some(&service) = request.first() else {
        return error_reply(0, CIP_STATUS_PATH_SYNTAX);
    };
    let result = match service {
        CIP_READ_TAG => request_path(request).and_then(|(name, body)| handle_read(sim, body, name)),
        CIP_WRITE_TAG => {
            request_path(request).and_then(|(name, body)| handle_write(sim, writable, body, name))
        }
        _ => Err(CIP_STATUS_SERVICE_UNSUPPORTED),
    };
    match result {
        Ok(reply) => reply,
        Err(status) => error_reply(service, status),
    }
}
