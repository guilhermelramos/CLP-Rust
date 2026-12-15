//! PLCopen TC6 2.01 LD export. Keep the LD graph and fail on non-portable operations.
use crate::{Diagram, Element, Error, Tags, compile, literal, resolve};
use clp_core::{Address, Area, DataType, Value};
use clp_profiles::{Profile, Syntax};
use std::collections::BTreeMap;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const ROW: usize = 124;
const COL: usize = 180;
type Result<T> = std::result::Result<T, Error>;

fn escape(s: &str) -> Result<String> {
    if s.chars().any(
        |c| matches!(c, '\u{0}'..='\u{8}'|'\u{b}'|'\u{c}'|'\u{e}'..='\u{1f}'|'\u{fffe}'|'\u{ffff}'),
    ) {
        return Err(Error::Export("Caractere inválido em XML".into()));
    }
    Ok(s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;"))
}

#[derive(Clone)]
struct Pin {
    id: usize,
    name: &'static str,
}

fn connections(pins: &[Pin]) -> String {
    let mut xml = String::from("<connectionPointIn>");
    for Pin { id, name } in pins {
        xml.push_str(&format!(r#"<connection refLocalId="{id}""#));
        if !name.is_empty() {
            xml.push_str(&format!(r#" formalParameter="{name}""#));
        }
        xml.push_str("/>");
    }
    xml.push_str("</connectionPointIn>");
    xml
}

struct Writer<'a> {
    profile: &'a Profile,
    tags: &'a Tags,
    body: String,
    next_id: usize,
    rung: usize,
    variables: BTreeMap<Address, String>,
    instances: BTreeMap<Address, String>,
}

struct Path {
    from: Vec<Pin>,
    x: usize,
    y: usize,
}

impl Writer<'_> {
    fn id(&mut self) -> usize {
        self.next_id += 1;
        self.next_id
    }

    fn error(&self, op: &str) -> Error {
        Error::Export(format!(
            "Rede {} · '{op}' sem tradução portátil. Use o projeto RON ou o texto .ld.",
            self.rung
        ))
    }

    fn address(&self, token: &str) -> Result<Address> {
        resolve(self.profile, self.tags, token).map_err(|_| self.error(token))
    }

    fn variable(&mut self, a: Address) -> String {
        self.variables
            .entry(a)
            .or_insert_with(|| {
                // The bank and index disambiguate aliases and case-insensitive target languages.
                let mut name = format!("Plc{:?}{}", a.area, a.index);
                if let Some((tag, _)) = self
                    .tags
                    .iter()
                    .find(|(_, text)| self.profile.address(text).ok() == Some(a))
                    && tag.is_ascii()
                {
                    name.push('_');
                    name.push_str(tag);
                }
                name
            })
            .clone()
    }

    fn operand(&mut self, token: &str) -> Result<String> {
        if let Some(v) = literal(token) {
            return Ok(match v {
                Value::Bool(b) => b.to_string().to_uppercase(),
                Value::Time(ms) => format!("T#{ms}ms"),
                Value::Int(v) => v.to_string(),
                Value::DInt(v) => format!("DINT#{v}"),
                Value::Real(v) => format!("REAL#{v}"),
            });
        }
        let a = self.address(token)?;
        let (base, field) = match a.area {
            Area::TimerQ => (Area::TimerQ, ".Q"),
            Area::TimerEt => (Area::TimerQ, ".ET"),
            Area::CounterQ => (Area::CounterQ, ".Q"),
            Area::CounterCv => (Area::CounterQ, ".CV"),
            Area::System if a.index == 1 => return Ok("TRUE".into()),
            Area::System if a.index == 2 => return Ok("FALSE".into()),
            Area::System | Area::TimerIn | Area::TimerPt | Area::CounterDown => {
                return Err(self.error(token));
            }
            area => (area, ""),
        };
        Ok(self.variable(Address::new(base, a.index)) + field)
    }

    fn interface(&self) -> Result<String> {
        let mut xml = String::from("<interface><localVars>\n");
        let mut iec = self.profile.clone();
        iec.syntax = Syntax::Iec;
        for (&a, name) in &self.variables {
            let location = if matches!(a.area, Area::Input | Area::Output) {
                format!(r#" address="{}""#, iec.format(a))
            } else {
                String::new()
            };
            let source = self.profile.format(a);
            let kind = if matches!(a.area, Area::CounterQ | Area::TimerQ) {
                let op = self
                    .instances
                    .get(&a)
                    .ok_or_else(|| Error::Export(format!("Instância sem declaração: {source}")))?;
                format!(r#"<derived name="{op}"/>"#)
            } else {
                let ty = match a.area.kind() {
                    DataType::Bool => "BOOL",
                    DataType::Int => "INT",
                    DataType::DInt => "DINT",
                    DataType::Real => "REAL",
                    DataType::Time => "TIME",
                };
                format!("<{ty}/>")
            };
            xml.push_str(&format!(r#"<variable name="{name}"{location}><type>{kind}</type><documentation><xhtml:p>{source}</xhtml:p></documentation></variable>
"#));
        }
        xml.push_str("</localVars></interface>");
        Ok(xml)
    }

    fn series(&mut self, elements: &[Element], mut path: Path) -> Result<(Path, usize)> {
        let mut bottom = path.y + ROW;
        for element in elements {
            match element {
                Element::Parallel(branches) => {
                    let (mut y, mut x) = (path.y, path.x);
                    let mut ends = vec![];
                    for branch in branches {
                        let start = Path {
                            from: path.from.clone(),
                            x: path.x,
                            y,
                        };
                        let (end, next) = self.series(branch, start)?;
                        y = next;
                        x = x.max(end.x);
                        ends.extend(end.from);
                    }
                    bottom = bottom.max(y);
                    path.x = x;
                    path.from = ends;
                }
                Element::Block { op, args } => {
                    let pin = self.block(op, args, &mut path)?;
                    path.from = vec![pin];
                    path.x += COL;
                }
            }
        }
        Ok((path, bottom))
    }

    fn block(&mut self, op: &str, args: &[String], path: &mut Path) -> Result<Pin> {
        let Some(first) = args.first() else {
            return Err(self.error(op));
        };
        let id = self.id();
        let (x, y) = (path.x, path.y);
        let position = format!(r#"<position x="{x}" y="{y}"/>"#);
        let input = connections(&path.from);
        let modifiers = match op {
            "NO" => Some(("contact", "")),
            "NC" => Some(("contact", r#" negated="true""#)),
            "P" => Some(("contact", r#" edge="rising""#)),
            "N" => Some(("contact", r#" edge="falling""#)),
            "COIL" => Some(("coil", "")),
            "NOT_COIL" => Some(("coil", r#" negated="true""#)),
            "SET" => Some(("coil", r#" storage="set""#)),
            "RESET" => Some(("coil", r#" storage="reset""#)),
            _ => None,
        };
        if let Some((node, attrs)) = modifiers {
            let operand = self.operand(first)?;
            self.body.push_str(&format!(r#"<{node} localId="{id}" width="72" height="32"{attrs}>{position}{input}<connectionPointOut/><variable>{operand}</variable></{node}>
"#));
            return Ok(Pin { id, name: "" });
        }

        let mut instance = String::new();
        let mut sink = None;
        let (power, inputs, outputs, result) = match op {
            "TON" | "TOF" | "TP" | "CTU" | "CTD" => {
                let address = self.address(first)?;
                let name = self.variable(address);
                self.instances.insert(address, op.to_string());
                instance = format!(r#" instanceName="{name}""#);
                let pv = self.operand(&args[1])?;
                if op == "CTU" || op == "CTD" {
                    let (edge, reset) = if op == "CTU" {
                        ("CU", "R")
                    } else {
                        ("CD", "LD")
                    };
                    let bit = self.operand(args.get(2).map_or("FALSE", String::as_str))?;
                    (edge, vec![(reset, bit), ("PV", pv)], vec!["Q", "CV"], "Q")
                } else if args.len() == 2 {
                    ("IN", vec![("PT", pv)], vec!["Q", "ET"], "Q")
                } else {
                    return Err(self.error("timer com reset adicional"));
                }
            }
            "EQ" | "NE" | "GT" | "GE" | "LT" | "LE" => (
                "EN",
                vec![
                    ("IN1", self.operand(first)?),
                    ("IN2", self.operand(&args[1])?),
                ],
                vec!["ENO", "OUT"],
                "OUT",
            ),
            "MOVE" | "ADD" | "SUB" | "MUL" | "DIV" | "MOD" | "ABS" => {
                let (dest, sources) = args.split_last().ok_or_else(|| self.error(op))?;
                sink = Some(self.operand(dest)?);
                let data = match sources {
                    [a] => vec![("IN", self.operand(a)?)],
                    [a, b] => vec![("IN1", self.operand(a)?), ("IN2", self.operand(b)?)],
                    _ => return Err(self.error(op)),
                };
                ("EN", data, vec!["ENO", "OUT"], "ENO")
            }
            "LIMIT" | "SEL" | "MIN" | "MAX" | "SQRT" | "EXPT" | "TRUNC" | "CONV" | "ROUND" => {
                const NUMBERED: [&str; 8] =
                    ["IN1", "IN2", "IN3", "IN4", "IN5", "IN6", "IN7", "IN8"];
                let (dest, sources) = args.split_last().ok_or_else(|| self.error(op))?;
                sink = Some(self.operand(dest)?);
                let names: &[&'static str] = match op {
                    "LIMIT" => &["MN", "IN", "MX"],
                    "SEL" => &["G", "IN0", "IN1"],
                    "SQRT" | "TRUNC" | "CONV" | "ROUND" => &["IN"],
                    _ => &NUMBERED[..sources.len().min(NUMBERED.len())],
                };
                if names.len() != sources.len() {
                    return Err(self.error(op));
                }
                let mut data = Vec::new();
                for (&name, source) in names.iter().zip(sources) {
                    data.push((name, self.operand(source)?));
                }
                ("EN", data, vec!["ENO", "OUT"], "ENO")
            }
            _ => return Err(self.error(op)),
        };
        self.body.push_str(&format!(r#"<block localId="{id}" typeName="{op}"{instance} width="124" height="96">{position}<inputVariables><variable formalParameter="{power}">{input}</variable>"#));
        for (name, expr) in inputs {
            self.body.push_str(&format!(r#"<variable formalParameter="{name}"><connectionPointIn><expression>{expr}</expression></connectionPointIn></variable>"#));
        }
        self.body
            .push_str("</inputVariables><inOutVariables/><outputVariables>");
        for name in outputs {
            self.body.push_str(&format!(
                r#"<variable formalParameter="{name}"><connectionPointOut/></variable>"#
            ));
        }
        self.body.push_str("</outputVariables></block>\n");
        if let Some(dest) = sink {
            path.x += COL;
            let target = self.id();
            let wire = connections(&[Pin { id, name: "OUT" }]);
            self.body.push_str(&format!(r#"<outVariable localId="{target}" width="150" height="32"><position x="{}" y="{}"/>{wire}<expression>{dest}</expression></outVariable>
"#, path.x, y + 48));
        }
        Ok(Pin { id, name: result })
    }
}

/// Export a single LD POU. Validate before emitting anything to the destination.
pub fn export_xml(diagram: &Diagram, profile: &Profile, tags: &Tags) -> Result<String> {
    compile(diagram, profile, tags)?;
    let mut writer = Writer {
        profile,
        tags,
        body: String::new(),
        next_id: 0,
        rung: 0,
        variables: BTreeMap::new(),
        instances: BTreeMap::new(),
    };
    let mut y = 24;
    for (index, rung) in diagram.rungs.iter().enumerate() {
        writer.rung = index + 1;
        if !rung.comment.is_empty() {
            let id = writer.id();
            let comment = escape(&rung.comment)?;
            writer.body.push_str(&format!(r#"<comment localId="{id}" width="780" height="36"><position x="36" y="{y}"/><content><xhtml:p>{comment}</xhtml:p></content></comment>
"#));
            y += 48;
        }
        if rung.elements.is_empty() {
            continue;
        }
        let left = writer.id();
        writer.body.push_str(&format!(r#"<leftPowerRail localId="{left}" height="72" width="4"><position x="24" y="{y}"/><connectionPointOut formalParameter="L"/></leftPowerRail>
"#));
        let start = Path {
            from: vec![Pin {
                id: left,
                name: "L",
            }],
            x: 92,
            y,
        };
        let (end, bottom) = writer.series(&rung.elements, start)?;
        let right = writer.id();
        let wire = connections(&end.from);
        writer.body.push_str(&format!(r#"<rightPowerRail localId="{right}" height="72" width="4"><position x="{}" y="{y}"/>{wire}</rightPowerRail>
"#,end.x));
        y = bottom + 12;
    }
    let vars = writer.interface()?;
    let body = writer.body;
    let version = env!("CARGO_PKG_VERSION");
    let now = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|e| Error::Export(e.to_string()))?;
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<project xmlns="http://www.plcopen.org/xml/tc6_0201" xmlns:xhtml="http://www.w3.org/1999/xhtml">
<fileHeader companyName="clpsim" productName="clpsim" productVersion="{version}" creationDateTime="{now}"/>
<contentHeader name="clpsim"><coordinateInfo>
<fbd><scaling x="1" y="1"/></fbd><ld><scaling x="1" y="1"/></ld><sfc><scaling x="1" y="1"/></sfc>
</coordinateInfo></contentHeader>
<types><dataTypes/><pous><pou name="Main" pouType="program">
{vars}
<body><LD>
{body}</LD></body></pou></pous></types>
<instances><configurations/></instances>
</project>
"#
    ))
}
