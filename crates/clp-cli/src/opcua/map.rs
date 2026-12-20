//! Deterministic OPC UA address space mapped onto the project's scalar tags.
//!
//! `Objects` (`i=85`) contains the folder `clpsim` (`ns=1;i=1`), which
//! organizes one variable per scalar tag (`ns=1;s=<NomeDaTag>`). Array and
//! UDT tags are left out. The standard `Server` variables `ServerArray`,
//! `NamespaceArray` and the status time and state can be read directly, which
//! helps generic OPC UA clients. With `--write`, tags backed by memory or
//! command inputs get `CurrentWrite`; outputs and plant sensor inputs stay
//! read-only, exactly as in the Modbus and EtherNet/IP servers.

use super::protocol::{
    APPLICATION_URI, NAMESPACE_INDEX, NAMESPACE_URI, NodeId, STATUS_BAD_ATTRIBUTE_ID_INVALID,
    STATUS_BAD_BROWSE_DIRECTION_INVALID, STATUS_BAD_DATA_ENCODING_UNSUPPORTED,
    STATUS_BAD_INDEX_RANGE_INVALID, STATUS_BAD_INTERNAL_ERROR, STATUS_BAD_INVALID_STATE,
    STATUS_BAD_NODE_ID_UNKNOWN, STATUS_BAD_NOT_WRITABLE, STATUS_BAD_OUT_OF_RANGE,
    STATUS_BAD_TYPE_MISMATCH, UA_EPOCH_1970, Variant, WriteVariant, datetime_from_ms,
};
use clp_core::{Address, DataType, ProcessImage, Value};
use clp_scenario::{Simulation, Variable};

pub(crate) const OBJECTS_FOLDER: NodeId = NodeId::TwoByte(85);
pub(crate) const CLPSIM_FOLDER: NodeId = NodeId::FourByte {
    namespace: 1,
    id: 1,
};
const FOLDER_TYPE: NodeId = NodeId::TwoByte(61);
const BASE_DATA_VARIABLE_TYPE: NodeId = NodeId::TwoByte(63);
const NULL_NODE: NodeId = NodeId::TwoByte(0);
const REF_ORGANIZES: u16 = 35;
const REF_HAS_TYPE_DEFINITION: u16 = 40;

const ATTR_VALUE: u32 = 13;
const ACCESS_READ: u8 = 1;
const ACCESS_READ_WRITE: u8 = 3;

const OBJECT_CLASS: u32 = 1;
const VARIABLE_CLASS: u32 = 2;
const OBJECT_TYPE_CLASS: u32 = 8;
const VARIABLE_TYPE_CLASS: u32 = 16;

const SERVER_ARRAY_ID: u32 = 2254;
const NAMESPACE_ARRAY_ID: u32 = 2255;
const START_TIME_ID: u32 = 2257;
const CURRENT_TIME_ID: u32 = 2258;
const STATE_ID: u32 = 2259;

/// Metadata of one scalar project tag exposed as an OPC UA variable.
#[derive(Debug, Clone)]
pub(crate) struct TagInfo {
    pub(crate) name: String,
    pub(crate) address: Address,
    pub(crate) data_type: DataType,
    /// Whether the tag accepts writes when the server runs with `--write`.
    /// Outputs and sensor inputs stay read-only even then.
    pub(crate) writable: bool,
}

/// Frozen list of scalar tags; the values themselves are read from the
/// simulation on every request.
#[derive(Debug, Clone, Default)]
pub(crate) struct AddressSpace {
    pub(crate) tags: Vec<TagInfo>,
}

fn tag_writable(sim: &Simulation, write: bool, address: Address) -> bool {
    write
        && !address.area.is_output()
        && !(address.area.is_input()
            && sim
                .links
                .iter()
                .any(|(name, &link)| link == address && !sim.plant.controls().contains_key(name)))
}

impl AddressSpace {
    pub(crate) fn build(sim: &Simulation, write: bool) -> Self {
        let symbols = clp_ladder::symbols(&sim.profile, &sim.tags, &sim.udts).unwrap_or_default();
        let mut tags = Vec::new();
        for name in sim.tags.keys() {
            if symbols.arrays.contains_key(name) || symbols.udts.contains_key(name) {
                continue;
            }
            let Ok(Variable::Address(address)) = sim.variable(name) else {
                continue;
            };
            let Ok(value) = sim.observe(&Variable::Address(address)) else {
                continue;
            };
            tags.push(TagInfo {
                name: name.clone(),
                address,
                data_type: value.kind(),
                writable: tag_writable(sim, write, address),
            });
        }
        Self { tags }
    }

    pub(crate) fn tag(&self, node: &NodeId) -> Option<&TagInfo> {
        let NodeId::String { namespace, id } = node else {
            return None;
        };
        if *namespace != NAMESPACE_INDEX {
            return None;
        }
        self.tags.iter().find(|tag| tag.name == *id)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Reference {
    pub(crate) reference_type: u16,
    pub(crate) is_forward: bool,
    pub(crate) target: NodeId,
    pub(crate) browse_namespace: u16,
    pub(crate) browse_name: String,
    pub(crate) display_name: String,
    pub(crate) node_class: u32,
    pub(crate) type_definition: NodeId,
}

enum Resolved<'a> {
    Objects,
    Folder,
    Tag(&'a TagInfo),
    ServerVariable(u32),
    TypeNode(u32),
}

fn resolved<'a>(space: &'a AddressSpace, node: &NodeId) -> Option<Resolved<'a>> {
    if *node == OBJECTS_FOLDER {
        return Some(Resolved::Objects);
    }
    if *node == CLPSIM_FOLDER {
        return Some(Resolved::Folder);
    }
    if let Some(tag) = space.tag(node) {
        return Some(Resolved::Tag(tag));
    }
    let standard = match node {
        NodeId::TwoByte(id) => u32::from(*id),
        NodeId::FourByte { namespace: 0, id } => u32::from(*id),
        NodeId::Numeric { namespace: 0, id } => *id,
        _ => return None,
    };
    match standard {
        SERVER_ARRAY_ID | NAMESPACE_ARRAY_ID | START_TIME_ID | CURRENT_TIME_ID | STATE_ID => {
            Some(Resolved::ServerVariable(standard))
        }
        61 | 63 => Some(Resolved::TypeNode(standard)),
        _ => None,
    }
}

fn allows_reference(requested: &NodeId, include_subtypes: bool, actual: u16) -> bool {
    if requested.is_null() {
        return true;
    }
    let Some(id) = requested.namespace_zero() else {
        return false;
    };
    let Ok(id) = u16::try_from(id) else {
        return false;
    };
    if id == actual {
        return true;
    }
    if !include_subtypes {
        return false;
    }
    match actual {
        REF_ORGANIZES => id == 31 || id == 33,
        REF_HAS_TYPE_DEFINITION => id == 31 || id == 32,
        _ => false,
    }
}

/// Browses one node, honoring direction, reference type (including subtypes),
/// node class mask and result deduplication rules needed by generic clients.
pub(crate) fn browse(
    space: &AddressSpace,
    node: &NodeId,
    direction: u32,
    reference_type: &NodeId,
    include_subtypes: bool,
    node_class_mask: u32,
) -> Result<Vec<Reference>, u32> {
    if direction > 2 {
        return Err(STATUS_BAD_BROWSE_DIRECTION_INVALID);
    }
    let Some(target) = resolved(space, node) else {
        return Err(STATUS_BAD_NODE_ID_UNKNOWN);
    };
    let forward = direction == 0 || direction == 2;
    let inverse = direction == 1 || direction == 2;
    let mut references = Vec::new();
    let mut add = |reference_type_id: u16,
                   is_forward: bool,
                   target: NodeId,
                   browse_namespace: u16,
                   browse_name: &str,
                   display_name: &str,
                   node_class: u32,
                   type_definition: NodeId| {
        if !allows_reference(reference_type, include_subtypes, reference_type_id) {
            return;
        }
        if node_class_mask != 0 && node_class_mask & node_class == 0 {
            return;
        }
        references.push(Reference {
            reference_type: reference_type_id,
            is_forward,
            target,
            browse_namespace,
            browse_name: browse_name.to_owned(),
            display_name: display_name.to_owned(),
            node_class,
            type_definition,
        });
    };
    match target {
        Resolved::Objects => {
            if forward {
                add(
                    REF_ORGANIZES,
                    true,
                    CLPSIM_FOLDER.clone(),
                    NAMESPACE_INDEX,
                    "clpsim",
                    "clpsim",
                    OBJECT_CLASS,
                    FOLDER_TYPE,
                );
                add(
                    REF_HAS_TYPE_DEFINITION,
                    true,
                    FOLDER_TYPE,
                    0,
                    "FolderType",
                    "FolderType",
                    OBJECT_TYPE_CLASS,
                    NULL_NODE,
                );
            }
        }
        Resolved::Folder => {
            if forward {
                for tag in &space.tags {
                    add(
                        REF_ORGANIZES,
                        true,
                        NodeId::string(NAMESPACE_INDEX, tag.name.clone()),
                        NAMESPACE_INDEX,
                        &tag.name,
                        &tag.name,
                        VARIABLE_CLASS,
                        BASE_DATA_VARIABLE_TYPE,
                    );
                }
                add(
                    REF_HAS_TYPE_DEFINITION,
                    true,
                    FOLDER_TYPE,
                    0,
                    "FolderType",
                    "FolderType",
                    OBJECT_TYPE_CLASS,
                    NULL_NODE,
                );
            }
            if inverse {
                add(
                    REF_ORGANIZES,
                    false,
                    OBJECTS_FOLDER.clone(),
                    0,
                    "Objects",
                    "Objects",
                    OBJECT_CLASS,
                    FOLDER_TYPE,
                );
            }
        }
        Resolved::Tag(_) => {
            if forward {
                add(
                    REF_HAS_TYPE_DEFINITION,
                    true,
                    BASE_DATA_VARIABLE_TYPE,
                    0,
                    "BaseDataVariableType",
                    "BaseDataVariableType",
                    VARIABLE_TYPE_CLASS,
                    NULL_NODE,
                );
            }
            if inverse {
                add(
                    REF_ORGANIZES,
                    false,
                    CLPSIM_FOLDER.clone(),
                    NAMESPACE_INDEX,
                    "clpsim",
                    "clpsim",
                    OBJECT_CLASS,
                    FOLDER_TYPE,
                );
            }
        }
        Resolved::ServerVariable(_) | Resolved::TypeNode(_) => {}
    }
    Ok(references)
}

fn variant_from_value(value: Value) -> Variant {
    match value {
        Value::Bool(value) => Variant::Boolean(value),
        Value::Int(value) => Variant::Int16(value),
        Value::DInt(value) => Variant::Int32(value),
        Value::Real(value) => Variant::Float(value),
        Value::Time(ms) => Variant::Int32(i32::try_from(ms).unwrap_or(i32::MAX)),
    }
}

fn data_type_node(data_type: DataType) -> NodeId {
    let id = match data_type {
        DataType::Bool => 1,
        DataType::Int => 4,
        DataType::DInt | DataType::Time => 6,
        DataType::Real => 10,
    };
    NodeId::numeric(0, id)
}

fn base_attribute(
    attribute_id: u32,
    node: &NodeId,
    node_class: u32,
    browse_namespace: u16,
    browse_name: &str,
    display_name: &str,
) -> Option<Variant> {
    match attribute_id {
        1 => Some(Variant::NodeId(node.clone())),
        2 => Some(Variant::Int32(
            i32::try_from(node_class).unwrap_or(i32::MAX),
        )),
        3 => Some(Variant::QualifiedName {
            namespace: browse_namespace,
            name: browse_name.to_owned(),
        }),
        4 => Some(Variant::LocalizedText(display_name.to_owned())),
        5 => Some(Variant::LocalizedText(String::new())),
        6 | 7 => Some(Variant::UInt32(0)),
        12 if node_class == OBJECT_CLASS => Some(Variant::Byte(0)),
        _ => None,
    }
}

fn variable_attribute(
    attribute_id: u32,
    value: Variant,
    data_type: NodeId,
    value_rank: i32,
    array_dimensions: Vec<i32>,
    access_level: u8,
) -> Option<Variant> {
    match attribute_id {
        13 => Some(value),
        14 => Some(Variant::NodeId(data_type)),
        15 => Some(Variant::Int32(value_rank)),
        16 => Some(Variant::Int32Array(array_dimensions)),
        17 | 18 => Some(Variant::Byte(access_level)),
        19 => Some(Variant::Double(0.0)),
        20 => Some(Variant::Boolean(false)),
        _ => None,
    }
}

/// Reads one attribute of a known node, returning an OPC UA status code on
/// failure (the caller wraps it in a per-operation `DataValue`).
pub(crate) fn read_attribute(
    sim: &Simulation,
    space: &AddressSpace,
    node: &NodeId,
    attribute_id: u32,
    index_range: &str,
    data_encoding: &str,
) -> Result<Variant, u32> {
    let Some(target) = resolved(space, node) else {
        return Err(STATUS_BAD_NODE_ID_UNKNOWN);
    };
    if !index_range.is_empty() {
        return Err(STATUS_BAD_INDEX_RANGE_INVALID);
    }
    if !data_encoding.is_empty() {
        return Err(STATUS_BAD_DATA_ENCODING_UNSUPPORTED);
    }
    match target {
        Resolved::Objects => {
            base_attribute(attribute_id, node, OBJECT_CLASS, 0, "Objects", "Objects")
                .ok_or(STATUS_BAD_ATTRIBUTE_ID_INVALID)
        }
        Resolved::Folder => base_attribute(
            attribute_id,
            node,
            OBJECT_CLASS,
            NAMESPACE_INDEX,
            "clpsim",
            "clpsim",
        )
        .ok_or(STATUS_BAD_ATTRIBUTE_ID_INVALID),
        Resolved::Tag(tag) => {
            if let Some(value) = base_attribute(
                attribute_id,
                node,
                VARIABLE_CLASS,
                NAMESPACE_INDEX,
                &tag.name,
                &tag.name,
            ) {
                return Ok(value);
            }
            let value = if attribute_id == ATTR_VALUE {
                variant_from_value(
                    sim.observe(&Variable::Address(tag.address))
                        .map_err(|_| STATUS_BAD_INTERNAL_ERROR)?,
                )
            } else {
                Variant::Boolean(false)
            };
            variable_attribute(
                attribute_id,
                value,
                data_type_node(tag.data_type),
                -1,
                Vec::new(),
                if tag.writable {
                    ACCESS_READ_WRITE
                } else {
                    ACCESS_READ
                },
            )
            .ok_or(STATUS_BAD_ATTRIBUTE_ID_INVALID)
        }
        Resolved::TypeNode(id) => {
            let (name, class) = if id == 61 {
                ("FolderType", OBJECT_TYPE_CLASS)
            } else {
                ("BaseDataVariableType", VARIABLE_TYPE_CLASS)
            };
            if let Some(value) = base_attribute(attribute_id, node, class, 0, name, name) {
                return Ok(value);
            }
            if attribute_id == 8 {
                return Ok(Variant::Boolean(false));
            }
            Err(STATUS_BAD_ATTRIBUTE_ID_INVALID)
        }
        Resolved::ServerVariable(id) => {
            let name = match id {
                SERVER_ARRAY_ID => "ServerArray",
                NAMESPACE_ARRAY_ID => "NamespaceArray",
                START_TIME_ID => "StartTime",
                CURRENT_TIME_ID => "CurrentTime",
                STATE_ID => "State",
                _ => return Err(STATUS_BAD_NODE_ID_UNKNOWN),
            };
            if let Some(value) = base_attribute(attribute_id, node, VARIABLE_CLASS, 0, name, name) {
                return Ok(value);
            }
            let (data_type, value_rank, value) = match id {
                SERVER_ARRAY_ID => (
                    12,
                    1,
                    Variant::StringArray(vec![APPLICATION_URI.to_owned()]),
                ),
                NAMESPACE_ARRAY_ID => (
                    12,
                    1,
                    Variant::StringArray(vec![
                        "http://opcfoundation.org/UA/".to_owned(),
                        NAMESPACE_URI.to_owned(),
                    ]),
                ),
                START_TIME_ID => (13, -1, Variant::DateTime(UA_EPOCH_1970)),
                CURRENT_TIME_ID => (13, -1, Variant::DateTime(datetime_from_ms(sim.now_ms))),
                STATE_ID => (6, -1, Variant::Int32(0)),
                _ => return Err(STATUS_BAD_NODE_ID_UNKNOWN),
            };
            let dimensions = if value_rank > 0 {
                vec![match &value {
                    Variant::StringArray(items) => i32::try_from(items.len()).unwrap_or(i32::MAX),
                    _ => 0,
                }]
            } else {
                Vec::new()
            };
            variable_attribute(
                attribute_id,
                value,
                NodeId::numeric(0, data_type),
                value_rank,
                dimensions,
                ACCESS_READ,
            )
            .ok_or(STATUS_BAD_ATTRIBUTE_ID_INVALID)
        }
    }
}

fn attribute_exists(target: &Resolved<'_>, attribute_id: u32) -> bool {
    match target {
        Resolved::Objects | Resolved::Folder => matches!(attribute_id, 1..=7 | 12),
        Resolved::Tag(_) | Resolved::ServerVariable(_) => matches!(attribute_id, 1..=7 | 13..=20),
        Resolved::TypeNode(_) => matches!(attribute_id, 1..=8),
    }
}

/// Validates a monitored item target: only the `Value` attribute of a scalar
/// tag in the address space can be monitored. Other known nodes (folder,
/// server variables, types) are not monitorable; unknown node ids fail with
/// `BadNodeIdUnknown`.
pub(crate) fn validate_monitored_value(
    space: &AddressSpace,
    node: &NodeId,
    attribute_id: u32,
    index_range: &str,
    data_encoding: &str,
) -> Result<(), u32> {
    let Some(target) = resolved(space, node) else {
        return Err(STATUS_BAD_NODE_ID_UNKNOWN);
    };
    if !matches!(target, Resolved::Tag(_)) || attribute_id != ATTR_VALUE {
        return Err(STATUS_BAD_ATTRIBUTE_ID_INVALID);
    }
    if !index_range.is_empty() {
        return Err(STATUS_BAD_INDEX_RANGE_INVALID);
    }
    if !data_encoding.is_empty() {
        return Err(STATUS_BAD_DATA_ENCODING_UNSUPPORTED);
    }
    Ok(())
}

/// Writes the `Value` attribute of a writable tag under the same protections
/// as the Modbus and EtherNet/IP servers: `--write` is required, outputs and
/// sensor inputs are refused, and a powered-off plant refuses every tag write
/// (including outputs and sensors, checked before `tag.writable`).
/// Per-item failures leave the rest of the request and the memory intact.
pub(crate) fn write_attribute(
    sim: &mut Simulation,
    space: &AddressSpace,
    node: &NodeId,
    attribute_id: u32,
    index_range: &str,
    value: Option<WriteVariant>,
) -> Result<(), u32> {
    let Some(target) = resolved(space, node) else {
        return Err(STATUS_BAD_NODE_ID_UNKNOWN);
    };
    if !index_range.is_empty() {
        return Err(STATUS_BAD_INDEX_RANGE_INVALID);
    }
    let tag = match target {
        Resolved::Tag(tag) if attribute_id == ATTR_VALUE => tag,
        other => {
            return Err(if attribute_exists(&other, attribute_id) {
                STATUS_BAD_NOT_WRITABLE
            } else {
                STATUS_BAD_ATTRIBUTE_ID_INVALID
            });
        }
    };
    if !sim.plant.powered() {
        return Err(STATUS_BAD_INVALID_STATE);
    }
    if !tag.writable {
        return Err(STATUS_BAD_NOT_WRITABLE);
    }
    let converted = match (tag.data_type, value) {
        (DataType::Bool, Some(WriteVariant::Boolean(value))) => Value::Bool(value),
        (DataType::Int, Some(WriteVariant::Int16(value))) => Value::Int(value),
        (DataType::DInt, Some(WriteVariant::Int32(value))) => Value::DInt(value),
        (DataType::Real, Some(WriteVariant::Float(value))) => {
            if !value.is_finite() {
                return Err(STATUS_BAD_OUT_OF_RANGE);
            }
            Value::Real(value)
        }
        (DataType::Time, Some(WriteVariant::Int32(value))) => {
            if value < 0 {
                return Err(STATUS_BAD_OUT_OF_RANGE);
            }
            Value::Time(u64::try_from(value).map_err(|_| STATUS_BAD_OUT_OF_RANGE)?)
        }
        _ => return Err(STATUS_BAD_TYPE_MISMATCH),
    };
    if tag.address.area.is_input() {
        sim.input(tag.address, converted)
            .map_err(|_| STATUS_BAD_INTERNAL_ERROR)?;
    } else {
        sim.plc
            .memory
            .write(tag.address, converted)
            .map_err(|_| STATUS_BAD_INTERNAL_ERROR)?;
    }
    Ok(())
}
