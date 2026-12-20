//! PID tuning assistant for the bundled analog plant loops.
//!
//! The assistant drives the plant model directly with a deterministic
//! experiment. It never edits the project or changes the `PID` instruction; it
//! only returns suggested `Kp`, `Ki`, `Kd` and the PV/output range where the
//! estimate is valid.

use crate::{Error, Result};
pub use clp_core::{PidGains, TuneError, TuneMethod, TunedModel, ValidityRange};
use clp_core::{PidTuning, RelayConfig, StepConfig, TunableProcess, Value, tune_relay, tune_step};
use clp_plant::{Engine, Signals, Variation};

const SETTLE_MS: u64 = 120_000;
const OBSERVE_MS: u64 = 120_000;
const RELAY_MAX_MS: u64 = 240_000;

/// Ready-made tuning loop of a bundled plant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoopPreset {
    pub plant: &'static str,
    pub label: &'static str,
    pub pv_port: &'static str,
    pub output_port: &'static str,
    pub pv_unit: &'static str,
    pub setpoint: f32,
    pub base_output: f32,
    pub step: f32,
    pub relay_low: f32,
    pub relay_high: f32,
    pub relay_hysteresis: f32,
}

/// Returns the tuning preset of `oven` (temperature loop) or `tank` (level
/// loop with the drain valve open), or `None` for plants without an analog
/// loop.
pub fn loop_preset(plant: &str) -> Option<LoopPreset> {
    match plant {
        "oven" => Some(LoopPreset {
            plant: "oven",
            label: "Forno",
            pv_port: "temperature",
            output_port: "heat",
            pv_unit: " °C",
            setpoint: 150.0,
            base_output: 56.8,
            step: 6.0,
            relay_low: 20.0,
            relay_high: 80.0,
            relay_hysteresis: 2.0,
        }),
        "tank" => Some(LoopPreset {
            plant: "tank",
            label: "Tanque",
            pv_port: "level",
            output_port: "speed",
            pv_unit: " %",
            setpoint: 65.0,
            base_output: 45.6,
            step: 4.0,
            relay_low: 25.0,
            relay_high: 70.0,
            relay_hysteresis: 1.5,
        }),
        _ => None,
    }
}

/// Optional overrides for [`tune_pid`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TuneOptions {
    pub method: TuneMethod,
    /// Relay setpoint; defaults to the preset setpoint.
    pub setpoint: Option<f32>,
    /// Step baseline output percent; defaults to the preset baseline.
    pub base_output: Option<f32>,
    /// Step amplitude percent; defaults to the preset amplitude.
    pub step: Option<f32>,
}

impl Default for TuneOptions {
    fn default() -> Self {
        Self {
            method: TuneMethod::Step,
            setpoint: None,
            base_output: None,
            step: None,
        }
    }
}

struct PlantProcess {
    engine: Engine,
    plant: &'static str,
    pv_port: &'static str,
    failed: bool,
}

impl PlantProcess {
    fn drive(&mut self, output: f32) -> std::result::Result<(), clp_plant::Error> {
        let mut commands = Signals::new();
        let output = output.clamp(0.0, 100.0);
        match self.plant {
            "oven" => {
                commands.insert("heat".into(), Value::Real(output));
            }
            "tank" => {
                commands.insert("pump".into(), Value::Bool(false));
                commands.insert("valve".into(), Value::Bool(true));
                commands.insert("speed".into(), Value::Real(output));
            }
            _ => {}
        }
        self.engine.drive(&commands)?;
        self.engine.step()
    }
}

impl TunableProcess for PlantProcess {
    fn step_output(&mut self, output: f32, _dt_ms: u64) -> f32 {
        if self.drive(output).is_err() {
            self.failed = true;
            return f32::NAN;
        }
        match self.engine.signal(self.pv_port) {
            Ok(Value::Real(value)) => value,
            _ => {
                self.failed = true;
                f32::NAN
            }
        }
    }
}

/// Runs a deterministic tuning experiment on a bundled plant and returns the
/// suggested gains plus the validity range.
pub fn tune_pid(
    plant: &str,
    seed: u64,
    step_ms: u64,
    variation: Variation,
    options: TuneOptions,
) -> Result<PidTuning> {
    let preset = loop_preset(plant).ok_or_else(|| {
        Error::Invalid(format!(
            "Sintonia de PID disponível para as plantas oven e tank, não '{plant}'"
        ))
    })?;
    let engine = Engine::builtin(plant, seed, step_ms, variation)?;
    let pv_port = engine.port(preset.pv_port)?;
    let pv_span = pv_port.high() - pv_port.low();
    let mut process = PlantProcess {
        engine,
        plant: preset.plant,
        pv_port: preset.pv_port,
        failed: false,
    };
    let result = match options.method {
        TuneMethod::Step => tune_step(
            &mut process,
            StepConfig {
                base_output: options.base_output.unwrap_or(preset.base_output),
                step: options.step.unwrap_or(preset.step),
                dt_ms: step_ms,
                settle_ms: SETTLE_MS,
                observe_ms: OBSERVE_MS,
                min_response: (pv_span * 0.005).max(0.05),
            },
        ),
        TuneMethod::Relay => tune_relay(
            &mut process,
            RelayConfig {
                setpoint: options.setpoint.unwrap_or(preset.setpoint),
                hysteresis: preset.relay_hysteresis,
                output_low: preset.relay_low,
                output_high: preset.relay_high,
                dt_ms: step_ms,
                max_ms: RELAY_MAX_MS,
                min_cycles: 3,
                min_amplitude: preset.relay_hysteresis,
            },
        ),
    };
    if process.failed {
        return Err(Error::Invalid(
            "A simulação da planta falhou durante a sintonia".into(),
        ));
    }
    Ok(result?)
}
