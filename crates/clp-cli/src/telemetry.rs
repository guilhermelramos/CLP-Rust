//! Optional MQTT telemetry. The payload is built from the simulation only, so the same seed
//! publishes the same messages; wall time paces the publishing and never enters the payload.
use clp_core::Value;
use clp_scenario::Simulation;
use std::fmt::Write as _;

mod publish;
pub use publish::{Options, run};

/// Topic for one plant, such as `clpsim/tank/telemetry`.
pub fn topic(prefix: &str, plant: &str) -> String {
    format!("{}/{plant}/telemetry", prefix.trim_matches('/'))
}

fn json_value(value: Value) -> String {
    match value {
        Value::Bool(v) => v.to_string(),
        other => {
            let number = other.as_number();
            if number.is_finite() {
                number.to_string()
            } else {
                "null".into()
            }
        }
    }
}

fn json_map<'a>(entries: impl Iterator<Item = (&'a str, Value)>) -> String {
    let mut out = String::from("{");
    for (i, (key, value)) in entries.enumerate() {
        if i > 0 {
            out.push(',');
        }
        // Keys are port and state names: lowercase ASCII with digits and underscores.
        let _ = write!(out, "\"{key}\":{}", json_value(value));
    }
    out.push('}');
    out
}

/// JSON with the virtual time, the plant state and every wired signal, in a fixed key order.
pub fn payload(sim: &Simulation, plant: &str) -> String {
    let state = json_map(sim.state.iter().map(|(k, v)| (k.as_str(), *v)));
    let signals = json_map(
        sim.links
            .keys()
            .filter_map(|name| Some((name.as_str(), sim.plant.signal(name).ok()?))),
    );
    format!(
        "{{\"t_ms\":{},\"plant\":\"{plant}\",\"state\":{state},\"signals\":{signals}}}",
        sim.now_ms
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use clp_core::Mode;
    use clp_scenario::LESSONS;

    fn run_tank(ticks: usize) -> anyhow::Result<String> {
        let project = LESSONS
            .iter()
            .find(|item| item.id == "tank")
            .ok_or_else(|| anyhow::anyhow!("lesson"))?
            .project()?;
        let mut sim = Simulation::new(&project)?;
        sim.mode(Mode::Run)?;
        for _ in 0..ticks {
            sim.tick(false)?;
        }
        Ok(payload(&sim, "tank"))
    }

    #[test]
    fn topic_has_no_double_slashes() {
        assert_eq!(topic("clpsim/", "tank"), "clpsim/tank/telemetry");
        assert_eq!(topic("/aula/1", "tank"), "aula/1/tank/telemetry");
    }

    #[test]
    fn payload_is_json_with_state_and_signals_and_is_reproducible() -> anyhow::Result<()> {
        let text = run_tank(200)?;
        assert_eq!(text, run_tank(200)?);
        assert!(text.starts_with("{\"t_ms\":"));
        assert!(text.contains("\"state\":{\"inflow\":"));
        assert!(text.contains("\"volume\":"));
        assert!(text.contains("\"low\":"));
        assert!(text.contains("\"pump\":"));
        assert!(!text.contains("NaN"));
        Ok(())
    }
}
