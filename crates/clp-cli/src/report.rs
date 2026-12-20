//! Printable project report in Markdown and CSV.
//!
//! The report is read-only and derives everything from the loaded [`Project`]:
//! header, tag table (including array/UDT members), I/O map, rack and channel
//! parameters, alarms, recipes and the cross reference of Ladder rungs.

use anyhow::Result;
use clp_cli::ReportFormat;
use clp_core::{Address, Area, DataType};
use clp_ladder::{Access, compile_with_udts, resolve_typed, symbols};
use clp_plant::Direction;
use clp_profiles::Profile;
use clp_scenario::{HardwareMap, ModuleKind, Project, TagMeta};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn render(project: &Project, format: ReportFormat) -> Result<String> {
    let report = Report::collect(project)?;
    Ok(match format {
        ReportFormat::Md => report.to_markdown(),
        ReportFormat::Csv => report.to_csv(),
    })
}

struct Report {
    name: String,
    description: String,
    profile: String,
    plant: String,
    plant_label: String,
    limit_di: usize,
    limit_do: usize,
    limit_ai: usize,
    limit_ao: usize,
    tags: Vec<TagRow>,
    members: Vec<TagRow>,
    ports: Vec<PortRow>,
    hardware: Option<HardwareReport>,
    alarms: Vec<AlarmRow>,
    recipes: Vec<RecipeRow>,
    recipe_parameters: Vec<RecipeParameterRow>,
    xref: Vec<XrefRow>,
}

struct TagRow {
    name: String,
    kind: String,
    address: String,
    initial: String,
    comment: String,
}

struct PortRow {
    port: String,
    kind: &'static str,
    address: String,
    tag: String,
    slot: String,
    channel: String,
}

struct HardwareReport {
    rack: String,
    modules: usize,
    total_ma: u16,
    limit_ma: u16,
    capacity_di: usize,
    capacity_do: usize,
    capacity_ai: usize,
    capacity_ao: usize,
    slots: Vec<HardwareSlotRow>,
    channels: Vec<HardwareChannelRow>,
}

struct HardwareSlotRow {
    slot: u8,
    model: String,
    name: String,
    kind: &'static str,
    points: u8,
    addresses: String,
    backplane_ma: u16,
}

struct HardwareChannelRow {
    slot: u8,
    channel: u8,
    model: String,
    address: String,
    parameters: String,
    tag: String,
    port: String,
}

struct AlarmRow {
    name: String,
    priority: String,
    priority_label: String,
    tag: String,
    address: String,
    message: String,
}

struct RecipeRow {
    name: String,
    plant: String,
    description: String,
}

struct RecipeParameterRow {
    recipe: String,
    plant: String,
    tag: String,
    value: String,
}

struct XrefRow {
    tag: String,
    address: String,
    reads: Vec<usize>,
    writes: Vec<usize>,
}

impl Report {
    fn collect(project: &Project) -> Result<Self> {
        let scenario = project.scenario()?;
        let profile = &project.profile;
        let plant = scenario.plant.clone();
        let plant_label = plant_label(&plant);
        let symbol_table = symbols(profile, &project.tags, &project.udts)?;

        let mut tags = Vec::with_capacity(project.tags.len());
        let mut members = Vec::new();
        let mut symbol_refs: Vec<(String, Address)> = Vec::new();
        let mut address_tags: BTreeMap<Address, Vec<String>> = BTreeMap::new();

        for (name, token) in &project.tags {
            let meta = project.tag_meta.get(name);
            if let Some(decl) = symbol_table.arrays.get(name) {
                let kind = format!(
                    "ARRAY[{}..{}] OF {}",
                    decl.low,
                    decl.high,
                    data_type_label(decl.element)
                );
                let address = array_range(profile, decl);
                tags.push(tag_row(name, kind, address, meta));
                for (index, address) in decl.indices().zip(decl.addresses()) {
                    let member = format!("{name}[{index}]");
                    let member_meta = project.tag_meta.get(&member);
                    members.push(tag_row(
                        &member,
                        data_type_label(decl.element).to_owned(),
                        profile.format(address),
                        member_meta,
                    ));
                    record_symbol(&mut symbol_refs, &mut address_tags, member, address);
                }
            } else if let Some(decl) = symbol_table.udts.get(name) {
                let kind = format!("UDT {}", decl.type_name);
                let address = decl
                    .fields
                    .values()
                    .map(|address| profile.format(*address))
                    .collect::<Vec<_>>()
                    .join(", ");
                tags.push(tag_row(name, kind, address, meta));
                for (field, address) in &decl.fields {
                    let member = format!("{name}.{field}");
                    let member_meta = project.tag_meta.get(&member);
                    members.push(tag_row(
                        &member,
                        address_type_label(*address).to_owned(),
                        profile.format(*address),
                        member_meta,
                    ));
                    record_symbol(&mut symbol_refs, &mut address_tags, member, *address);
                }
            } else {
                let address = resolve_typed(profile, &project.tags, &project.udts, token)?;
                tags.push(tag_row(
                    name,
                    address_type_label(address).to_owned(),
                    profile.format(address),
                    meta,
                ));
                record_symbol(&mut symbol_refs, &mut address_tags, name.clone(), address);
            }
        }

        let hardware_map = match &project.hardware {
            Some(_) => Some(project.hardware_map()?),
            None => None,
        };
        let mut address_hardware: BTreeMap<Address, (u8, u8)> = BTreeMap::new();
        if let Some(map) = &hardware_map {
            for slot in &map.slots {
                for channel in &slot.channels {
                    address_hardware.insert(channel.address, (slot.slot, channel.channel));
                }
            }
        }

        let engine = project.engine()?;
        let mut ports = Vec::with_capacity(engine.ports().len());
        let mut address_ports: BTreeMap<Address, Vec<String>> = BTreeMap::new();
        for port in engine.ports() {
            let token = project.wiring.get(port.name);
            let address = token
                .and_then(|token| resolve_typed(profile, &project.tags, &project.udts, token).ok());
            if let Some(address) = address {
                address_ports
                    .entry(address)
                    .or_default()
                    .push(port.name.to_owned());
            }
            let (slot, channel) = address
                .and_then(|address| address_hardware.get(&address))
                .map(|(slot, channel)| (slot.to_string(), channel.to_string()))
                .unwrap_or_default();
            ports.push(PortRow {
                port: port.name.to_owned(),
                kind: port_kind_label(port.direction, port.is_analog()),
                address: match (address, token) {
                    (Some(address), _) => profile.format(address),
                    (None, Some(token)) => token.clone(),
                    (None, None) => String::new(),
                },
                tag: address
                    .and_then(|address| address_tags.get(&address))
                    .map(|names| names.join(", "))
                    .unwrap_or_default(),
                slot,
                channel,
            });
        }

        let hardware = hardware_map
            .as_ref()
            .map(|map| hardware_report(map, &address_tags, &address_ports));

        let alarms = project
            .alarms
            .iter()
            .map(|alarm| {
                let address =
                    resolve_typed(profile, &project.tags, &project.udts, alarm.tag.trim())
                        .map(|address| profile.format(address))
                        .unwrap_or_default();
                AlarmRow {
                    name: alarm.name.clone(),
                    priority: alarm.priority.as_str().to_owned(),
                    priority_label: alarm.priority.label().to_owned(),
                    tag: alarm.tag.clone(),
                    address,
                    message: alarm.message.clone(),
                }
            })
            .collect();

        let mut recipes = Vec::with_capacity(project.recipes.len());
        let mut recipe_parameters = Vec::new();
        for recipe in &project.recipes {
            recipes.push(RecipeRow {
                name: recipe.name.clone(),
                plant: recipe.plant.clone(),
                description: recipe.description.clone(),
            });
            for (tag, value) in &recipe.parameters {
                recipe_parameters.push(RecipeParameterRow {
                    recipe: recipe.name.clone(),
                    plant: recipe.plant.clone(),
                    tag: tag.clone(),
                    value: value.clone(),
                });
            }
        }

        let compiled = compile_with_udts(&project.program, profile, &project.tags, &project.udts)?;
        let references = &compiled.references;
        let mut xref = Vec::new();
        let mut seen = BTreeSet::new();
        for (name, address) in &symbol_refs {
            seen.insert(*address);
            xref.push(XrefRow {
                tag: name.clone(),
                address: profile.format(*address),
                reads: rungs(&references.rungs(*address, Access::Read)),
                writes: rungs(&references.rungs(*address, Access::Write)),
            });
        }
        for (address, uses) in references.iter() {
            if seen.contains(&address) {
                continue;
            }
            let mut reads = Vec::new();
            let mut writes = Vec::new();
            for reference in uses {
                let rung = reference.rung + 1;
                match reference.access {
                    Access::Read => reads.push(rung),
                    Access::Write => writes.push(rung),
                }
            }
            reads.sort_unstable();
            reads.dedup();
            writes.sort_unstable();
            writes.dedup();
            xref.push(XrefRow {
                tag: compiled
                    .internal_instances
                    .label(address)
                    .unwrap_or_default(),
                address: profile.format(address),
                reads,
                writes,
            });
        }

        Ok(Self {
            name: scenario.name.clone(),
            description: scenario.description.clone(),
            profile: project.profile.name.clone(),
            plant,
            plant_label,
            limit_di: profile.memory.inputs,
            limit_do: profile.memory.outputs,
            limit_ai: profile.memory.analog_inputs,
            limit_ao: profile.memory.analog_outputs,
            tags,
            members,
            ports,
            hardware,
            alarms,
            recipes,
            recipe_parameters,
            xref,
        })
    }

    fn to_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("# Relatório do projeto: {}\n\n", self.name));
        if !self.description.trim().is_empty() {
            out.push_str(&format!(
                "- **Descrição:** {}\n",
                one_line(&self.description)
            ));
        }
        out.push_str(&format!("- **Perfil:** {}\n", self.profile));
        out.push_str(&format!(
            "- **Planta ativa:** {} ({})\n",
            self.plant, self.plant_label
        ));
        let hardware_summary = match &self.hardware {
            Some(hardware) => hardware.rack.as_str(),
            None => "sem rack configurado",
        };
        out.push_str(&format!(
            "- **Tags:** {} · **E/S:** {} · **Alarmes:** {} · **Receitas:** {} · **Hardware:** {}\n",
            self.tags.len(),
            self.ports.len(),
            self.alarms.len(),
            self.recipes.len(),
            hardware_summary
        ));

        out.push_str("\n## Tags\n\n");
        if self.tags.is_empty() {
            out.push_str("Nenhuma tag definida no projeto.\n");
        } else {
            markdown_table(
                &mut out,
                &["Nome", "Tipo", "Endereço", "Inicial", "Comentário"],
                self.tags.iter().map(|tag| {
                    vec![
                        tag.name.clone(),
                        tag.kind.clone(),
                        tag.address.clone(),
                        tag.initial.clone(),
                        tag.comment.clone(),
                    ]
                }),
            );
        }

        if !self.members.is_empty() {
            out.push_str("\n## Membros de arrays e UDTs\n\n");
            markdown_table(
                &mut out,
                &["Tag", "Tipo", "Endereço", "Inicial", "Comentário"],
                self.members.iter().map(|tag| {
                    vec![
                        tag.name.clone(),
                        tag.kind.clone(),
                        tag.address.clone(),
                        tag.initial.clone(),
                        tag.comment.clone(),
                    ]
                }),
            );
        }

        out.push_str("\n## Mapa de E/S\n\n");
        if self.ports.is_empty() {
            out.push_str("A planta ativa não tem portas de E/S.\n");
        } else {
            markdown_table(
                &mut out,
                &["Porta", "Tipo", "Endereço", "Tag", "Slot", "Canal"],
                self.ports.iter().map(|port| {
                    vec![
                        port.port.clone(),
                        port.kind.to_owned(),
                        port.address.clone(),
                        port.tag.clone(),
                        port.slot.clone(),
                        port.channel.clone(),
                    ]
                }),
            );
        }

        out.push_str("\n## Hardware\n\n");
        if let Some(hardware) = &self.hardware {
            out.push_str(&format!("- **Rack:** {}\n", hardware.rack));
            out.push_str(&format!(
                "- **Módulos:** {} · **Consumo:** {}/{} mA\n",
                hardware.modules, hardware.total_ma, hardware.limit_ma
            ));
            out.push_str(&format!(
                "- **Capacidade instalada:** {} DI · {} DO · {} AI · {} AO\n",
                hardware.capacity_di,
                hardware.capacity_do,
                hardware.capacity_ai,
                hardware.capacity_ao
            ));
            out.push_str("\n| Slot | Modelo | Descrição | Tipo | Pontos | Endereços | Consumo |\n");
            out.push_str("| --- | --- | --- | --- | --- | --- | --- |\n");
            for slot in &hardware.slots {
                out.push_str(&format!(
                    "| {} | {} | {} | {} | {} | {} | {} mA |\n",
                    cell(slot.slot.to_string()),
                    cell(slot.model.clone()),
                    cell(slot.name.clone()),
                    slot.kind,
                    slot.points,
                    cell(slot.addresses.clone()),
                    slot.backplane_ma
                ));
            }
            out.push_str("\n### Canais\n\n");
            markdown_table(
                &mut out,
                &["Slot", "Canal", "Endereço", "Parâmetros", "Tag", "Porta"],
                hardware.channels.iter().map(|channel| {
                    vec![
                        channel.slot.to_string(),
                        channel.channel.to_string(),
                        channel.address.clone(),
                        channel.parameters.clone(),
                        channel.tag.clone(),
                        channel.port.clone(),
                    ]
                }),
            );
        } else {
            out.push_str(&format!(
                "Sem rack configurado. O perfil {} usa os limites totais: {} DI · {} DO · {} AI · {} AO.\n",
                self.profile, self.limit_di, self.limit_do, self.limit_ai, self.limit_ao
            ));
        }

        if !self.alarms.is_empty() {
            out.push_str("\n## Alarmes\n\n");
            markdown_table(
                &mut out,
                &["Nome", "Prioridade", "Tag", "Endereço", "Mensagem"],
                self.alarms.iter().map(|alarm| {
                    vec![
                        alarm.name.clone(),
                        alarm.priority_label.clone(),
                        alarm.tag.clone(),
                        alarm.address.clone(),
                        alarm.message.clone(),
                    ]
                }),
            );
        }

        if !self.recipes.is_empty() {
            out.push_str("\n## Receitas\n");
            for recipe in &self.recipes {
                out.push_str(&format!(
                    "\n### {} ({})\n",
                    one_line(&recipe.name),
                    recipe.plant
                ));
                if !recipe.description.trim().is_empty() {
                    out.push_str(&format!("\n{}\n", one_line(&recipe.description)));
                }
                let parameters = self
                    .recipe_parameters
                    .iter()
                    .filter(|parameter| {
                        parameter.recipe == recipe.name && parameter.plant == recipe.plant
                    })
                    .collect::<Vec<_>>();
                if parameters.is_empty() {
                    out.push_str("\nSem parâmetros.\n");
                } else {
                    out.push('\n');
                    markdown_table(
                        &mut out,
                        &["Tag", "Valor"],
                        parameters
                            .iter()
                            .map(|parameter| vec![parameter.tag.clone(), parameter.value.clone()]),
                    );
                }
            }
        }

        out.push_str("\n## Referência cruzada\n\n");
        if self.xref.is_empty() {
            out.push_str("Nenhum endereço usado pelo programa.\n");
        } else {
            out.push_str("Degraus numerados a partir de 1, como no Ladder.\n\n");
            markdown_table(
                &mut out,
                &["Tag", "Endereço", "Leituras", "Escritas"],
                self.xref.iter().map(|row| {
                    vec![
                        row.tag.clone(),
                        row.address.clone(),
                        row.reads
                            .iter()
                            .map(usize::to_string)
                            .collect::<Vec<_>>()
                            .join(", "),
                        row.writes
                            .iter()
                            .map(usize::to_string)
                            .collect::<Vec<_>>()
                            .join(", "),
                    ]
                }),
            );
        }

        out
    }

    fn to_csv(&self) -> String {
        let mut out = String::new();
        csv_section(
            &mut out,
            "projeto",
            &["campo", "valor"],
            [
                vec!["nome".into(), self.name.clone()],
                vec!["descricao".into(), self.description.clone()],
                vec!["perfil".into(), self.profile.clone()],
                vec!["planta".into(), self.plant.clone()],
                vec!["planta_nome".into(), self.plant_label.clone()],
            ],
        );
        csv_section(
            &mut out,
            "tags",
            &["nome", "tipo", "endereco", "inicial", "comentario"],
            self.tags.iter().map(|tag| {
                vec![
                    tag.name.clone(),
                    tag.kind.clone(),
                    tag.address.clone(),
                    tag.initial.clone(),
                    tag.comment.clone(),
                ]
            }),
        );
        if !self.members.is_empty() {
            csv_section(
                &mut out,
                "membros",
                &["tag", "tipo", "endereco", "inicial", "comentario"],
                self.members.iter().map(|tag| {
                    vec![
                        tag.name.clone(),
                        tag.kind.clone(),
                        tag.address.clone(),
                        tag.initial.clone(),
                        tag.comment.clone(),
                    ]
                }),
            );
        }
        csv_section(
            &mut out,
            "es",
            &["porta", "tipo", "endereco", "tag", "slot", "canal"],
            self.ports.iter().map(|port| {
                vec![
                    port.port.clone(),
                    port.kind.to_owned(),
                    port.address.clone(),
                    port.tag.clone(),
                    port.slot.clone(),
                    port.channel.clone(),
                ]
            }),
        );
        if let Some(hardware) = &self.hardware {
            csv_section(
                &mut out,
                "hardware",
                &["campo", "valor"],
                [
                    vec!["rack".into(), hardware.rack.clone()],
                    vec!["modulos".into(), hardware.modules.to_string()],
                    vec!["consumo_ma".into(), hardware.total_ma.to_string()],
                    vec!["limite_ma".into(), hardware.limit_ma.to_string()],
                    vec!["capacidade_di".into(), hardware.capacity_di.to_string()],
                    vec!["capacidade_do".into(), hardware.capacity_do.to_string()],
                    vec!["capacidade_ai".into(), hardware.capacity_ai.to_string()],
                    vec!["capacidade_ao".into(), hardware.capacity_ao.to_string()],
                ],
            );
            csv_section(
                &mut out,
                "hardware_slots",
                &[
                    "slot",
                    "modelo",
                    "nome",
                    "tipo",
                    "pontos",
                    "enderecos",
                    "consumo_ma",
                ],
                hardware.slots.iter().map(|slot| {
                    vec![
                        slot.slot.to_string(),
                        slot.model.clone(),
                        slot.name.clone(),
                        slot.kind.to_owned(),
                        slot.points.to_string(),
                        slot.addresses.clone(),
                        slot.backplane_ma.to_string(),
                    ]
                }),
            );
            csv_section(
                &mut out,
                "hardware_canais",
                &[
                    "slot",
                    "canal",
                    "modelo",
                    "endereco",
                    "parametros",
                    "tag",
                    "porta",
                ],
                hardware.channels.iter().map(|channel| {
                    vec![
                        channel.slot.to_string(),
                        channel.channel.to_string(),
                        channel.model.clone(),
                        channel.address.clone(),
                        channel.parameters.clone(),
                        channel.tag.clone(),
                        channel.port.clone(),
                    ]
                }),
            );
        }
        if !self.alarms.is_empty() {
            csv_section(
                &mut out,
                "alarmes",
                &["nome", "prioridade", "tag", "endereco", "mensagem"],
                self.alarms.iter().map(|alarm| {
                    vec![
                        alarm.name.clone(),
                        alarm.priority.clone(),
                        alarm.tag.clone(),
                        alarm.address.clone(),
                        alarm.message.clone(),
                    ]
                }),
            );
        }
        if !self.recipes.is_empty() {
            csv_section(
                &mut out,
                "receitas",
                &["nome", "planta", "descricao"],
                self.recipes.iter().map(|recipe| {
                    vec![
                        recipe.name.clone(),
                        recipe.plant.clone(),
                        recipe.description.clone(),
                    ]
                }),
            );
            if !self.recipe_parameters.is_empty() {
                csv_section(
                    &mut out,
                    "receita_parametros",
                    &["receita", "planta", "tag", "valor"],
                    self.recipe_parameters.iter().map(|parameter| {
                        vec![
                            parameter.recipe.clone(),
                            parameter.plant.clone(),
                            parameter.tag.clone(),
                            parameter.value.clone(),
                        ]
                    }),
                );
            }
        }
        csv_section(
            &mut out,
            "referencia_cruzada",
            &["tag", "endereco", "leituras", "escritas"],
            self.xref.iter().map(|row| {
                vec![
                    row.tag.clone(),
                    row.address.clone(),
                    row.reads
                        .iter()
                        .map(usize::to_string)
                        .collect::<Vec<_>>()
                        .join(";"),
                    row.writes
                        .iter()
                        .map(usize::to_string)
                        .collect::<Vec<_>>()
                        .join(";"),
                ]
            }),
        );
        out
    }
}

fn hardware_report(
    map: &HardwareMap,
    address_tags: &BTreeMap<Address, Vec<String>>,
    address_ports: &BTreeMap<Address, Vec<String>>,
) -> HardwareReport {
    let rack = if map.rack.is_empty() {
        "Rack padrão".to_owned()
    } else {
        map.rack.clone()
    };
    let slots = map
        .slots
        .iter()
        .map(|slot| {
            let first = slot
                .channels
                .first()
                .map_or(String::new(), |channel| channel.token.clone());
            let last = slot
                .channels
                .last()
                .map_or(String::new(), |channel| channel.token.clone());
            let addresses = if first.is_empty() {
                String::new()
            } else if first == last {
                first
            } else {
                format!("{first}..{last}")
            };
            HardwareSlotRow {
                slot: slot.slot,
                model: slot.model.clone(),
                name: slot.name.to_owned(),
                kind: module_kind_label(slot.kind),
                points: slot.points,
                addresses,
                backplane_ma: slot.backplane_ma,
            }
        })
        .collect();
    let channels = map
        .slots
        .iter()
        .flat_map(|slot| {
            slot.channels.iter().map(move |channel| {
                let mut parameters = Vec::new();
                if let Some(filter_ms) = channel.filter_ms {
                    parameters.push(format!("filtro {filter_ms} ms"));
                }
                if let Some(range) = channel.range {
                    parameters.push(format!("faixa {}", range.label()));
                }
                HardwareChannelRow {
                    slot: slot.slot,
                    channel: channel.channel,
                    model: slot.model.clone(),
                    address: channel.token.clone(),
                    parameters: parameters.join("; "),
                    tag: address_tags
                        .get(&channel.address)
                        .map(|names| names.join(", "))
                        .unwrap_or_default(),
                    port: address_ports
                        .get(&channel.address)
                        .map(|names| names.join(", "))
                        .unwrap_or_default(),
                }
            })
        })
        .collect();
    HardwareReport {
        rack,
        modules: map.slots.len(),
        total_ma: map.total_ma,
        limit_ma: clp_scenario::HARDWARE_BACKPLANE_MA,
        capacity_di: map.capacity(Area::Input),
        capacity_do: map.capacity(Area::Output),
        capacity_ai: map.capacity(Area::AnalogInput),
        capacity_ao: map.capacity(Area::AnalogOutput),
        slots,
        channels,
    }
}

fn tag_row(name: &str, kind: String, address: String, meta: Option<&TagMeta>) -> TagRow {
    TagRow {
        name: name.to_owned(),
        kind,
        address,
        initial: meta
            .and_then(|meta| meta.initial.clone())
            .unwrap_or_default(),
        comment: meta.map(|meta| meta.comment.clone()).unwrap_or_default(),
    }
}

fn record_symbol(
    symbols: &mut Vec<(String, Address)>,
    address_tags: &mut BTreeMap<Address, Vec<String>>,
    name: String,
    address: Address,
) {
    address_tags.entry(address).or_default().push(name.clone());
    symbols.push((name, address));
}

fn rungs(rungs: &[usize]) -> Vec<usize> {
    rungs.iter().map(|rung| rung + 1).collect()
}

fn array_range(profile: &Profile, decl: &clp_ladder::ArrayDecl) -> String {
    let mut addresses = decl.addresses();
    let Some(first) = addresses.next() else {
        return String::new();
    };
    let first = profile.format(first);
    match addresses.last() {
        Some(last) => format!("{first}..{}", profile.format(last)),
        None => first,
    }
}

fn plant_label(id: &str) -> String {
    if id == clp_plant::FREE {
        return "Painel de E/S livre".into();
    }
    clp_plant::PLANTS
        .iter()
        .find(|(plant, _)| *plant == id)
        .map_or_else(|| id.to_owned(), |(_, label)| (*label).to_owned())
}

fn data_type_label(kind: DataType) -> &'static str {
    match kind {
        DataType::Bool => "BOOL",
        DataType::Int => "INT",
        DataType::DInt => "DINT",
        DataType::Real => "REAL",
        DataType::Time => "TIME",
    }
}

fn address_type_label(address: Address) -> &'static str {
    match address.area {
        Area::TimerQ => "TIMER",
        Area::CounterQ => "CONT.",
        Area::Input
        | Area::Output
        | Area::Marker
        | Area::TimerIn
        | Area::CounterDown
        | Area::System => "BOOL",
        Area::Word | Area::CounterCv => "INT",
        Area::DWord => "DINT",
        Area::Real | Area::AnalogInput | Area::AnalogOutput => "REAL",
        Area::Time | Area::TimerPt | Area::TimerEt => "TIME",
    }
}

fn port_kind_label(direction: Direction, analog: bool) -> &'static str {
    match (direction, analog) {
        (Direction::Actuator, false) => "DO",
        (Direction::Actuator, true) => "AO",
        (_, false) => "DI",
        (_, true) => "AI",
    }
}

fn module_kind_label(kind: ModuleKind) -> &'static str {
    match kind {
        ModuleKind::DigitalInput => "DI",
        ModuleKind::DigitalOutput => "DO",
        ModuleKind::AnalogInput => "AI",
        ModuleKind::AnalogOutput => "AO",
    }
}

fn one_line(text: &str) -> String {
    text.replace("\r\n", " ")
        .replace(['\r', '\n'], " ")
        .trim()
        .to_owned()
}

fn md_escape(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('|', "\\|")
        .replace('\n', "<br>")
}

fn cell(text: impl AsRef<str>) -> String {
    let text = md_escape(text.as_ref());
    if text.is_empty() {
        "—".to_owned()
    } else {
        text
    }
}

fn md_row<I, S>(cells: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut line = String::from("|");
    for value in cells {
        line.push(' ');
        line.push_str(value.as_ref());
        line.push_str(" |");
    }
    line.push('\n');
    line
}

fn markdown_table<I>(out: &mut String, headers: &[&str], rows: I)
where
    I: IntoIterator<Item = Vec<String>>,
{
    out.push_str(&md_row(headers.iter().map(|header| md_escape(header))));
    out.push_str(&md_row(headers.iter().map(|_| "---")));
    for row in rows {
        out.push_str(&md_row(row.iter().map(cell)));
    }
}

fn csv_field(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!(
            "\"{}\"",
            text.replace('"', "\"\"").replace(['\r', '\n'], " ")
        )
    } else {
        text.to_owned()
    }
}

fn csv_line<'a>(fields: impl IntoIterator<Item = &'a str>) -> String {
    let line = fields
        .into_iter()
        .map(csv_field)
        .collect::<Vec<_>>()
        .join(",");
    format!("{line}\n")
}

fn csv_section<I>(out: &mut String, name: &str, header: &[&str], rows: I)
where
    I: IntoIterator<Item = Vec<String>>,
{
    if !out.is_empty() {
        out.push('\n');
    }
    out.push('[');
    out.push_str(name);
    out.push_str("]\n");
    out.push_str(&csv_line(header.iter().copied()));
    for row in rows {
        out.push_str(&csv_line(row.iter().map(String::as_str)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clp_ladder::UdtDef;
    use clp_scenario::{
        AlarmConfig, AlarmPriority, AnalogRange, ContactForm, HardwareConfig, HardwareModule,
        IoElement, IoKind, Recipe, TagMeta,
    };
    use std::error::Error;

    type TestResult = std::result::Result<(), Box<dyn Error>>;

    fn rich_project() -> std::result::Result<Project, Box<dyn Error>> {
        let mut project = Project::free("Bancada de teste", "siemens")?;
        let hardware = HardwareConfig::new()
            .with_rack("Rack da bancada")
            .with_module(HardwareModule::new(1, "di8").with_filter(2, 10))
            .with_module(HardwareModule::new(2, "do4"))
            .with_module(HardwareModule::new(3, "ai2").with_range(1, AnalogRange::Current4To20))
            .with_module(HardwareModule::new(4, "ao4"));
        project.set_hardware(hardware)?;
        project.add_io(IoElement::new(
            "start",
            IoKind::Button {
                form: ContactForm::NormallyOpen,
                latching: false,
            },
        ))?;
        project.add_io(IoElement::new("lamp", IoKind::Lamp))?;
        project.add_io(IoElement::new("pot", IoKind::Potentiometer))?;
        project.add_io(IoElement::new("meter", IoKind::Display))?;
        project
            .tags
            .insert("LEVELS".into(), "ARRAY[0..1] OF INT AT MW10".into());
        project.tags.insert("SETPOINT".into(), "MW0".into());
        project.tags.insert("M1".into(), "Motor".into());
        let mut fields = BTreeMap::new();
        fields.insert("Run".into(), DataType::Bool);
        fields.insert("Speed".into(), DataType::Int);
        project.udts.insert("Motor".into(), UdtDef { fields });
        project.program = "NO(START) COIL(LAMP)\nMOVE(1, LEVELS[0])\nMOVE(LEVELS[1], M1.Speed)\nNO(LAMP) COIL(M1.Run)".parse()?;
        project.tag_meta.insert(
            "START".into(),
            TagMeta {
                initial: Some("0".into()),
                comment: "Botão, \"partida\" | linha 1\nlinha 2".into(),
            },
        );
        project.tag_meta.insert(
            "LEVELS[1]".into(),
            TagMeta {
                initial: Some("20".into()),
                comment: "Nível, \"alto\"".into(),
            },
        );
        project.tag_meta.insert(
            "SETPOINT".into(),
            TagMeta {
                initial: Some("10".into()),
                comment: "Ajuste do lote".into(),
            },
        );
        project.alarms.push(AlarmConfig {
            name: "Sobrecarga".into(),
            message: "Motor \"quente\", pare!".into(),
            priority: AlarmPriority::High,
            tag: "LAMP".into(),
        });
        project.upsert_recipe(
            Recipe::new("Lote A", "free")
                .with_description("Padrão, \"linha 1\"")
                .with_parameter("SETPOINT", "40"),
        )?;
        Ok(project)
    }

    #[test]
    fn markdown_and_csv_include_all_sections_and_escape_text() -> TestResult {
        let project = rich_project()?;
        let md = render(&project, ReportFormat::Md)?;
        assert!(md.starts_with("# Relatório do projeto: Bancada de teste\n"));
        assert!(md.contains("- **Perfil:** Siemens"));
        assert!(md.contains("- **Planta ativa:** free (Painel de E/S livre)"));
        assert!(md.contains("## Tags"));
        assert!(
            md.contains("| START | BOOL | I0.0 | 0 | Botão, \"partida\" \\| linha 1<br>linha 2 |"),
            "{md}"
        );
        assert!(md.contains("## Membros de arrays e UDTs"));
        assert!(md.contains("| LEVELS[0] | INT | MW10 | — | — |"), "{md}");
        assert!(
            md.contains("| LEVELS[1] | INT | MW11 | 20 | Nível, \"alto\" |"),
            "{md}"
        );
        assert!(md.contains("| M1.Run | BOOL | M0.0 | — | — |"));
        assert!(md.contains("| M1.Speed | INT | MW1 | — | — |"));
        assert!(md.contains("## Mapa de E/S"));
        assert!(md.contains("| start | DI | I0.0 | START | 1 | 1 |"));
        assert!(md.contains("| lamp | DO | Q0.0 | LAMP | 2 | 1 |"));
        assert!(md.contains("| pot | AI | AI0 | POT | 3 | 1 |"));
        assert!(md.contains("| meter | AO | AQ0 | METER | 4 | 1 |"));
        assert!(md.contains("- **Rack:** Rack da bancada"));
        assert!(md.contains("- **Módulos:** 4 · **Consumo:** 410/800 mA"));
        assert!(md.contains("- **Capacidade instalada:** 8 DI · 4 DO · 2 AI · 4 AO"));
        assert!(md.contains("| 1 | 2 | I0.1 | filtro 10 ms | — | — |"));
        assert!(md.contains("| 3 | 1 | AI0 | faixa 4-20 mA | POT | pot |"));
        assert!(md.contains("## Alarmes"));
        assert!(md.contains("| Sobrecarga | Alta | LAMP | Q0.0 | Motor \"quente\", pare! |"));
        assert!(md.contains("## Receitas"));
        assert!(md.contains("### Lote A (free)"));
        assert!(md.contains("Padrão, \"linha 1\""));
        assert!(md.contains("| SETPOINT | 40 |"));
        assert!(md.contains("## Referência cruzada"));
        assert!(md.contains("| START | I0.0 | 1 | — |"), "{md}");
        assert!(md.contains("| LAMP | Q0.0 | 4 | 1 |"), "{md}");
        assert!(md.contains("| LEVELS[0] | MW10 | — | 2 |"), "{md}");
        assert!(md.contains("| LEVELS[1] | MW11 | 3 | — |"), "{md}");
        assert!(md.contains("| M1.Run | M0.0 | — | 4 |"), "{md}");
        assert!(md.contains("| M1.Speed | MW1 | — | 3 |"), "{md}");
        assert!(md.contains("| SETPOINT | MW0 | — | — |"), "{md}");

        let csv = render(&project, ReportFormat::Csv)?;
        assert!(!csv.contains('\r'));
        for section in [
            "[projeto]",
            "[tags]",
            "[membros]",
            "[es]",
            "[hardware]",
            "[hardware_slots]",
            "[hardware_canais]",
            "[alarmes]",
            "[receitas]",
            "[receita_parametros]",
            "[referencia_cruzada]",
        ] {
            assert!(csv.contains(section), "{section} missing:\n{csv}");
        }
        assert!(csv.contains("START,BOOL,I0.0,0,\"Botão, \"\"partida\"\" | linha 1 linha 2\"\n"));
        assert!(csv.contains("LEVELS[1],INT,MW11,20,\"Nível, \"\"alto\"\"\"\n"));
        assert!(csv.contains("\nstart,DI,I0.0,START,1,1\n"));
        assert!(csv.contains("\n1,2,di8,I0.1,filtro 10 ms,,\n"));
        assert!(csv.contains("\n3,1,ai2,AI0,faixa 4-20 mA,POT,pot\n"));
        assert!(csv.contains("\nSobrecarga,high,LAMP,Q0.0,\"Motor \"\"quente\"\", pare!\"\n"));
        assert!(csv.contains("\nLote A,free,\"Padrão, \"\"linha 1\"\"\"\n"));
        assert!(csv.contains("\nLote A,free,SETPOINT,40\n"));
        assert!(csv.contains("\nLEVELS[0],MW10,,2\n"));
        assert!(csv.contains("\nLEVELS[1],MW11,3,\n"));
        assert!(csv.contains("\nM1.Run,M0.0,,4\n"));
        Ok(())
    }

    #[test]
    fn minimal_project_omits_optional_sections_and_reports_profile_limits() -> TestResult {
        let project = Project::free("Vazio", "siemens")?;
        let md = render(&project, ReportFormat::Md)?;
        assert!(md.contains("Nenhuma tag definida no projeto."));
        assert!(md.contains("A planta ativa não tem portas de E/S."));
        assert!(md.contains("Sem rack configurado. O perfil"));
        assert!(md.contains("limites totais:"));
        assert!(!md.contains("## Membros"));
        assert!(!md.contains("## Alarmes"));
        assert!(!md.contains("## Receitas"));
        assert!(md.contains("## Referência cruzada"));
        assert!(md.contains("Nenhum endereço usado pelo programa."));

        let csv = render(&project, ReportFormat::Csv)?;
        assert!(csv.contains("[tags]\nnome,tipo,endereco,inicial,comentario\n\n[es]\n"));
        for section in ["[membros]", "[hardware]", "[alarmes]", "[receitas]"] {
            assert!(!csv.contains(section), "{section} should be absent:\n{csv}");
        }
        assert!(csv.contains("[projeto]\n"));
        assert!(csv.contains("[referencia_cruzada]\ntag,endereco,leituras,escritas\n"));
        Ok(())
    }
}
