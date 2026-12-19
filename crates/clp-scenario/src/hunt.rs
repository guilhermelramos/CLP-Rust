//! Fault-hunting mode: the seed hides one fault in the plant and the student has to name it.
//!
//! Everything depends on the seed and on virtual time only, so the same seed always hides the same
//! fault and the same play always earns the same score.
use crate::{Error, Result, Simulation};
use clp_core::{Address, Value};
use clp_plant::Fault;

/// Points for an instant, perfect answer.
pub const MAX_SCORE: u32 = 1000;
const PER_SECOND: u32 = 5;
const PER_FORCING: u32 = 50;
const PER_WRONG_TRY: u32 = 100;
const FLOOR: u32 = 100;

/// What the student said and how it was scored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub port_ok: bool,
    pub kind_ok: bool,
    pub score: u32,
    pub elapsed_ms: u64,
    pub forcings: u32,
}

impl Verdict {
    pub fn correct(&self) -> bool {
        self.port_ok && self.kind_ok
    }
}

/// A hidden fault together with the counters that feed the score.
#[derive(Debug, Clone)]
pub struct Hunt {
    port: &'static str,
    fault: Fault,
    started_ms: u64,
    forcings: u32,
    wrong_tries: u32,
}

fn splitmix(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

impl Hunt {
    /// Every `(port, fault)` pair the plant accepts, in a stable order.
    ///
    /// `Frozen` is left out so that a seed keeps drawing the same fault it always drew.
    pub fn suspects(sim: &Simulation) -> Vec<(&'static str, Fault)> {
        let mut list = vec![];
        for port in sim.plant.ports() {
            for fault in Fault::PORT_FAULTS {
                if fault != Fault::Frozen && fault.allowed(port) {
                    list.push((port.name, fault));
                }
            }
        }
        list
    }

    /// Draw a fault from `seed`, inject it silently and start the clock.
    ///
    /// Faults already present in `sim` stay there, so call this on a clean simulation.
    pub fn start(sim: &mut Simulation, seed: u64) -> Result<Self> {
        let suspects = Self::suspects(sim);
        let count = suspects.len() as u64;
        let pick = usize::try_from(splitmix(seed) % count.max(1))
            .map_err(|_| Error::Invalid("Sorteio fora da faixa".into()))?;
        let &(port, fault) = suspects
            .get(pick)
            .ok_or_else(|| Error::Invalid("A planta não aceita falhas".into()))?;
        sim.inject(port, Some(fault))?;
        Ok(Self {
            port,
            fault,
            started_ms: sim.now_ms,
            forcings: 0,
            wrong_tries: 0,
        })
    }

    /// Force (or release, with `None`) an address and count the forcing. Releases are free.
    pub fn force(
        &mut self,
        sim: &mut Simulation,
        address: Address,
        value: Option<Value>,
    ) -> Result<()> {
        sim.force_with_reason(address, value, "Caça-falhas")?;
        if value.is_some() {
            self.forcings += 1;
        }
        Ok(())
    }

    pub fn forcings(&self) -> u32 {
        self.forcings
    }

    /// Score an answer. A wrong answer costs points on later tries.
    pub fn answer(&mut self, sim: &Simulation, port: &str, fault: Fault) -> Verdict {
        let elapsed_ms = sim.now_ms.saturating_sub(self.started_ms);
        self.grade(port, fault, elapsed_ms, self.forcings)
    }

    /// Score an answer from recorded numbers, for instance a play log sent by a student.
    pub fn grade(&mut self, port: &str, fault: Fault, elapsed_ms: u64, forcings: u32) -> Verdict {
        Self::score(
            self.port == port,
            self.fault == fault,
            elapsed_ms,
            forcings,
            &mut self.wrong_tries,
        )
    }

    fn score(
        port_ok: bool,
        kind_ok: bool,
        elapsed_ms: u64,
        forcings: u32,
        wrong_tries: &mut u32,
    ) -> Verdict {
        let seconds = u32::try_from(elapsed_ms / 1000).unwrap_or(u32::MAX);
        let cost = seconds
            .saturating_mul(PER_SECOND)
            .saturating_add(forcings.saturating_mul(PER_FORCING))
            .saturating_add(wrong_tries.saturating_mul(PER_WRONG_TRY));
        let base = MAX_SCORE.saturating_sub(cost).max(FLOOR);
        let score = match (port_ok, kind_ok) {
            (true, true) => base,
            (true, false) => base / 2,
            _ => 0,
        };
        if !(port_ok && kind_ok) {
            *wrong_tries += 1;
        }
        Verdict {
            port_ok,
            kind_ok,
            score,
            elapsed_ms,
            forcings,
        }
    }

    /// The hidden answer; show it only after the student has given up or answered.
    pub fn reveal(&self) -> (&'static str, Fault) {
        (self.port, self.fault)
    }
}

/// Parse an answer written as `port:fault`, for example `thermal:stuck_high`.
pub fn parse_answer(text: &str) -> Result<(String, Fault)> {
    let (port, kind) = text
        .split_once(':')
        .ok_or_else(|| Error::Invalid("Use o formato porta:falha, como thermal:overload".into()))?;
    Ok((port.trim().to_owned(), kind.parse()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LESSONS;
    use std::collections::BTreeSet;

    fn motor() -> Result<Simulation> {
        let lesson = LESSONS
            .iter()
            .find(|l| l.id == "motor")
            .ok_or_else(|| Error::Invalid("motor".into()))?;
        Simulation::new(&lesson.project()?)
    }

    #[test]
    fn the_seed_always_hides_the_same_fault_and_covers_many() -> Result<()> {
        let mut seen = BTreeSet::new();
        for seed in 0..64 {
            let (mut a, mut b) = (motor()?, motor()?);
            let first = Hunt::start(&mut a, seed)?.reveal();
            assert_eq!(first, Hunt::start(&mut b, seed)?.reveal());
            assert_eq!(a.plant.faults().len(), 1);
            seen.insert((first.0, first.1.label()));
        }
        assert!(seen.len() >= 6, "{seen:?}");
        Ok(())
    }

    #[test]
    fn score_falls_with_time_forcings_and_wrong_tries() -> Result<()> {
        let mut sim = motor()?;
        let mut hunt = Hunt::start(&mut sim, 7)?;
        let (port, fault) = hunt.reveal();
        let perfect = hunt.clone().answer(&sim, port, fault);
        assert!(perfect.correct());
        assert_eq!(perfect.score, MAX_SCORE);

        let address = Address::new(clp_core::Area::Input, 0);
        hunt.force(&mut sim, address, Some(Value::Bool(true)))?;
        hunt.force(&mut sim, address, None)?;
        assert_eq!(hunt.forcings(), 1, "releasing is free");
        sim.mode(clp_core::Mode::Run)?;
        while sim.now_ms < 10_000 {
            sim.tick(false)?;
        }
        let slow = hunt.clone().answer(&sim, port, fault);
        assert_eq!(slow.score, MAX_SCORE - 10 * PER_SECOND - PER_FORCING);

        let other = Fault::PORT_FAULTS
            .into_iter()
            .find(|f| *f != fault)
            .ok_or_else(|| Error::Invalid("fault".into()))?;
        let half = hunt.answer(&sim, port, other);
        assert!(half.port_ok && !half.kind_ok);
        assert_eq!(half.score, slow.score / 2);
        let nothing = hunt.answer(&sim, "nowhere", other);
        assert_eq!(nothing.score, 0);
        let retry = hunt.answer(&sim, port, fault);
        assert_eq!(retry.score, slow.score - 2 * PER_WRONG_TRY);
        Ok(())
    }

    #[test]
    fn answers_parse_and_reject_nonsense() {
        assert_eq!(
            parse_answer("thermal:Overload").ok(),
            Some(("thermal".into(), Fault::Overload))
        );
        assert!(parse_answer("thermal").is_err());
        assert!(parse_answer("thermal:melted").is_err());
    }
}
