use clp_core::{Address, Area, Mode, Plc, Value};
use clp_ladder::{Diagram, Tags, compile};
use clp_profiles::Profile;
use criterion::{Criterion, criterion_group, criterion_main};
use std::{hint::black_box, time::Duration};

fn program() -> Result<Plc, Box<dyn std::error::Error>> {
    let mut profile = Profile::builtin("siemens")?;
    profile.memory.markers = 1_000;
    let mut source = String::new();
    for index in 0..1_000 {
        let marker = profile.format(Address::new(Area::Marker, index));
        source.push_str(&format!(
            "{{ NO(I0.0) | NO({marker}) }} NC(I0.1) COIL({marker})\n"
        ));
    }
    let diagram = source.parse::<Diagram>()?;
    let compiled = compile(&diagram, &profile, &Tags::new())?;
    assert!(compiled.warnings.is_empty());
    assert_eq!(compiled.program.networks.len(), 1_000);
    let mut plc = Plc::new(&profile.memory, compiled.program, profile.timing(10))?;
    plc.set_mode(Mode::Run)?;
    let start = Address::new(Area::Input, 0);
    plc.memory.set_input(start, Value::Bool(true))?;
    plc.scan()?;
    plc.memory.set_input(start, Value::Bool(false))?;
    Ok(plc)
}

fn scan(c: &mut Criterion) {
    let mut plc = program().unwrap_or_else(|error| panic!("{error}"));
    c.bench_function("scan_1000_seal_in_rungs", |b| {
        b.iter(|| {
            black_box(&mut plc)
                .scan()
                .unwrap_or_else(|error| panic!("{error}"))
        })
    });
}

criterion_group! {
    name = scans;
    config = Criterion::default().sample_size(50).warm_up_time(Duration::from_secs(1))
        .measurement_time(Duration::from_secs(4));
    targets = scan
}
criterion_main!(scans);
