//! Hardware rack configuration: catalog, validation, addressing, limits and .clpsim v5.
use clp_core::{Address, Area, Mode};
use clp_profiles::Profile;
use clp_scenario::{
    AlarmConfig, AlarmPriority, AnalogRange, CLPSIM_FORMAT_VERSION, CLPSIM_FORMAT_VERSION_V4,
    ContactForm, DiffKind, HARDWARE_BACKPLANE_MA, HARDWARE_SLOTS, HardwareConfig, HardwareModule,
    IoElement, IoKind, MODULE_CATALOG, Project, ProjectSection, Simulation, compare_projects,
    module_spec,
};
use std::error::Error;
use std::path::Path;
use std::str::FromStr;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const BUTTON: IoKind = IoKind::Button {
    form: ContactForm::NormallyOpen,
    latching: false,
};

fn rack() -> HardwareConfig {
    HardwareConfig::new()
        .with_rack("Rack principal")
        .with_module(HardwareModule::new(1, "di8").with_filter(2, 10))
        .with_module(HardwareModule::new(2, "do4"))
        .with_module(HardwareModule::new(3, "ai4").with_range(1, AnalogRange::Current4To20))
        .with_module(HardwareModule::new(4, "ao4"))
}

#[test]
fn example_mixer_rack_project_opens_with_expected_channels() -> Result {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/projects/misturador_rack.clpsim");
    let project = Project::load(&path)?;
    let map = project.hardware_map()?;
    assert_eq!(map.rack, "Rack do misturador");
    assert_eq!(map.slots.len(), 3);
    assert_eq!(map.total_ma, 290);
    assert_eq!(map.channel(1, 2).and_then(|ch| ch.filter_ms), Some(10));
    assert_eq!(map.channel(1, 2).map(|ch| ch.token.as_str()), Some("X1"));
    assert_eq!(
        map.channel(3, 1).and_then(|ch| ch.range),
        Some(AnalogRange::Current4To20)
    );
    assert!(clp_scenario::verify(&project)?.passed());
    Ok(())
}

#[test]
fn hardware_roundtrip_persists_in_clpsim_v5_and_reads_v3_v4() -> Result {
    let mut project = Project::free("Rack", "siemens")?;
    project.set_hardware(rack())?;

    let text = project.to_clpsim()?;
    assert!(text.contains(&format!("format_version: {CLPSIM_FORMAT_VERSION}")));
    assert!(text.contains("hardware:"));
    assert!(text.contains("rack: \"Rack principal\""));
    assert!(text.contains("filter_ms: Some(10)"));
    assert!(text.contains("range: Some(current_4_20)"));
    let reparsed = Project::parse_clpsim(&text)?;
    assert_eq!(reparsed, project);
    assert_eq!(reparsed.hardware_map()?.slots.len(), 4);

    // Clean projects omit the optional hardware field.
    let clean = Project::free("Sem rack", "siemens")?;
    assert!(!clean.to_clpsim()?.contains("hardware:"));
    assert!(!clean.to_ron()?.contains("hardware:"));

    // Older files without hardware still open and rewrite as the current version.
    let legacy = clean.to_clpsim()?;
    for version in [3, 4] {
        let old = legacy.replacen(
            &format!("format_version: {CLPSIM_FORMAT_VERSION}"),
            &format!("format_version: {version}"),
            1,
        );
        let migrated = Project::parse_clpsim(&old)?;
        assert_eq!(migrated, clean);
        assert!(
            migrated
                .to_clpsim()?
                .contains(&format!("format_version: {CLPSIM_FORMAT_VERSION}"))
        );
    }
    let future = legacy.replacen(
        &format!("format_version: {CLPSIM_FORMAT_VERSION}"),
        &format!("format_version: {}", CLPSIM_FORMAT_VERSION + 1),
        1,
    );
    let error = Project::parse_clpsim(&future)
        .err()
        .ok_or("future must fail")?;
    assert!(error.to_string().contains("mais novo"), "{error}");

    // A real version 4 file with alarm objects still opens with hardware added as v5.
    let mut with_alarm = Project::free("Alarmes v4", "siemens")?;
    with_alarm.tags.insert("FALHA".into(), "M20.0".into());
    with_alarm.alarms = vec![AlarmConfig {
        name: "Falha".into(),
        message: "Motor em falha".into(),
        priority: AlarmPriority::High,
        tag: "FALHA".into(),
    }];
    let v4 = with_alarm.to_clpsim()?.replacen(
        &format!("format_version: {CLPSIM_FORMAT_VERSION}"),
        &format!("format_version: {CLPSIM_FORMAT_VERSION_V4}"),
        1,
    );
    let loaded_v4 = Project::parse_clpsim(&v4)?;
    assert_eq!(loaded_v4, with_alarm);
    assert_eq!(loaded_v4.alarms.len(), 1);
    Ok(())
}

#[test]
fn catalog_and_validation_reject_bad_slots_channels_power_and_profile_limits() -> Result {
    assert_eq!(module_spec("di8").map(|spec| spec.points), Some(8));
    assert!(module_spec("inexistente").is_none());
    assert!(MODULE_CATALOG.iter().all(|spec| spec.points > 0));

    let mut project = Project::free("Validação", "iec")?;
    let before = project.clone();
    let mut duplicate_channel = HardwareModule::new(1, "di8");
    duplicate_channel
        .channels
        .push(clp_scenario::ChannelConfig::new(1));
    duplicate_channel
        .channels
        .push(clp_scenario::ChannelConfig::new(1));

    let invalid = [
        HardwareConfig::new(),
        HardwareConfig::new()
            .with_rack("  espaço")
            .with_module(HardwareModule::new(1, "di8")),
        HardwareConfig::new().with_module(HardwareModule::new(0, "di8")),
        HardwareConfig::new()
            .with_module(HardwareModule::new(1, "di8"))
            .with_module(HardwareModule::new(1, "do4")),
        HardwareConfig::new().with_module(HardwareModule::new(1, "desconhecido")),
        HardwareConfig::new().with_module(HardwareModule::new(1, "di8").with_filter(1, 0)),
        HardwareConfig::new().with_module(HardwareModule::new(1, "di8").with_filter(1, 101)),
        HardwareConfig::new()
            .with_module(HardwareModule::new(1, "di8").with_range(1, AnalogRange::Voltage0To10)),
        HardwareConfig::new().with_module(HardwareModule::new(1, "di8").with_filter(0, 5)),
        HardwareConfig::new().with_module(HardwareModule::new(1, "di8").with_filter(9, 5)),
        HardwareConfig::new().with_module(duplicate_channel.clone()),
        HardwareConfig::new().with_module(
            HardwareModule::new(1, "do4")
                .with_channel(clp_scenario::ChannelConfig::new(1).with_filter(5)),
        ),
        HardwareConfig::new().with_module(HardwareModule::new(1, "do4").with_channel(
            clp_scenario::ChannelConfig::new(1).with_range(AnalogRange::Voltage0To10),
        )),
        HardwareConfig::new().with_module(
            HardwareModule::new(1, "ai2")
                .with_channel(clp_scenario::ChannelConfig::new(1).with_filter(5)),
        ),
    ];
    for config in invalid {
        assert!(config.validate(&project.profile).is_err(), "{config:?}");
        assert!(project.set_hardware(config.clone()).is_err(), "{config:?}");
        assert_eq!(project, before);
    }

    // Rack slot limit.
    let mut too_many = HardwareConfig::new();
    for slot in 1..=HARDWARE_SLOTS + 1 {
        too_many = too_many.with_module(HardwareModule::new(slot, "di8"));
    }
    assert!(project.set_hardware(too_many).is_err());

    // Profile limit: IEC has 8 analog inputs, three ai4 modules would need 12.
    let over_profile = HardwareConfig::new()
        .with_module(HardwareModule::new(1, "ai4"))
        .with_module(HardwareModule::new(2, "ai4"))
        .with_module(HardwareModule::new(3, "ai4"));
    let error = project
        .set_hardware(over_profile)
        .err()
        .ok_or("profile limit")?;
    assert!(
        error.to_string().contains("Slot 3") && error.to_string().contains("perfil"),
        "{error}"
    );

    // Clic has no analog outputs at all.
    let mut clic = Project::free("Clic", "clic")?;
    let error = clic
        .set_hardware(HardwareConfig::new().with_module(HardwareModule::new(1, "ao4")))
        .err()
        .ok_or("clic ao limit")?;
    assert!(error.to_string().contains("saídas analógicas"), "{error}");
    assert!(
        clic.set_hardware(
            HardwareConfig::new()
                .with_module(HardwareModule::new(1, "di8"))
                .with_module(HardwareModule::new(2, "do4"))
                .with_module(HardwareModule::new(3, "ai2"))
        )
        .is_ok()
    );

    // Backplane budget: modules fit the IEC profile but exceed the rack current.
    let over_power = HardwareConfig::new()
        .with_module(HardwareModule::new(1, "ai4"))
        .with_module(HardwareModule::new(2, "ai4"))
        .with_module(HardwareModule::new(3, "ao4"))
        .with_module(HardwareModule::new(4, "ao4"))
        .with_module(HardwareModule::new(5, "di16"))
        .with_module(HardwareModule::new(6, "do8"));
    let error = project
        .set_hardware(over_power)
        .err()
        .ok_or("power limit")?;
    assert!(
        error.to_string().contains("Consumo do rack")
            && error
                .to_string()
                .contains(&HARDWARE_BACKPLANE_MA.to_string()),
        "{error}"
    );
    assert_eq!(project, before);

    assert!(AnalogRange::from_str("4-20 mA").is_ok());
    assert!(AnalogRange::from_str("0-10v").is_ok());
    assert!(AnalogRange::from_str("inválida").is_err());
    Ok(())
}

#[test]
fn slot_addressing_resolves_channels_and_effective_parameters() -> Result {
    let mut project = Project::free("Mapa", "siemens")?;
    let config = HardwareConfig::new()
        .with_rack("Rack didático")
        .with_module(HardwareModule::new(3, "ai4").with_range(1, AnalogRange::Current4To20))
        .with_module(HardwareModule::new(1, "di8").with_filter(2, 10))
        .with_module(HardwareModule::new(2, "di8"))
        .with_module(HardwareModule::new(4, "do4"));
    project.set_hardware(config)?;

    let map = project.hardware_map()?;
    assert_eq!(map.rack, "Rack didático");
    assert_eq!(map.total_ma, 60 + 60 + 150 + 80);
    let slot_numbers: Vec<u8> = map.slots.iter().map(|slot| slot.slot).collect();
    assert_eq!(slot_numbers, vec![1, 2, 3, 4]);

    let first = &map.slots[0];
    assert_eq!(first.model, "di8");
    assert_eq!(first.base_index, 0);
    assert_eq!(first.channels[0].token, "I0.0");
    assert_eq!(first.channels[1].token, "I0.1");
    assert_eq!(first.channels[0].filter_ms, Some(3));
    assert_eq!(first.channels[1].filter_ms, Some(10));
    assert_eq!(first.channels[7].token, "I0.7");

    let second = &map.slots[1];
    assert_eq!(second.base_index, 8);
    assert_eq!(second.channels[0].token, "I1.0");
    assert_eq!(second.channels[7].token, "I1.7");

    let analog = &map.slots[2];
    assert_eq!(analog.model, "ai4");
    assert_eq!(analog.channels[0].token, "AI0");
    assert_eq!(analog.channels[0].range, Some(AnalogRange::Current4To20));
    assert_eq!(analog.channels[1].range, Some(AnalogRange::Voltage0To10));

    let output = &map.slots[3];
    assert_eq!(output.channels[0].token, "Q0.0");
    assert_eq!(output.channels[0].filter_ms, None);
    assert_eq!(output.channels[0].range, None);
    assert_eq!(map.channel(1, 2).map(|ch| ch.token.as_str()), Some("I0.1"));
    assert_eq!(map.capacity(Area::Input), 16);
    assert_eq!(map.capacity(Area::Output), 4);
    assert_eq!(map.capacity(Area::AnalogInput), 4);
    assert_eq!(map.capacity(Area::AnalogOutput), 0);

    assert_eq!(project.hardware_capacity(Area::Input), 16);
    assert_eq!(project.hardware_capacity(Area::Output), 4);
    assert_eq!(project.profile.memory.inputs, 32);
    Ok(())
}

#[test]
fn panel_allocation_rewire_and_usage_follow_installed_modules() -> Result {
    let mut project = Project::free("Painel", "siemens")?;
    project.set_hardware(
        HardwareConfig::new()
            .with_module(HardwareModule::new(1, "di8"))
            .with_module(HardwareModule::new(2, "do4")),
    )?;
    for index in 1..=8 {
        let assigned = project.add_io(IoElement::new(format!("b{index}"), BUTTON))?;
        assert_eq!(assigned[0].1, format!("I0.{}", index - 1));
    }
    let error = project
        .add_io(IoElement::new("b9", BUTTON))
        .err()
        .ok_or("ninth input must fail")?;
    assert!(
        error.to_string().contains("configuração de hardware"),
        "{error}"
    );

    for index in 1..=4 {
        let assigned = project.add_io(IoElement::new(format!("lamp{index}"), IoKind::Lamp))?;
        assert_eq!(assigned[0].1, format!("Q0.{}", index - 1));
    }
    let before = project.clone();
    let error = project
        .add_io(IoElement::new("lamp5", IoKind::Lamp))
        .err()
        .ok_or("fifth output must fail")?;
    assert!(
        error.to_string().contains("configuração de hardware"),
        "{error}"
    );
    assert_eq!(project, before);

    let error = project
        .rewire("b1", "I2.0")
        .err()
        .ok_or("address outside rack must fail")?;
    assert!(
        error.to_string().contains("configuração de hardware"),
        "{error}"
    );

    // A configuration that leaves existing tags outside the rack is refused atomically.
    let mut used = Project::free("Uso", "siemens")?;
    used.add_io(IoElement::new("lamp", IoKind::Lamp))?;
    let before = used.clone();
    let error = used
        .set_hardware(HardwareConfig::new().with_module(HardwareModule::new(1, "ai2")))
        .err()
        .ok_or("tag outside rack must fail")?;
    assert!(
        error.to_string().contains("Q0.0")
            && error.to_string().contains("configuração de hardware"),
        "{error}"
    );
    assert_eq!(used, before);
    used.set_hardware(HardwareConfig::new().with_module(HardwareModule::new(1, "do4")))?;
    assert!(used.clear_hardware().is_some());
    assert_eq!(used.hardware_capacity(Area::Output), 32);
    Ok(())
}

#[test]
fn online_diff_reports_added_removed_and_changed_hardware() -> Result {
    let mut machine = Project::free("Diff", "siemens")?;
    machine.set_hardware(
        HardwareConfig::new()
            .with_rack("Rack A")
            .with_module(HardwareModule::new(1, "di8"))
            .with_module(HardwareModule::new(2, "do4")),
    )?;
    let mut offline = machine.clone();
    offline.set_hardware(
        HardwareConfig::new()
            .with_rack("Rack B")
            .with_module(HardwareModule::new(1, "di8").with_filter(2, 10))
            .with_module(HardwareModule::new(3, "ai2")),
    )?;
    let diff = compare_projects(&offline, &machine);
    let hardware: Vec<_> = diff
        .entries()
        .iter()
        .filter(|entry| entry.section == ProjectSection::Hardware)
        .collect();
    assert!(
        hardware
            .iter()
            .any(|entry| entry.kind == DiffKind::Changed && entry.item == "rack")
    );
    assert!(
        hardware
            .iter()
            .any(|entry| entry.kind == DiffKind::Changed && entry.item == "slot 1")
    );
    assert!(
        hardware
            .iter()
            .any(|entry| entry.kind == DiffKind::Removed && entry.item == "slot 2")
    );
    assert!(
        hardware
            .iter()
            .any(|entry| entry.kind == DiffKind::Added && entry.item == "slot 3")
    );

    let mut bare = machine.clone();
    bare.clear_hardware();
    let removed = compare_projects(&bare, &machine);
    assert!(removed.entries().iter().any(|entry| {
        entry.section == ProjectSection::Hardware && entry.kind == DiffKind::Removed
    }));
    let added = compare_projects(&machine, &bare);
    assert!(added.entries().iter().any(|entry| {
        entry.section == ProjectSection::Hardware && entry.kind == DiffKind::Added
    }));
    Ok(())
}

#[test]
fn hot_swap_and_simulation_reject_tags_or_wiring_outside_installed_channels() -> Result {
    let mut project = Project::free("Rack no hot-swap", "siemens")?;
    project.set_hardware(HardwareConfig::new().with_module(HardwareModule::new(1, "di8")))?;
    project.tags.insert("FALHA".into(), "I0.0".into());
    assert!(project.hardware_allows(Address::new(Area::Input, 7)));
    assert!(!project.hardware_allows(Address::new(Area::Input, 8)));

    let mut sim = Simulation::new(&project)?;
    sim.mode(Mode::Run)?;

    // Moving a tag outside the installed rack is refused and leaves the machine project intact.
    let mut moved_out = project.clone();
    moved_out.tags.insert("FALHA".into(), "I2.0".into());
    let before = sim.machine_project().clone();
    let error = sim
        .hot_swap(&moved_out)
        .err()
        .ok_or("hot-swap moving a tag outside the rack must fail")?;
    assert!(
        error.to_string().contains("configuração de hardware")
            && error.to_string().contains("I2.0")
            && error.to_string().contains("FALHA"),
        "{error}"
    );
    assert_eq!(sim.machine_project(), &before);

    // The same validation rejects a simulation candidate with a tag outside the rack,
    // which also covers GUI wiring edits validated through Simulation::new.
    let error = Simulation::new(&moved_out)
        .err()
        .ok_or("simulation must reject tags outside the rack")?;
    assert!(
        error.to_string().contains("configuração de hardware")
            && error.to_string().contains("I2.0"),
        "{error}"
    );

    // Moving the tag inside the installed channels is accepted.
    let mut moved_in = project.clone();
    moved_in.tags.insert("FALHA".into(), "I0.7".into());
    sim.hot_swap(&moved_in)?;
    assert_eq!(
        sim.machine_project().tags.get("FALHA").map(String::as_str),
        Some("I0.7")
    );
    assert!(sim.machine_project().validate_hardware().is_ok());
    Ok(())
}

#[test]
fn hot_swap_refuses_hardware_change_and_conversion_checks_target_profile() -> Result {
    let mut project = Project::free("Conversão", "iec")?;
    project.set_hardware(
        HardwareConfig::new()
            .with_module(HardwareModule::new(1, "di8"))
            .with_module(HardwareModule::new(2, "do4")),
    )?;
    let mut changed = project.clone();
    changed.set_hardware(
        HardwareConfig::new()
            .with_module(HardwareModule::new(1, "di8").with_filter(2, 10))
            .with_module(HardwareModule::new(2, "do4")),
    )?;
    let mut sim = Simulation::new(&project)?;
    sim.mode(Mode::Run)?;
    let error = sim
        .hot_swap(&changed)
        .err()
        .ok_or("hardware change must be refused")?;
    assert!(
        error.to_string().contains("configuração de hardware"),
        "{error}"
    );
    assert_eq!(sim.machine_project().hardware, project.hardware);
    sim.hot_swap(&project)?;

    let mut analog = Project::free("Analógico", "iec")?;
    analog.set_hardware(HardwareConfig::new().with_module(HardwareModule::new(1, "ai4")))?;
    let converted = analog.converted(Profile::builtin("siemens")?)?;
    assert_eq!(converted.hardware, analog.hardware);
    let error = analog
        .converted(Profile::builtin("clic")?)
        .err()
        .ok_or("clic has only two analog inputs")?;
    assert!(error.to_string().contains("entradas analógicas"), "{error}");
    Ok(())
}
