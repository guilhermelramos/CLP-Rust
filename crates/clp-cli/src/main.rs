mod device;
mod enip;
mod modbus;
mod opcua;
mod report;
#[cfg(feature = "mqtt")]
mod telemetry;

use anyhow::Result;
use clap::Parser;
use clp_cli::{Cli, Command, PidMethod};
use clp_core::{Address, Area, Mode, Plc, Value};
use clp_ladder::{Diagram, Tags, compile};
use clp_profiles::Profile;
use clp_scenario::{
    AnalogRange, HARDWARE_BACKPLANE_MA, HARDWARE_DEFAULT_FILTER_MS, HARDWARE_MAX_FILTER_MS,
    HARDWARE_SLOTS, HardwareConfig, HardwareMap, HardwareModule, MODULE_CATALOG,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Convert {
            input,
            profile,
            output,
        } => {
            ensure_output(&input, &output, "ron")?;
            let project =
                clp_scenario::Project::load(&input)?.converted(load_profile(&profile)?)?;
            project.save(&output)?;
            println!("{} · {}", project.profile.name, output.display());
            Ok(())
        }
        Command::Report {
            project,
            format,
            output,
        } => {
            let loaded = clp_scenario::Project::load(&project)?;
            let text = report::render(&loaded, format)?;
            if let Some(output) = output {
                ensure_output(&project, &output, format.extension())?;
                clp_scenario::save_text(&output, &text)?;
                println!("{} · {}", format.label(), output.display());
            } else {
                print!("{text}");
            }
            Ok(())
        }
        Command::Export {
            input,
            profile,
            output,
        } => {
            let output = output.unwrap_or_else(|| input.with_extension("xml"));
            ensure_output(&input, &output, "xml")?;
            let xml = if input
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ld"))
            {
                let profile = load_profile(&profile)?;
                let diagram = Diagram::parse_for_profile(&fs::read_to_string(&input)?, &profile)?;
                clp_ladder::export_xml(&diagram, &profile, &Tags::new())?
            } else {
                let p = clp_scenario::Project::load(&input)?;
                clp_ladder::export_xml(&p.program, &p.profile, &p.tags)?
            };
            clp_scenario::save_text(&output, &xml)?;
            println!("PLCopen XML · {}", output.display());
            Ok(())
        }
        Command::Schematic { scenario, output } => {
            let output = output.unwrap_or_else(|| scenario.with_extension("svg"));
            ensure_output(&scenario, &output, "svg")?;
            let svg = clp_scenario::schematic(&clp_scenario::Project::load(&scenario)?)?;
            clp_scenario::save_text(&output, &svg)?;
            println!("SVG · {}", output.display());
            Ok(())
        }
        Command::Serve {
            scenario,
            bind,
            port,
            write,
            play,
        } => {
            let project = clp_scenario::Project::load(scenario)?;
            modbus::serve(&project, (bind, port).into(), write, play)
        }
        Command::Enip {
            scenario,
            bind,
            port,
            write,
            play,
        } => {
            let project = clp_scenario::Project::load(scenario)?;
            enip::serve(&project, (bind, port).into(), write, play)
        }
        Command::Opcua {
            scenario,
            bind,
            port,
            write,
            play,
        } => {
            let project = clp_scenario::Project::load(scenario)?;
            opcua::serve(&project, (bind, port).into(), write, play)
        }
        Command::PidTune {
            scenario,
            method,
            setpoint,
            output,
            step,
        } => {
            let project = clp_scenario::Project::load(scenario)?;
            let config = project.scenario()?;
            let Some(preset) = clp_scenario::pid_tune::loop_preset(&config.plant) else {
                anyhow::bail!(
                    "Sintonia de PID disponível para as plantas oven e tank, não '{}'",
                    config.plant
                );
            };
            let method = match method {
                PidMethod::Step => clp_core::TuneMethod::Step,
                PidMethod::Relay => clp_core::TuneMethod::Relay,
            };
            let options = clp_scenario::pid_tune::TuneOptions {
                method,
                setpoint,
                base_output: output,
                step,
            };
            let tuning = clp_scenario::pid_tune::tune_pid(
                &config.plant,
                config.seed,
                config.step_ms,
                config.variation,
                options,
            )?;
            let unit = preset.pv_unit.trim();
            println!(
                "Planta {} ({}) · método {}",
                preset.label,
                config.plant,
                tuning.method.label()
            );
            println!(
                "Kp {:.3} · Ki {:.4} · Kd {:.4}",
                tuning.gains.kp, tuning.gains.ki, tuning.gains.kd
            );
            println!(
                "Faixa de validade: PV {:.2} {} a {:.2} {} · saída {:.1} % a {:.1} %",
                tuning.validity.pv_min,
                unit,
                tuning.validity.pv_max,
                unit,
                tuning.validity.output_min,
                tuning.validity.output_max
            );
            match tuning.model {
                clp_core::TunedModel::Step(model) => println!(
                    "Modelo FOPDT: ganho {:.3} por % de saída (PV em {}) · constante de tempo {:.2} s · atraso {:.2} s",
                    model.gain, unit, model.time_constant_s, model.dead_time_s
                ),
                clp_core::TunedModel::Relay(model) => println!(
                    "Modelo de relé: Ku {:.3} % por {} · Pu {:.2} s",
                    model.ultimate_gain, unit, model.ultimate_period_s
                ),
            }
            Ok(())
        }
        Command::Telemetry {
            scenario,
            broker,
            port,
            topic_prefix,
            client_id,
            every,
            play,
        } => telemetry_command(
            &clp_scenario::Project::load(scenario)?,
            broker,
            port,
            topic_prefix,
            client_id,
            every,
            play,
        ),
        Command::Run {
            scenario,
            trace,
            no_trace,
            hint,
        } => {
            let project = clp_scenario::Project::load(&scenario)?;
            let report = if no_trace {
                clp_scenario::verify(&project)?
            } else {
                let output = trace.unwrap_or_else(|| scenario.with_extension("csv"));
                ensure_output(&scenario, &output, "csv")?;
                let report = clp_scenario::save_trace(&project, &output)?;
                println!("CSV · {}", output.display());
                report
            };
            println!("{} · {} amostras", report.name, report.samples);
            for warning in &report.warnings {
                eprintln!("Aviso: {warning}");
            }
            for check in &report.checks {
                println!("{check}");
                if let Some(level) = hint
                    && let Some(text) = check.hint(level.saturating_sub(1))
                {
                    println!("  Dica {}: {text}", level.max(1));
                }
            }
            if !report.alarms.rows.is_empty() || !report.alarms.history.is_empty() {
                println!(
                    "Alarmes · {} ativo(s) · {} não reconhecido(s) · {} pendente(s) · {} evento(s)",
                    report.alarms.active_count(),
                    report.alarms.unacknowledged_count(),
                    report.alarms.pending_count(),
                    report.alarms.history.len()
                );
                for row in &report.alarms.rows {
                    println!(
                        "  {} · {} — {}: {}",
                        row.state_label(),
                        row.priority.label(),
                        row.name,
                        row.message
                    );
                }
            }
            anyhow::ensure!(report.passed(), "FAIL · há asserções com falha");
            println!("PASS · {} asserções", report.checks.len());
            Ok(())
        }
        Command::Hunt {
            scenario,
            seed,
            answer,
            seconds,
            forcings,
        } => {
            let project = clp_scenario::Project::load(scenario)?;
            let mut sim = clp_scenario::Simulation::new(&project)?;
            let mut hunt = clp_scenario::hunt::Hunt::start(&mut sim, seed)?;
            let Some(answer) = answer else {
                println!(
                    "{} suspeitas · responda com --answer porta:falha",
                    clp_scenario::hunt::Hunt::suspects(&sim).len()
                );
                return Ok(());
            };
            let (port, fault) = clp_scenario::hunt::parse_answer(&answer)?;
            let verdict = hunt.grade(&port, fault, seconds.saturating_mul(1000), forcings);
            let (real_port, real_fault) = hunt.reveal();
            println!("seed,answer,port_ok,kind_ok,seconds,forcings,score");
            println!(
                "{seed},{port}:{},{},{},{seconds},{forcings},{}",
                answer.split_once(':').map_or("", |(_, kind)| kind.trim()),
                verdict.port_ok,
                verdict.kind_ok,
                verdict.score
            );
            if !verdict.correct() {
                eprintln!("Gabarito: {real_port}:{}", real_fault.key());
            }
            Ok(())
        }
        Command::Grade {
            pasta,
            scenario,
            output,
        } => {
            let path = Path::new(&scenario);
            let base = if path.is_file() {
                clp_scenario::Project::load(path)?
            } else if let Some(lesson) = clp_scenario::LESSONS.iter().find(|l| l.id == scenario) {
                lesson.project()?
            } else {
                anyhow::bail!("Cenário ou aula não encontrado: {scenario}");
            };
            let grades = clp_scenario::grade::grade_folder(&pasta, &base)?;
            let csv = clp_scenario::grade::to_csv(&grades);
            if let Some(output) = output {
                clp_scenario::save_text(&output, &csv)?;
                println!("CSV · {} · {} programas", output.display(), grades.len());
            } else {
                print!("{csv}");
            }
            Ok(())
        }
        Command::Challenge {
            id,
            profile,
            start,
            program,
            hint,
        } => challenge_command(id.as_deref(), &profile, start, program, hint),
        Command::Demo { profile } => demo(&profile),
        Command::Check { program, profile } => {
            let profile = load_profile(&profile)?;
            let diagram = Diagram::parse_for_profile(&fs::read_to_string(program)?, &profile)?;
            let compiled = compile(&diagram, &profile, &Tags::new())?;
            for warning in compiled.warnings {
                eprintln!("Aviso: {warning}");
            }
            println!(
                "OK · {} redes · {}",
                compiled.program.networks.len(),
                profile.name
            );
            Ok(())
        }
        Command::Recipe {
            project,
            apply,
            all,
            output,
        } => {
            let mut loaded = clp_scenario::Project::load(&project)?;
            if let Some(name) = apply {
                let changes = loaded.apply_recipe(&name)?;
                let destination = output.unwrap_or(project);
                loaded.save(&destination)?;
                println!(
                    "Receita '{name}' aplicada · {} parâmetro(s) · {}",
                    changes.len(),
                    destination.display()
                );
                for change in changes {
                    let previous = change.previous.unwrap_or_else(|| "—".into());
                    println!("{}: {previous} → {}", change.tag, change.value);
                }
                return Ok(());
            }
            let active_plant = loaded.scenario()?.plant.clone();
            let recipes: Vec<_> = if all {
                loaded.recipes.iter().collect()
            } else {
                loaded.recipes_for_plant(&active_plant)
            };
            if recipes.is_empty() {
                let scope = if all {
                    "o projeto".to_owned()
                } else {
                    format!("a planta '{active_plant}'")
                };
                println!("Nenhuma receita salva para {scope}");
                return Ok(());
            }
            println!(
                "{} receita(s) · {}",
                recipes.len(),
                if all {
                    "todas as plantas".to_owned()
                } else {
                    format!("planta '{active_plant}'")
                }
            );
            for recipe in recipes {
                let description = if recipe.description.is_empty() {
                    String::new()
                } else {
                    format!(" · {}", recipe.description)
                };
                println!("{} [{}]{description}", recipe.name, recipe.plant);
                for (tag, value) in &recipe.parameters {
                    println!("  {tag} = {value}");
                }
            }
            Ok(())
        }
        Command::Hardware {
            project,
            catalog,
            modules,
            channels,
            rack,
            clear,
            output,
        } => hardware_command(project, catalog, modules, channels, rack, clear, output),
    }
}

fn hardware_command(
    project: Option<PathBuf>,
    catalog: bool,
    modules: Vec<String>,
    channels: Vec<String>,
    rack: Option<String>,
    clear: bool,
    output: Option<PathBuf>,
) -> Result<()> {
    if catalog {
        anyhow::ensure!(
            modules.is_empty()
                && channels.is_empty()
                && rack.is_none()
                && !clear
                && output.is_none(),
            "Use --catalog sem opções de alteração"
        );
        print_hardware_catalog();
        return Ok(());
    }
    let Some(project_path) = project else {
        anyhow::bail!("Informe o projeto (.clpsim ou .ron); use --catalog para ver os módulos");
    };
    let mut loaded = clp_scenario::Project::load(&project_path)?;
    if clear && (!modules.is_empty() || !channels.is_empty() || rack.is_some()) {
        anyhow::bail!("--clear não combina com --module, --channel ou --rack");
    }
    if !modules.is_empty() || !channels.is_empty() || rack.is_some() || clear {
        if clear {
            loaded.clear_hardware();
            let destination = output.unwrap_or(project_path);
            loaded.save(&destination)?;
            println!(
                "Configuração de hardware removida · {}",
                destination.display()
            );
            return Ok(());
        }
        anyhow::ensure!(
            !modules.is_empty(),
            "Informe ao menos um --module SLOT:MODELO para configurar o hardware"
        );
        let mut config = HardwareConfig::new();
        if let Some(rack_name) = rack {
            config.rack = rack_name;
        }
        for module in &modules {
            config.modules.push(parse_hardware_module(module)?);
        }
        for channel in &channels {
            apply_hardware_channel(&mut config, channel)?;
        }
        loaded.set_hardware(config)?;
        let map = loaded.hardware_map()?;
        let destination = output.unwrap_or(project_path);
        loaded.save(&destination)?;
        println!(
            "Configuração de hardware gravada · {}",
            destination.display()
        );
        print_hardware_map(&map);
        return Ok(());
    }
    anyhow::ensure!(
        output.is_none(),
        "-o só se aplica ao alterar a configuração; use --module, --channel ou --clear"
    );
    if loaded.hardware.is_some() {
        print_hardware_map(&loaded.hardware_map()?);
    } else {
        let profile = &loaded.profile;
        println!(
            "Sem configuração de hardware · o perfil {} usa os limites totais ({} DI · {} DO · {} AI · {} AO)",
            profile.name,
            profile.memory.inputs,
            profile.memory.outputs,
            profile.memory.analog_inputs,
            profile.memory.analog_outputs
        );
        println!("Use --catalog para ver os módulos ou --module SLOT:MODELO para montar o rack.");
    }
    Ok(())
}

fn parse_hardware_module(text: &str) -> Result<HardwareModule> {
    let (slot, model) = text
        .split_once(':')
        .ok_or_else(|| anyhow::anyhow!("Módulo inválido '{text}'; use SLOT:MODELO, como 1:di8"))?;
    let slot: u8 = slot.trim().parse().map_err(|_| {
        anyhow::anyhow!("Slot inválido em '{text}'; use um número de 1 a {HARDWARE_SLOTS}")
    })?;
    let model = model.trim();
    anyhow::ensure!(!model.is_empty(), "Modelo de módulo ausente em '{text}'");
    Ok(HardwareModule::new(slot, model))
}

fn apply_hardware_channel(config: &mut HardwareConfig, text: &str) -> Result<()> {
    let mut parts = text.splitn(3, ':');
    let slot = parts
        .next()
        .ok_or_else(|| anyhow::anyhow!("Canal inválido '{text}'; use SLOT:CANAL:PARAM=VALOR"))?;
    let channel = parts
        .next()
        .ok_or_else(|| anyhow::anyhow!("Canal inválido '{text}'; use SLOT:CANAL:PARAM=VALOR"))?;
    let rest = parts
        .next()
        .ok_or_else(|| anyhow::anyhow!("Canal inválido '{text}'; use SLOT:CANAL:PARAM=VALOR"))?;
    let slot: u8 = slot
        .trim()
        .parse()
        .map_err(|_| anyhow::anyhow!("Slot inválido em '{text}'"))?;
    let channel: u8 = channel
        .trim()
        .parse()
        .map_err(|_| anyhow::anyhow!("Canal inválido em '{text}'"))?;
    let (key, value) = rest
        .split_once('=')
        .ok_or_else(|| anyhow::anyhow!("Canal inválido '{text}'; use SLOT:CANAL:PARAM=VALOR"))?;
    let module = config
        .modules
        .iter_mut()
        .find(|module| module.slot == slot)
        .ok_or_else(|| {
            anyhow::anyhow!("Módulo do slot {slot} não informado; use --module {slot}:MODELO")
        })?;
    match key.trim().to_ascii_lowercase().as_str() {
        "filter" | "filtro" => {
            let filter_ms: u16 = value.trim().parse().map_err(|_| {
                anyhow::anyhow!(
                    "Filtro inválido '{}' em '{text}'; use milissegundos inteiros",
                    value.trim()
                )
            })?;
            module.channel_config_mut(channel).filter_ms = Some(filter_ms);
        }
        "range" | "faixa" => {
            let range = value.trim().parse::<AnalogRange>()?;
            module.channel_config_mut(channel).range = Some(range);
        }
        _ => anyhow::bail!(
            "Parâmetro de canal desconhecido '{}' em '{text}'; use filter=MS ou range=0-10v|4-20ma|0-20ma",
            key.trim()
        ),
    }
    Ok(())
}

fn print_hardware_catalog() {
    println!(
        "Catálogo de módulos · rack de {HARDWARE_SLOTS} slots · barramento de {HARDWARE_BACKPLANE_MA} mA"
    );
    for spec in MODULE_CATALOG {
        let params = if spec.supports_filter() {
            format!("filtro 1-{HARDWARE_MAX_FILTER_MS} ms (padrão {HARDWARE_DEFAULT_FILTER_MS} ms)")
        } else if spec.supports_range() {
            let ranges = spec
                .ranges()
                .iter()
                .map(|range| range.id())
                .collect::<Vec<_>>()
                .join(", ");
            let default = spec.default_range().map_or("-", |range| range.id());
            format!("faixas {ranges} (padrão {default})")
        } else {
            "sem parâmetros de canal".to_owned()
        };
        println!(
            "{:<4} · {} · {} mA · {params}",
            spec.id, spec.name, spec.backplane_ma
        );
    }
}

fn print_hardware_map(map: &HardwareMap) {
    let rack = if map.rack.is_empty() {
        "Rack padrão"
    } else {
        map.rack.as_str()
    };
    println!(
        "Hardware · {rack} · {} módulo(s) · {}/{} mA",
        map.slots.len(),
        map.total_ma,
        HARDWARE_BACKPLANE_MA
    );
    for slot in &map.slots {
        let first = slot.channels.first().map_or("-", |ch| ch.token.as_str());
        let last = slot.channels.last().map_or("-", |ch| ch.token.as_str());
        println!(
            "Slot {} · {} · {} · {first}..{last} · {} mA",
            slot.slot, slot.model, slot.name, slot.backplane_ma
        );
        for channel in &slot.channels {
            let mut params = Vec::new();
            if let Some(filter_ms) = channel.filter_ms {
                params.push(format!("filtro {filter_ms} ms"));
            }
            if let Some(range) = channel.range {
                params.push(format!("faixa {}", range.label()));
            }
            if params.is_empty() {
                println!("  Canal {} · {}", channel.channel, channel.token);
            } else {
                println!(
                    "  Canal {} · {} · {}",
                    channel.channel,
                    channel.token,
                    params.join(" · ")
                );
            }
        }
    }
    println!(
        "Capacidade instalada · {} DI · {} DO · {} AI · {} AO",
        map.capacity(Area::Input),
        map.capacity(Area::Output),
        map.capacity(Area::AnalogInput),
        map.capacity(Area::AnalogOutput)
    );
}

#[cfg(feature = "mqtt")]
fn telemetry_command(
    project: &clp_scenario::Project,
    host: String,
    port: u16,
    prefix: String,
    client_id: String,
    every: u64,
    play: bool,
) -> Result<()> {
    let mut options = telemetry::Options {
        host,
        port,
        prefix,
        client_id,
        every,
        play,
        user: None,
        password: None,
        limit: None,
    };
    options.credentials_from_env();
    telemetry::run(project, &options)?;
    Ok(())
}

#[cfg(not(feature = "mqtt"))]
fn telemetry_command(
    _: &clp_scenario::Project,
    _: String,
    _: u16,
    _: String,
    _: String,
    _: u64,
    _: bool,
) -> Result<()> {
    anyhow::bail!("Telemetria MQTT desligada: compile com `cargo build -p clp-cli --features mqtt`")
}

fn challenge_command(
    id: Option<&str>,
    profile: &str,
    start: Option<std::path::PathBuf>,
    program: Option<std::path::PathBuf>,
    hint: usize,
) -> Result<()> {
    let Some(id) = id else {
        for challenge in clp_scenario::challenge::CHALLENGES {
            println!("{} · {}", challenge.id, challenge.spec()?.title);
        }
        return Ok(());
    };
    let challenge = clp_scenario::challenge::Challenge::find(id)
        .ok_or_else(|| anyhow::anyhow!("Desafio não encontrado: {id}"))?;
    let spec = challenge.spec()?;
    let profile = load_profile(profile)?;
    let starter = challenge.starter_in(profile)?;
    if let Some(output) = start {
        anyhow::ensure!(
            !output.try_exists()?,
            "O arquivo {} já existe: escolha outro nome",
            output.display()
        );
        starter.save(&output)?;
        println!("{}\n{}", spec.title, spec.statement);
        for (i, requirement) in spec.requirements.iter().enumerate() {
            println!("{}. {}", i + 1, requirement.text);
        }
        println!("Projeto inicial · {}", output.display());
        return Ok(());
    }
    let Some(program) = program else {
        println!("{}\n{}", spec.title, spec.statement);
        for (i, requirement) in spec.requirements.iter().enumerate() {
            println!("{}. {}", i + 1, requirement.text);
        }
        return Ok(());
    };
    let project = if program
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ron"))
    {
        clp_scenario::Project::load(&program)?
    } else {
        let mut project = starter;
        let source = fs::read_to_string(&program)?;
        project.program = Diagram::parse_for_profile(&source, &project.profile)?;
        project
    };
    let outcome = challenge.grade(&project, hint)?;
    println!("{}", spec.title);
    if let Some(error) = &outcome.error {
        println!("Não foi possível executar o programa: {error}");
    }
    for (i, result) in outcome.requirements.iter().enumerate() {
        let mark = if result.passed { "OK " } else { "FALHA" };
        println!("{mark} · {}. {}", i + 1, result.text);
        if !result.passed {
            for level in 1..=hint {
                if let Some(text) = spec.hint(i, level - 1) {
                    println!("  Dica {level}: {text}");
                }
            }
        }
    }
    println!("{}", outcome.feedback);
    anyhow::ensure!(outcome.solved(), "FAIL · há requisitos pendentes");
    Ok(())
}

fn load_profile(id: &str) -> Result<Profile> {
    Ok(if Path::new(id).is_file() {
        Profile::load(id)?
    } else {
        Profile::builtin(id)?
    })
}

fn ensure_output(input: &Path, output: &Path, extension: &str) -> Result<()> {
    if output.try_exists()? {
        anyhow::ensure!(
            output
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case(extension))
                && input.canonicalize()? != output.canonicalize()?,
            "Para substituir um arquivo existente, escolha um .{extension} diferente da entrada"
        );
    }
    Ok(())
}

fn demo(id: &str) -> Result<()> {
    let profile = Profile::builtin(id)?;
    let source = if id == "siemens" {
        include_str!("../../../examples/programs/seal_siemens.ld")
    } else {
        include_str!("../../../examples/programs/seal_mitsubishi.ld")
    };
    let compiled = compile(&source.parse()?, &profile, &Tags::new())?;
    let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
    plc.set_mode(Mode::Run)?;
    let q = Address::new(Area::Output, 0);
    println!("scan,START,STOP,{}", profile.format(q));
    for (start, stop) in [(true, false), (false, false), (false, true), (true, true)] {
        plc.memory
            .set_input(Address::new(Area::Input, 0), Value::Bool(start))?;
        plc.memory
            .set_input(Address::new(Area::Input, 1), Value::Bool(stop))?;
        plc.scan()?;
        println!(
            "{},{},{},{}",
            plc.clock.scans,
            u8::from(start),
            u8::from(stop),
            u8::from(plc.memory.field(q)?.as_bool()?)
        );
    }
    Ok(())
}
