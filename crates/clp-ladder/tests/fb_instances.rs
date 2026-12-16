//! Internal timer and counter instances of function blocks (T-40).
use clp_core::{Address, Area, Mode, ProcessImage, Value};
use clp_ladder::{Diagram, Tags, compile, diagnose_with_udts};
use clp_profiles::{BUILTINS, Profile};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn tags(pairs: &[(&str, String)]) -> Tags {
    pairs
        .iter()
        .map(|(name, value)| ((*name).into(), value.clone()))
        .collect()
}

#[test]
fn fb_internal_instances_have_own_labeled_slots_in_every_profile_with_fb() -> Result {
    let mut checked = 0;
    for (id, _) in BUILTINS {
        let profile = Profile::builtin(id)?;
        if !profile.instructions.contains("USE") {
            continue;
        }
        checked += 1;
        let timer = profile.format(Address::new(Area::TimerQ, 1));
        let counter = profile.format(Address::new(Area::CounterQ, 0));
        let input0 = profile.format(Address::new(Area::Input, 0));
        let input1 = profile.format(Address::new(Area::Input, 1));
        let output0 = profile.format(Address::new(Area::Output, 0));
        let output1 = profile.format(Address::new(Area::Output, 1));
        let source = format!(
            "USE(U1, Delay, IN1, OUT1)\n\
             USE(U2, Delay, IN2, OUT2)\n\
             FB(Delay, IN, OUT)\n\
             NO(IN) TON({timer}, T#40ms) COIL(OUT)\n\
             END()"
        );
        let diagram: Diagram = source.parse()?;
        let tags = tags(&[
            ("IN1", input0.clone()),
            ("IN2", input1.clone()),
            ("OUT1", output0.clone()),
            ("OUT2", output1.clone()),
        ]);
        let compiled = compile(&diagram, &profile, &tags)?;
        assert_eq!(
            compiled
                .internal_instances
                .iter()
                .map(|(_, label)| label.to_owned())
                .collect::<Vec<_>>(),
            vec![format!("U1.{timer}"), format!("U2.{timer}")],
            "{id}"
        );
        let addresses: Vec<Address> = compiled
            .internal_instances
            .iter()
            .map(|(address, _)| address)
            .collect();
        assert_eq!(addresses.len(), 2, "{id}");
        for address in &addresses {
            assert_eq!(address.area, Area::TimerQ, "{id}");
            assert!(
                address.index >= profile.memory.timers,
                "{id}: hidden slot {address:?} overlaps the visible timer bank"
            );
            assert!(!profile.memory.contains(*address), "{id}");
        }
        assert_ne!(addresses[0], addresses[1], "{id}");
        let label = format!("U1.{timer}");
        let base = compiled
            .internal_instances
            .resolve(&label)
            .ok_or("internal timer label must resolve")?;
        assert_eq!(
            Some(base),
            compiled.internal_instances.iter().next().map(|(a, _)| a),
            "{id}"
        );
        assert_eq!(
            compiled.internal_instances.resolve(&format!("{label}.ET")),
            Some(Address::new(Area::TimerEt, base.index)),
            "{id}"
        );
        assert_eq!(
            compiled
                .internal_instances
                .label(Address::new(Area::TimerEt, base.index)),
            Some(format!("{label}.ET")),
            "{id}"
        );
        assert_eq!(compiled.internal_instances.label(base), Some(label), "{id}");
        assert!(
            !compiled
                .diagnostics
                .iter()
                .any(|d| d.message.contains(&format!("T{}", profile.memory.timers))),
            "{id}: diagnostics leaked a hidden raw address: {:?}",
            compiled.diagnostics
        );

        let mut plc = clp_core::Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
        let in1 = profile.address(&input0)?;
        let out1 = profile.address(&output0)?;
        let out2 = profile.address(&output1)?;
        plc.memory.set_input(in1, Value::Bool(true))?;
        plc.set_mode(Mode::Run)?;
        for _ in 0..12 {
            plc.scan()?;
        }
        assert_eq!(plc.memory.read(out1)?, Value::Bool(true), "{id}");
        assert_eq!(plc.memory.read(out2)?, Value::Bool(false), "{id}");
        assert_eq!(
            plc.memory.read(Address::new(Area::TimerEt, base.index))?,
            Value::Time(40),
            "{id}"
        );
        assert_eq!(
            plc.memory
                .read(Address::new(Area::TimerEt, addresses[1].index))?,
            Value::Time(0),
            "{id}"
        );

        let counter_source = format!(
            "USE(U1, Count, IN1, OUT1)\n\
             USE(U2, Count, IN2, OUT2)\n\
             FB(Count, IN, OUT)\n\
             NO(IN) CTU({counter}, 2) COIL(OUT)\n\
             END()"
        );
        let counter_diagram: Diagram = counter_source.parse()?;
        let counter_compiled = compile(&counter_diagram, &profile, &tags)?;
        let labels: Vec<String> = counter_compiled
            .internal_instances
            .iter()
            .map(|(_, label)| label.to_owned())
            .collect();
        assert_eq!(
            labels,
            vec![format!("U1.{counter}"), format!("U2.{counter}")],
            "{id}"
        );
        assert_eq!(
            counter_compiled
                .internal_instances
                .resolve(&format!("U1.{counter}.CV")),
            counter_compiled
                .internal_instances
                .iter()
                .next()
                .map(|(a, _)| Address::new(Area::CounterCv, a.index)),
            "{id}"
        );
    }
    assert_eq!(
        checked, 4,
        "expected IEC, Siemens, SLC and Mitsubishi with FB/USE"
    );
    Ok(())
}

#[test]
fn duplicate_internal_instance_error_uses_the_readable_label() -> Result {
    let profile = Profile::builtin("siemens")?;
    let diagram: Diagram = "USE(U1, Bad, I0.0, Q0.0)\n\
        FB(Bad, IN, OUT)\n\
        NO(IN) TON(T1, T#10ms)\n\
        NO(IN) TOF(T1, T#10ms) COIL(OUT)\n\
        END()"
        .parse()?;
    let error = compile(&diagram, &profile, &Tags::new())
        .err()
        .ok_or("duplicate internal timer inside one USE must fail")?;
    let text = error.to_string();
    assert!(
        text.contains("Instância U1.T1 já usada em outra instrução"),
        "{text}"
    );
    assert!(!text.contains("T64"), "{text}");
    let diagnostics = diagnose_with_udts(&diagram, &profile, &Tags::new(), &Default::default());
    assert!(
        diagnostics
            .iter()
            .any(|d| d.message.contains("Instância U1.T1 já usada")),
        "{diagnostics:?}"
    );
    assert!(
        diagnostics.iter().all(|d| !d.message.contains("T64")),
        "{diagnostics:?}"
    );
    Ok(())
}

#[test]
fn internal_instance_slots_do_not_overlap_each_other_or_the_main_bank() -> Result {
    let profile = Profile::builtin("siemens")?;
    let diagram: Diagram = "NO(I0.2) TON(T1, T#10ms) COIL(Q0.2)\n\
        USE(U1, Delay, I0.0, Q0.0)\n\
        USE(U2, Delay, I0.1, Q0.1)\n\
        FB(Delay, IN, OUT)\n\
        NO(IN) TON(T1, T#10ms) COIL(OUT)\n\
        END()"
        .parse()?;
    let compiled = compile(&diagram, &profile, &Tags::new())?;
    let main = profile.address("T1")?;
    let labels: Vec<String> = compiled
        .internal_instances
        .iter()
        .map(|(_, label)| label.to_owned())
        .collect();
    assert_eq!(labels, ["U1.T1", "U2.T1"]);
    let hidden: Vec<Address> = compiled
        .internal_instances
        .iter()
        .map(|(address, _)| address)
        .collect();
    assert_ne!(hidden[0], main);
    assert_ne!(hidden[1], main);
    assert_ne!(hidden[0], hidden[1]);
    assert!(compiled.references.get(main).next().is_some());
    for address in hidden {
        assert!(compiled.references.get(address).next().is_some());
    }
    Ok(())
}
