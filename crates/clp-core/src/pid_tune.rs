//! Deterministic PID tuning helpers.
//!
//! Tuning runs either an open-loop step test (identifies an FOPDT model and
//! applies an IMC/SIMC rule) or a relay-feedback test (measures the ultimate
//! cycle and applies Tyreus-Luyben). Both return recommended PID gains for the
//! PID instruction's `kp`, `ki`, `kd` operands plus the PV and output range in
//! which the estimate is valid. The existing PID instruction is untouched.

use std::f64::consts::PI;
use thiserror::Error;

/// A process the tuner can drive deterministically.
///
/// `step_output` applies an output in percent (`0..=100`) and advances the
/// process by `dt_ms`, returning the measured process value in engineering
/// units. Callers create a fresh process for each experiment.
pub trait TunableProcess {
    fn step_output(&mut self, output: f32, dt_ms: u64) -> f32;
}

/// Recommended gains in the same order as the PID instruction operands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PidGains {
    pub kp: f32,
    pub ki: f32,
    pub kd: f32,
}

/// Range of process values and outputs where the identified model is valid.
///
/// The gains come from a local model around the experiment; repeat the tuning
/// outside this operating range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ValidityRange {
    pub pv_min: f32,
    pub pv_max: f32,
    pub output_min: f32,
    pub output_max: f32,
}

/// First-order plus dead-time model identified from a step response.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FopdtModel {
    /// Process gain in PV engineering units per output percent.
    pub gain: f32,
    pub time_constant_s: f32,
    pub dead_time_s: f32,
}

/// Ultimate gain and period estimated from a relay-feedback limit cycle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UltimateModel {
    /// Ultimate gain in output percent per PV engineering unit.
    pub ultimate_gain: f32,
    pub ultimate_period_s: f32,
}

/// Identified model that produced the suggestion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TunedModel {
    Step(FopdtModel),
    Relay(UltimateModel),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TuneMethod {
    Step,
    Relay,
}

impl TuneMethod {
    pub fn label(self) -> &'static str {
        match self {
            Self::Step => "degrau",
            Self::Relay => "relé",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PidTuning {
    pub method: TuneMethod,
    pub gains: PidGains,
    pub validity: ValidityRange,
    pub model: TunedModel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepConfig {
    /// Output percent held before the step.
    pub base_output: f32,
    /// Positive output step in percent.
    pub step: f32,
    pub dt_ms: u64,
    /// Time spent settling at `base_output` before the step.
    pub settle_ms: u64,
    /// Observation window after the step.
    pub observe_ms: u64,
    /// Minimum absolute PV change that counts as a response.
    pub min_response: f32,
}

impl Default for StepConfig {
    fn default() -> Self {
        Self {
            base_output: 40.0,
            step: 10.0,
            dt_ms: 50,
            settle_ms: 120_000,
            observe_ms: 120_000,
            min_response: 0.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RelayConfig {
    pub setpoint: f32,
    /// Half-width of the relay hysteresis band in PV units.
    pub hysteresis: f32,
    pub output_low: f32,
    pub output_high: f32,
    pub dt_ms: u64,
    pub max_ms: u64,
    /// Complete cycles required after discarding the first transient cycle.
    pub min_cycles: usize,
    pub min_amplitude: f32,
}

impl Default for RelayConfig {
    fn default() -> Self {
        Self {
            setpoint: 50.0,
            hysteresis: 1.0,
            output_low: 20.0,
            output_high: 80.0,
            dt_ms: 50,
            max_ms: 240_000,
            min_cycles: 3,
            min_amplitude: 0.5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Error)]
pub enum TuneError {
    #[error("Configuração de sintonia inválida: {0}")]
    InvalidConfig(String),
    #[error("A planta não respondeu ao degrau: variação de PV {response:.3}")]
    NoResponse { response: f32 },
    #[error("A resposta ao degrau não cruzou os pontos de 28,3% e 63,2%")]
    IncompleteResponse,
    #[error("A planta não sustentou oscilação estável no teste de relé")]
    NoOscillation,
    #[error(
        "O processo não tem atraso ou dinâmica suficiente para o teste de relé; use o método de degrau"
    )]
    RelayNeedsLag,
    #[error("A planta retornou um valor inválido durante o experimento")]
    InvalidReading,
}

fn ensure_output(name: &str, value: f32) -> Result<(), TuneError> {
    if value.is_finite() && (0.0..=100.0).contains(&value) {
        Ok(())
    } else {
        Err(TuneError::InvalidConfig(format!(
            "{name} deve estar entre 0 e 100%"
        )))
    }
}

fn validate_step(config: StepConfig) -> Result<(), TuneError> {
    ensure_output("Saída base", config.base_output)?;
    ensure_output("Degrau", config.step)?;
    if !config.step.is_finite() || config.step <= 0.0 {
        return Err(TuneError::InvalidConfig(
            "O degrau deve ser positivo".into(),
        ));
    }
    if config.base_output + config.step > 100.0 {
        return Err(TuneError::InvalidConfig(
            "Saída base mais degrau excede 100%".into(),
        ));
    }
    if config.dt_ms == 0 || config.settle_ms == 0 || config.observe_ms == 0 {
        return Err(TuneError::InvalidConfig(
            "Período e janelas devem ser positivos".into(),
        ));
    }
    if !config.min_response.is_finite() || config.min_response < 0.0 {
        return Err(TuneError::InvalidConfig("Resposta mínima inválida".into()));
    }
    Ok(())
}

/// Applies Open-loop step response identification and an IMC/SIMC tuning rule.
///
/// The process is held at `base_output` for `settle_ms`, then stepped by
/// `step` percent for `observe_ms`. The 28.3% and 63.2% crossings give an
/// FOPDT model; the tuning rule uses closed-loop time constant
/// `lambda = max(dead_time, 0.25 * time_constant)`. True first-order processes
/// without dead time therefore get zero derivative action.
pub fn tune_step(
    process: &mut dyn TunableProcess,
    config: StepConfig,
) -> Result<PidTuning, TuneError> {
    validate_step(config)?;
    let dt = config.dt_ms;
    let tail = usize::try_from((1000_u64 / dt).max(1)).unwrap_or(1);
    let settle_steps = config.settle_ms.div_ceil(dt);
    let settle_tail = u64::try_from(tail).unwrap_or(1).min(settle_steps);
    let mut pv_sum = 0.0;
    let mut pv_count = 0_u64;
    for index in 0..settle_steps {
        let pv = f64::from(process.step_output(config.base_output, dt));
        if !pv.is_finite() {
            return Err(TuneError::InvalidReading);
        }
        if index >= settle_steps.saturating_sub(settle_tail) {
            pv_sum += pv;
            pv_count += 1;
        }
    }
    let pv_start = pv_sum / pv_count.max(1) as f64;
    let target = config.base_output + config.step;
    let observe_steps = config.observe_ms.div_ceil(dt);
    let mut samples = Vec::with_capacity(usize::try_from(observe_steps).unwrap_or(0) + 1);
    samples.push((0.0, pv_start));
    for index in 1..=observe_steps {
        let pv = f64::from(process.step_output(target, dt));
        if !pv.is_finite() {
            return Err(TuneError::InvalidReading);
        }
        samples.push(((index * dt) as f64, pv));
    }
    let tail_start = samples.len().saturating_sub(tail).max(1);
    let pv_final = samples[tail_start..].iter().map(|&(_, pv)| pv).sum::<f64>()
        / (samples.len() - tail_start).max(1) as f64;
    let delta = pv_final - pv_start;
    if !delta.is_finite() || delta.abs() <= f64::from(config.min_response) {
        return Err(TuneError::NoResponse {
            response: delta as f32,
        });
    }
    let t28 = crossing_ms(&samples, pv_start, delta, 0.283).ok_or(TuneError::IncompleteResponse)?;
    let t63 = crossing_ms(&samples, pv_start, delta, 0.632).ok_or(TuneError::IncompleteResponse)?;
    if !t28.is_finite() || !t63.is_finite() || t63 <= t28 {
        return Err(TuneError::IncompleteResponse);
    }
    let tau_ms = 1.5 * (t63 - t28);
    if !tau_ms.is_finite() || tau_ms <= 0.0 {
        return Err(TuneError::IncompleteResponse);
    }
    let dead_ms = (t63 - tau_ms).max(0.0);
    let gain = delta / f64::from(config.step);
    let tau_s = tau_ms / 1000.0;
    let dead_s = dead_ms / 1000.0;
    let gains = fopdt_gains(gain, tau_s, dead_s)?;
    let pv_values = samples.iter().map(|&(_, pv)| pv);
    let pv_min = pv_values.clone().fold(pv_start, f64::min);
    let pv_max = pv_values.fold(pv_start, f64::max);
    Ok(PidTuning {
        method: TuneMethod::Step,
        gains,
        validity: ValidityRange {
            pv_min: pv_min as f32,
            pv_max: pv_max as f32,
            output_min: config.base_output.min(target),
            output_max: config.base_output.max(target),
        },
        model: TunedModel::Step(FopdtModel {
            gain: gain as f32,
            time_constant_s: tau_s as f32,
            dead_time_s: dead_s as f32,
        }),
    })
}

fn crossing_ms(samples: &[(f64, f64)], start: f64, delta: f64, fraction: f64) -> Option<f64> {
    let normalized = |pv: f64| (pv - start) / delta;
    let mut previous = samples[0];
    for &(time, pv) in &samples[1..] {
        let before = normalized(previous.1);
        let after = normalized(pv);
        if before < fraction && after >= fraction {
            let span = after - before;
            let ratio = if span > 0.0 {
                (fraction - before) / span
            } else {
                0.0
            };
            return Some(previous.0 + ratio * (time - previous.0));
        }
        previous = (time, pv);
    }
    None
}

fn fopdt_gains(gain: f64, tau_s: f64, dead_s: f64) -> Result<PidGains, TuneError> {
    if !gain.is_finite() || gain.abs() < 1e-9 || !tau_s.is_finite() || tau_s <= 0.0 {
        return Err(TuneError::InvalidConfig(
            "Modelo identificado inválido".into(),
        ));
    }
    if !dead_s.is_finite() || dead_s < 0.0 {
        return Err(TuneError::InvalidConfig(
            "Atraso identificado inválido".into(),
        ));
    }
    let lambda = dead_s.max(0.25 * tau_s);
    let kp = tau_s / (gain * (lambda + dead_s));
    let ti = tau_s.min(4.0 * (lambda + dead_s));
    let ki = kp / ti;
    Ok(PidGains {
        kp: kp as f32,
        ki: ki as f32,
        kd: 0.0,
    })
}

fn validate_relay(config: RelayConfig) -> Result<(), TuneError> {
    ensure_output("Saída baixa", config.output_low)?;
    ensure_output("Saída alta", config.output_high)?;
    if !config.output_high.is_finite() || config.output_high <= config.output_low {
        return Err(TuneError::InvalidConfig(
            "A saída alta do relé deve superar a baixa".into(),
        ));
    }
    if !config.setpoint.is_finite() || !config.hysteresis.is_finite() || config.hysteresis <= 0.0 {
        return Err(TuneError::InvalidConfig(
            "Setpoint ou histerese inválidos".into(),
        ));
    }
    if config.dt_ms == 0 || config.max_ms < config.dt_ms.saturating_mul(4) {
        return Err(TuneError::InvalidConfig(
            "Período ou duração do relé inválidos".into(),
        ));
    }
    if config.min_cycles < 2 {
        return Err(TuneError::InvalidConfig(
            "O teste de relé exige pelo menos dois ciclos".into(),
        ));
    }
    if !config.min_amplitude.is_finite() || config.min_amplitude < 0.0 {
        return Err(TuneError::InvalidConfig("Amplitude mínima inválida".into()));
    }
    Ok(())
}

struct Cycle {
    period_ms: f64,
    pv_min: f64,
    pv_max: f64,
}

impl Cycle {
    fn amplitude(&self) -> f64 {
        (self.pv_max - self.pv_min) * 0.5
    }
}

/// Runs a relay-feedback limit-cycle test and applies Tyreus-Luyben PID rules.
///
/// The relay drives the process between `output_low` and `output_high`, switching
/// around `setpoint` with `hysteresis`. The method assumes a direct-acting
/// process with enough lag or dead time to sustain an oscillation whose
/// amplitude exceeds the hysteresis band. First-order plants are rejected with
/// [`TuneError::RelayNeedsLag`]; use [`tune_step`] for those.
pub fn tune_relay(
    process: &mut dyn TunableProcess,
    config: RelayConfig,
) -> Result<PidTuning, TuneError> {
    validate_relay(config)?;
    let dt = config.dt_ms;
    let setpoint = f64::from(config.setpoint);
    let hysteresis = f64::from(config.hysteresis);
    let low = f64::from(config.output_low);
    let high = f64::from(config.output_high);
    let first = f64::from(process.step_output(config.output_low, dt));
    if !first.is_finite() {
        return Err(TuneError::InvalidReading);
    }
    let mut pv = first;
    let mut t = dt;
    let mut output = if pv <= setpoint { high } else { low };
    let mut relay_high = output >= high;
    let mut samples = vec![(0_u64, pv)];
    let mut starts = Vec::new();
    while t < config.max_ms {
        let switched = if relay_high && pv >= setpoint + hysteresis {
            output = low;
            relay_high = false;
            Some(false)
        } else if !relay_high && pv <= setpoint - hysteresis {
            output = high;
            relay_high = true;
            Some(true)
        } else {
            None
        };
        if switched == Some(true) {
            starts.push(t);
        }
        pv = f64::from(process.step_output(output as f32, dt));
        if !pv.is_finite() {
            return Err(TuneError::InvalidReading);
        }
        t = t.saturating_add(dt);
        samples.push((t, pv));
    }
    if starts.len() < config.min_cycles + 2 {
        return Err(TuneError::NoOscillation);
    }
    let mut cycles = Vec::new();
    let windows = starts.windows(2).skip(1);
    for window in windows {
        let (begin, end) = (window[0], window[1]);
        let first_index = samples.partition_point(|&(time, _)| time < begin);
        let last_index = samples.partition_point(|&(time, _)| time <= end);
        if first_index >= last_index {
            continue;
        }
        let slice = &samples[first_index..last_index];
        let pv_min = slice
            .iter()
            .map(|&(_, value)| value)
            .fold(f64::INFINITY, f64::min);
        let pv_max = slice
            .iter()
            .map(|&(_, value)| value)
            .fold(f64::NEG_INFINITY, f64::max);
        cycles.push(Cycle {
            period_ms: (end - begin) as f64,
            pv_min,
            pv_max,
        });
    }
    if cycles.len() < config.min_cycles {
        return Err(TuneError::NoOscillation);
    }
    let cycles = &cycles[cycles.len() - config.min_cycles.min(cycles.len())..];
    let period_avg = cycles.iter().map(|c| c.period_ms).sum::<f64>() / cycles.len() as f64;
    let amplitude_avg = cycles.iter().map(Cycle::amplitude).sum::<f64>() / cycles.len() as f64;
    if period_avg <= 0.0 || !amplitude_avg.is_finite() {
        return Err(TuneError::NoOscillation);
    }
    for cycle in cycles {
        let period_error = (cycle.period_ms - period_avg).abs() / period_avg;
        let amplitude_error = (cycle.amplitude() - amplitude_avg).abs() / amplitude_avg.max(1e-9);
        if period_error > 0.25 || amplitude_error > 0.25 {
            return Err(TuneError::NoOscillation);
        }
    }
    if amplitude_avg < f64::from(config.min_amplitude) || amplitude_avg <= hysteresis * 1.25 {
        return Err(TuneError::RelayNeedsLag);
    }
    let relay_half = (high - low) * 0.5;
    let ku = 4.0 * relay_half / (PI * amplitude_avg);
    let pu_s = period_avg / 1000.0;
    // Tyreus-Luyben PID: Kp = Ku / 2.2, Ti = 2.2 Pu, Td = Pu / 6.3.
    let kp = ku / 2.2;
    let ki = kp / (2.2 * pu_s);
    let kd = kp * (pu_s / 6.3);
    let pv_min = cycles
        .iter()
        .map(|c| c.pv_min)
        .fold(f64::INFINITY, f64::min);
    let pv_max = cycles
        .iter()
        .map(|c| c.pv_max)
        .fold(f64::NEG_INFINITY, f64::max);
    Ok(PidTuning {
        method: TuneMethod::Relay,
        gains: PidGains {
            kp: kp as f32,
            ki: ki as f32,
            kd: kd as f32,
        },
        validity: ValidityRange {
            pv_min: pv_min as f32,
            pv_max: pv_max as f32,
            output_min: config.output_low,
            output_max: config.output_high,
        },
        model: TunedModel::Relay(UltimateModel {
            ultimate_gain: ku as f32,
            ultimate_period_s: pu_s as f32,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FirstOrder {
        pv: f64,
        gain: f64,
        tau_s: f64,
    }

    impl FirstOrder {
        fn new(pv: f64, gain: f64, tau_s: f64) -> Self {
            Self { pv, gain, tau_s }
        }
    }

    impl TunableProcess for FirstOrder {
        fn step_output(&mut self, output: f32, dt_ms: u64) -> f32 {
            let dt = dt_ms as f64 * 0.001;
            let target = f64::from(output) * self.gain;
            let alpha = 1.0 - libm::exp(-dt / self.tau_s);
            self.pv += (target - self.pv) * alpha;
            self.pv as f32
        }
    }

    struct ThirdOrder {
        stages: [f64; 3],
        tau_s: f64,
    }

    impl TunableProcess for ThirdOrder {
        fn step_output(&mut self, output: f32, dt_ms: u64) -> f32 {
            let dt = dt_ms as f64 * 0.001;
            let alpha = 1.0 - libm::exp(-dt / self.tau_s);
            let mut input = f64::from(output);
            for stage in &mut self.stages {
                *stage += (input - *stage) * alpha;
                input = *stage;
            }
            input as f32
        }
    }

    #[test]
    fn step_test_identifies_first_order_plant_and_suggests_gains() -> Result<(), TuneError> {
        let mut plant = FirstOrder::new(0.0, 2.0, 8.0);
        let config = StepConfig {
            base_output: 40.0,
            step: 10.0,
            dt_ms: 50,
            settle_ms: 60_000,
            observe_ms: 60_000,
            min_response: 0.5,
        };
        let tuning = tune_step(&mut plant, config)?;
        let TunedModel::Step(model) = tuning.model else {
            return Err(TuneError::InvalidConfig("esperado modelo FOPDT".into()));
        };
        assert!(model.gain > 1.9 && model.gain < 2.1, "{model:?}");
        assert!(
            model.time_constant_s > 7.5 && model.time_constant_s < 8.5,
            "{model:?}"
        );
        assert!(model.dead_time_s < 0.2, "{model:?}");
        assert!(
            tuning.gains.kp > 1.8 && tuning.gains.kp < 2.2,
            "{:?}",
            tuning.gains
        );
        assert!(
            tuning.gains.ki > 0.22 && tuning.gains.ki < 0.28,
            "{:?}",
            tuning.gains
        );
        assert_eq!(tuning.gains.kd, 0.0);
        assert!(tuning.validity.pv_min <= 80.5 && tuning.validity.pv_max >= 99.5);
        assert_eq!(tuning.validity.output_min, 40.0);
        assert_eq!(tuning.validity.output_max, 50.0);
        Ok(())
    }

    #[test]
    fn short_observation_window_excludes_the_initial_sample() -> Result<(), TuneError> {
        let mut plant = FirstOrder::new(0.0, 2.0, 0.02);
        let config = StepConfig {
            base_output: 40.0,
            step: 10.0,
            dt_ms: 50,
            settle_ms: 1_000,
            observe_ms: 400,
            min_response: 0.5,
        };
        let tuning = tune_step(&mut plant, config)?;
        let TunedModel::Step(model) = tuning.model else {
            return Err(TuneError::InvalidConfig("esperado modelo FOPDT".into()));
        };
        // The whole observation tail is shorter than one second, so keeping
        // the pre-step sample would bias the final PV and underestimate gain.
        assert!(model.gain > 1.9 && model.gain < 2.05, "{model:?}");
        Ok(())
    }

    #[test]
    fn step_test_rejects_no_response_and_bad_configuration() -> Result<(), TuneError> {
        let mut flat = FirstOrder::new(0.0, 0.0, 1.0);
        let config = StepConfig {
            settle_ms: 1000,
            observe_ms: 1000,
            ..StepConfig::default()
        };
        assert!(matches!(
            tune_step(&mut flat, config),
            Err(TuneError::NoResponse { .. })
        ));
        let bad = StepConfig {
            step: 0.0,
            ..config
        };
        assert!(matches!(
            tune_step(&mut flat, bad),
            Err(TuneError::InvalidConfig(_))
        ));
        let overflow = StepConfig {
            base_output: 95.0,
            step: 10.0,
            ..config
        };
        assert!(matches!(
            tune_step(&mut flat, overflow),
            Err(TuneError::InvalidConfig(_))
        ));
        Ok(())
    }

    #[test]
    fn step_test_handles_reverse_acting_process() -> Result<(), TuneError> {
        let mut plant = FirstOrder::new(0.0, -1.5, 4.0);
        let config = StepConfig {
            base_output: 50.0,
            step: 10.0,
            dt_ms: 20,
            settle_ms: 40_000,
            observe_ms: 40_000,
            min_response: 0.5,
        };
        let tuning = tune_step(&mut plant, config)?;
        assert!(tuning.gains.kp < 0.0, "{:?}", tuning.gains);
        assert!(tuning.gains.ki < 0.0, "{:?}", tuning.gains);
        let TunedModel::Step(model) = tuning.model else {
            return Err(TuneError::InvalidConfig("esperado modelo FOPDT".into()));
        };
        assert!(model.gain < 0.0, "{model:?}");
        Ok(())
    }

    #[test]
    fn relay_test_measures_third_order_ultimate_cycle() -> Result<(), TuneError> {
        let mut plant = ThirdOrder {
            stages: [0.0; 3],
            tau_s: 1.0,
        };
        let config = RelayConfig {
            setpoint: 50.0,
            hysteresis: 0.2,
            output_low: 0.0,
            output_high: 100.0,
            dt_ms: 20,
            max_ms: 120_000,
            min_cycles: 3,
            min_amplitude: 1.0,
        };
        let tuning = tune_relay(&mut plant, config)?;
        let TunedModel::Relay(model) = tuning.model else {
            return Err(TuneError::InvalidConfig("esperado modelo de relé".into()));
        };
        // G(s) = 1/(s+1)^3 has phase -180 deg at omega = sqrt(3),
        // magnitude 1/8, ultimate gain 8 and period 2*pi/sqrt(3) = 3.63 s.
        assert!(
            model.ultimate_gain > 6.5 && model.ultimate_gain < 9.5,
            "{model:?}"
        );
        assert!(
            model.ultimate_period_s > 3.2 && model.ultimate_period_s < 4.2,
            "{model:?}"
        );
        assert!(tuning.gains.kp > 0.0 && tuning.gains.ki > 0.0 && tuning.gains.kd > 0.0);
        assert!(tuning.validity.pv_min < 50.0 && tuning.validity.pv_max > 50.0);
        assert_eq!(tuning.validity.output_min, 0.0);
        assert_eq!(tuning.validity.output_max, 100.0);
        Ok(())
    }

    #[test]
    fn relay_test_rejects_first_order_plant_without_lag() -> Result<(), TuneError> {
        let mut plant = FirstOrder::new(50.0, 2.0, 5.0);
        let config = RelayConfig {
            setpoint: 50.0,
            hysteresis: 1.0,
            output_low: 0.0,
            output_high: 100.0,
            dt_ms: 10,
            max_ms: 120_000,
            min_cycles: 2,
            min_amplitude: 0.5,
        };
        assert!(matches!(
            tune_relay(&mut plant, config),
            Err(TuneError::RelayNeedsLag | TuneError::NoOscillation)
        ));
        Ok(())
    }
}
