//! Deterministic PID tuning on the bundled plants and closed-loop checks.
use clp_core::Mode;
use clp_plant::Variation;
use clp_scenario::pid_tune::{TuneMethod, TuneOptions, TunedModel, loop_preset, tune_pid};
use clp_scenario::{Error, LESSONS, Project, Scenario, Simulation};
use std::error::Error as StdError;

type Result<T = ()> = std::result::Result<T, Box<dyn StdError>>;

fn project_of(id: &str) -> Result<Project> {
    let lesson = LESSONS
        .iter()
        .find(|lesson| lesson.id == id)
        .ok_or("aula ausente")?;
    Ok(lesson.project()?)
}

fn scenario_of(id: &str) -> Result<Scenario> {
    Ok(project_of(id)?.scenario()?.clone())
}

fn closed_loop(id: &str, source: &str, total_ms: u64, from_ms: u64, tag: &str) -> Result<f64> {
    let mut project = project_of(id)?;
    project.program = source.parse()?;
    let mut sim = Simulation::new(&project)?;
    sim.mode(Mode::Run)?;
    let var = sim.variable(tag)?;
    let mut settled_min = f64::INFINITY;
    let mut settled_max = f64::NEG_INFINITY;
    while sim.plant.time_ms < total_ms {
        sim.tick(false)?;
        if sim.plant.time_ms >= from_ms {
            let value = sim.observe(&var)?.as_number();
            settled_min = settled_min.min(value);
            settled_max = settled_max.max(value);
        }
    }
    let value = sim.observe(&var)?.as_number();
    assert!(
        settled_min.is_finite() && settled_max.is_finite() && settled_max - settled_min < 2.0,
        "{id}: regime final oscilou entre {settled_min} e {settled_max}"
    );
    Ok(value)
}

#[test]
fn step_tuning_suggests_gains_with_validity_on_existing_plants() -> Result {
    let oven = scenario_of("oven")?;
    let tuning = tune_pid(
        &oven.plant,
        oven.seed,
        oven.step_ms,
        oven.variation,
        TuneOptions::default(),
    )?;
    assert_eq!(tuning.method, TuneMethod::Step);
    assert_eq!(tuning.gains.kd, 0.0);
    assert!(
        tuning.gains.kp > 1.2 && tuning.gains.kp < 2.5,
        "{:?}",
        tuning.gains
    );
    assert!(
        tuning.gains.ki > 0.12 && tuning.gains.ki < 0.35,
        "{:?}",
        tuning.gains
    );
    let TunedModel::Step(model) = tuning.model else {
        return Err("esperado modelo FOPDT".into());
    };
    assert!(model.gain > 2.0 && model.gain < 2.4, "forno: {model:?}");
    assert!(
        model.time_constant_s > 7.0 && model.time_constant_s < 9.0,
        "forno: {model:?}"
    );
    assert!(model.dead_time_s < 0.5, "forno: {model:?}");
    assert!(tuning.validity.pv_max > 160.0 && tuning.validity.pv_min >= 145.0);
    assert_eq!(tuning.validity.output_min, 56.8);
    assert_eq!(tuning.validity.output_max, 62.8);

    let tank = scenario_of("tank")?;
    let tuning = tune_pid(
        &tank.plant,
        tank.seed,
        tank.step_ms,
        tank.variation,
        TuneOptions::default(),
    )?;
    assert_eq!(tuning.method, TuneMethod::Step);
    assert_eq!(tuning.gains.kd, 0.0);
    assert!(
        tuning.gains.kp > 0.9 && tuning.gains.kp < 2.2,
        "{:?}",
        tuning.gains
    );
    assert!(
        tuning.gains.ki > 0.04 && tuning.gains.ki < 0.12,
        "{:?}",
        tuning.gains
    );
    let TunedModel::Step(model) = tuning.model else {
        return Err("esperado modelo FOPDT".into());
    };
    assert!(model.gain > 2.4 && model.gain < 3.4, "tanque: {model:?}");
    assert!(
        model.time_constant_s > 16.0 && model.time_constant_s < 24.0,
        "tanque: {model:?}"
    );
    assert!(model.dead_time_s < 1.0, "tanque: {model:?}");
    assert!(tuning.validity.pv_min >= 55.0 && tuning.validity.pv_max > 68.0);
    assert_eq!(tuning.validity.output_min, 45.6);
    assert_eq!(tuning.validity.output_max, 49.6);
    Ok(())
}

#[test]
fn clean_step_test_identifies_zero_dead_time_first_order_models() -> Result {
    for id in ["oven", "tank"] {
        let scenario = scenario_of(id)?;
        let tuning = tune_pid(
            &scenario.plant,
            scenario.seed,
            scenario.step_ms,
            Variation::default(),
            TuneOptions::default(),
        )?;
        let TunedModel::Step(model) = tuning.model else {
            return Err(format!("{id}: esperado modelo FOPDT").into());
        };
        assert!(model.dead_time_s < 0.05, "{id}: {model:?}");
        let preset = loop_preset(&scenario.plant).ok_or("preset ausente")?;
        assert!(
            tuning.validity.output_min == preset.base_output
                && tuning.validity.output_max > preset.base_output,
            "{id}: {:?}",
            tuning.validity
        );
        assert!(
            tuning.gains.kp.is_finite()
                && tuning.gains.kp > 0.0
                && tuning.gains.ki.is_finite()
                && tuning.gains.ki > 0.0,
            "{id}: {:?}",
            tuning.gains
        );
    }
    Ok(())
}

#[test]
fn relay_method_rejects_first_order_plants_and_points_to_step() -> Result {
    for id in ["oven", "tank"] {
        let scenario = scenario_of(id)?;
        let result = tune_pid(
            &scenario.plant,
            scenario.seed,
            scenario.step_ms,
            scenario.variation,
            TuneOptions {
                method: TuneMethod::Relay,
                ..TuneOptions::default()
            },
        );
        assert!(
            matches!(
                &result,
                Err(Error::Tune(clp_core::TuneError::RelayNeedsLag))
            ),
            "{id}: {result:?}"
        );
    }
    Ok(())
}

#[test]
fn tuning_rejects_unsupported_plants_and_invalid_experiments() -> Result {
    assert!(loop_preset("motor").is_none());
    let scenario = scenario_of("oven")?;
    assert!(matches!(
        tune_pid(
            "motor",
            scenario.seed,
            scenario.step_ms,
            scenario.variation,
            TuneOptions::default()
        ),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        tune_pid(
            &scenario.plant,
            scenario.seed,
            scenario.step_ms,
            scenario.variation,
            TuneOptions {
                base_output: Some(95.0),
                step: Some(10.0),
                ..TuneOptions::default()
            }
        ),
        Err(Error::Tune(clp_core::TuneError::InvalidConfig(_)))
    ));
    Ok(())
}

#[test]
fn closed_loop_with_suggested_gains_regulates_existing_plants() -> Result {
    let oven = scenario_of("oven")?;
    let oven_tuning = tune_pid(
        &oven.plant,
        oven.seed,
        oven.step_ms,
        oven.variation,
        TuneOptions::default(),
    )?;
    let g = oven_tuning.gains;
    let oven_source = format!(
        "PID(150.0, TEMP, {:.6}, {:.6}, {:.6}, TRUE, 0.0, HEAT)",
        g.kp, g.ki, g.kd
    );
    let oven_value = closed_loop("oven", &oven_source, 90_000, 60_000, "TEMP")?;
    assert!(
        (148.0..=152.0).contains(&oven_value),
        "forno em regime: {oven_value}"
    );

    let tank = scenario_of("tank")?;
    let tank_tuning = tune_pid(
        &tank.plant,
        tank.seed,
        tank.step_ms,
        tank.variation,
        TuneOptions::default(),
    )?;
    let g = tank_tuning.gains;
    let tank_source = format!(
        "NO($ON) COIL(VALVE)\nPID(65.0, LEVEL, {:.6}, {:.6}, {:.6}, TRUE, 0.0, SPEED)",
        g.kp, g.ki, g.kd
    );
    let tank_value = closed_loop("tank", &tank_source, 120_000, 90_000, "LEVEL")?;
    assert!(
        (63.0..=67.0).contains(&tank_value),
        "tanque em regime: {tank_value}"
    );
    Ok(())
}
