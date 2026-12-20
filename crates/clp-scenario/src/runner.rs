use super::{
    AlarmSnapshot, Assertion, AssertionKind, Error, Project, Result, Simulation, Variable,
    assertions::Expr,
};
use clp_core::{Mode, ProcessImage};
use std::{fmt::Write as _, io::Write};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub assertion: Assertion,
    pub passed: bool,
    pub time_ms: u64,
    pub observed: Vec<String>,
}

impl Check {
    /// Hint for a failed check at the given tier (0 is the vaguest); `None` when it passed.
    pub fn hint(&self, level: usize) -> Option<&str> {
        if self.passed {
            None
        } else {
            self.assertion.hint(level)
        }
    }
}

impl std::fmt::Display for Check {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let result = if self.passed { "PASS" } else { "FAIL" };
        let kind = match self.assertion.kind {
            AssertionKind::At => "pontual",
            AssertionKind::Always => "invariante",
            AssertionKind::By => "prazo",
        };
        write!(
            f,
            "{result} · {kind} · {} ms · {}",
            self.time_ms, self.assertion.expr
        )?;
        if !self.passed {
            if !self.observed.is_empty() {
                write!(f, " · observado {}", self.observed.join(", "))?;
            }
            if !self.assertion.message.is_empty() {
                write!(f, " · {}", self.assertion.message)?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub name: String,
    pub checks: Vec<Check>,
    pub warnings: Vec<String>,
    pub samples: u64,
    /// Alarm rows and history at the end of the scenario.
    pub alarms: AlarmSnapshot,
}

impl Report {
    pub fn passed(&self) -> bool {
        self.checks.iter().all(|c| c.passed)
    }
}

struct Monitor {
    assertion: Assertion,
    expr: Expr,
    result: Option<Check>,
}

impl Monitor {
    fn check(&mut self, sim: &Simulation, end: u64) -> Result<()> {
        if self.result.is_some() {
            return Ok(());
        }
        let t = sim.now_ms;
        let deadline = self.assertion.at_ms.unwrap_or(end);
        if self.assertion.kind == AssertionKind::At && t != deadline {
            return Ok(());
        }
        let passed = self.expr.eval(sim)?;
        if (t == deadline)
            || match self.assertion.kind {
                AssertionKind::At => true,
                AssertionKind::By => passed,
                AssertionKind::Always => !passed,
            }
        {
            let mut observed = vec![];
            self.expr.describe(sim, &mut observed)?;
            self.result = Some(Check {
                assertion: self.assertion.clone(),
                passed,
                time_ms: t,
                observed,
            });
        }
        Ok(())
    }
}

struct Trace<'a> {
    writer: &'a mut dyn Write,
    variables: Vec<Variable>,
    row: String,
}

impl<'a> Trace<'a> {
    fn start(writer: &'a mut dyn Write, sim: &Simulation) -> Result<Self> {
        let mut variables = vec![Variable::Powered];
        let mut row = String::from("time_ms,scan,powered");
        let mut column = |name: &str, id: Variable| {
            row.push(',');
            if name.contains([',', '"', '\n', '\r']) {
                row.push('"');
                row.push_str(&name.replace('"', "\"\""));
                row.push('"');
            } else {
                row.push_str(name);
            }
            variables.push(id);
        };
        for a in sim.profile.memory.addresses() {
            column(&sim.profile.format(a), Variable::Address(a));
        }
        let symbols = clp_ladder::symbols(&sim.profile, &sim.tags, &sim.udts)?;
        for name in sim.tags.keys() {
            if let Some(decl) = symbols.arrays.get(name) {
                for index in decl.indices() {
                    let token = format!("{name}[{index}]");
                    column(&format!("tag.{token}"), sim.variable(&token)?);
                }
            } else if let Some(udt) = symbols.udts.get(name) {
                for field in udt.fields.keys() {
                    let token = format!("{name}.{field}");
                    column(&format!("tag.{token}"), sim.variable(&token)?);
                }
            } else {
                column(&format!("tag.{name}"), sim.variable(name)?);
            }
        }
        for name in sim.links.keys() {
            column(&format!("port.{name}"), Variable::Port(name.clone()));
        }
        for name in sim.state.keys() {
            column(&format!("state.{name}"), Variable::State(name.clone()));
        }
        row.push('\n');
        writer.write_all(row.as_bytes())?;
        Ok(Self {
            writer,
            variables,
            row,
        })
    }
    fn record(&mut self, sim: &Simulation) -> Result<()> {
        self.row.clear();
        write!(self.row, "{},{}", sim.now_ms, sim.plc.clock.scans)
            .map_err(|e| Error::Invalid(e.to_string()))?;
        for var in &self.variables {
            let v = if let Variable::Address(a) = var {
                sim.plc.memory.read(*a)?
            } else {
                sim.observe(var)?
            };
            write!(self.row, ",{v}").map_err(|e| Error::Invalid(e.to_string()))?;
        }
        self.row.push('\n');
        self.writer.write_all(self.row.as_bytes())?;
        Ok(())
    }
}

pub fn run(project: &Project, writer: &mut impl Write) -> Result<Report> {
    execute(project, Some(writer))
}
pub fn verify(project: &Project) -> Result<Report> {
    execute(project, None)
}

fn execute(project: &Project, writer: Option<&mut dyn Write>) -> Result<Report> {
    let scenario = project.scenario()?;
    let mut sim = Simulation::new(project)?;
    let mut monitors = Vec::new();
    for assertion in &scenario.assertions {
        monitors.push(Monitor {
            expr: Expr::parse(&assertion.expr, &sim)?,
            assertion: assertion.clone(),
            result: None,
        });
    }
    let mut trace = writer.map(|w| Trace::start(w, &sim)).transpose()?;
    let mut events: Vec<_> = scenario.events.iter().collect();
    events.sort_by_key(|e| e.at_ms);
    let mut events = events.into_iter().peekable();
    let mut samples = 0;
    let mut t = 0;
    sim.mode(Mode::Run)?;
    loop {
        // At equal times: integrate previous outputs, apply events in source
        // order, run the PLC, check assertions and sample the CSV.
        sim.advance_to(t)?;
        while let Some(e) = events.next_if(|e| e.at_ms == t) {
            sim.event(e)?;
        }
        let scanning = t == sim.next_scan_ms;
        if scanning {
            sim.tick(false)?;
        }
        for monitor in &mut monitors {
            monitor.check(&sim, scenario.duration_ms)?;
        }
        if scanning {
            samples += 1;
            if let Some(trace) = &mut trace {
                trace.record(&sim)?;
            }
        }
        if t >= scenario.duration_ms {
            break;
        }
        let mut next = sim
            .next_scan_ms
            .min(scenario.duration_ms)
            .min(sim.plant.time_ms.saturating_add(sim.plant.step_ms));
        if let Some(e) = events.peek() {
            next = next.min(e.at_ms);
        }
        for m in &monitors {
            if let Some(deadline) = m.assertion.at_ms
                && deadline > t
            {
                next = next.min(deadline);
            }
        }
        if next <= t {
            return Err(Error::Invalid(
                "A simulação parou sem concluir o scan".into(),
            ));
        }
        t = next;
    }
    if let Some(trace) = trace {
        trace.writer.flush()?;
    }
    let checks = monitors
        .into_iter()
        .map(|m| {
            m.result.ok_or_else(|| {
                Error::Invalid(format!("Asserção sem avaliação: {}", m.assertion.expr))
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let alarms = sim.alarm_snapshot();
    Ok(Report {
        name: scenario.name.clone(),
        checks,
        warnings: sim.warnings,
        samples,
        alarms,
    })
}
