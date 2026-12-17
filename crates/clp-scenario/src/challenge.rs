//! Programming challenges: a statement, a list of requirements and hidden tests.
//!
//! A challenge reuses the plant, wiring and tags of a bundled lesson (`base`) and starts from an
//! empty program. Each requirement is a self-contained scenario (events, assertions and duration)
//! that is run against the student's project. The student sees the requirement text, never the
//! hidden scenario. Hidden expressions only read `port.*`, `state.*` and `powered`, so they work
//! on every profile and with any tag names.
use crate::{
    Assertion, Error, Event, IoElement, LESSONS, Project, Result, Scenario, Wiring, verify,
};
use clp_ladder::{Diagram, program_metrics_with_udts};
use clp_profiles::Profile;
use serde::Deserialize;

/// One testable sentence of the statement.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Requirement {
    /// Shown to the student, for example "STOP desliga o motor".
    pub text: String,
    /// Tiered hints, from the vaguest to the one closest to the solution.
    #[serde(default)]
    pub hints: Vec<String>,
    pub duration_ms: u64,
    #[serde(default)]
    pub events: Vec<Event>,
    pub assertions: Vec<Assertion>,
}

/// The parsed `examples/challenges/<id>.toml`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub title: String,
    pub statement: String,
    /// Id of the lesson that provides the plant, wiring, tags and timing. Exactly one of `base`
    /// and `devices` is set.
    #[serde(default)]
    pub base: Option<String>,
    /// Devices of a free I/O panel, wired and tagged automatically, for challenges that are not
    /// tied to a bundled plant.
    #[serde(default)]
    pub devices: Vec<IoElement>,
    /// Instruction count of the reference solution plus a small tolerance, for the third star.
    pub par_instructions: usize,
    pub requirements: Vec<Requirement>,
}

impl Spec {
    pub fn parse(source: &str) -> Result<Self> {
        let spec: Self = toml::from_str(source).map_err(|e| Error::Invalid(e.to_string()))?;
        if spec.base.is_some() == !spec.devices.is_empty() {
            return Err(Error::Invalid(
                "O desafio precisa de uma aula-base ou de dispositivos, só um dos dois".into(),
            ));
        }
        if spec.requirements.is_empty() || spec.par_instructions == 0 {
            return Err(Error::Invalid(
                "O desafio precisa de requisitos e de um limite de instruções".into(),
            ));
        }
        Ok(spec)
    }

    /// Hint for a requirement at a tier, where 0 is the vaguest. Tiers past the last repeat it.
    pub fn hint(&self, requirement: usize, level: usize) -> Option<&str> {
        let hints = &self.requirements.get(requirement)?.hints;
        hints
            .get(level.min(hints.len().checked_sub(1)?))
            .map(String::as_str)
    }

    /// How many hint tiers a requirement has.
    pub fn hint_levels(&self, requirement: usize) -> usize {
        self.requirements
            .get(requirement)
            .map_or(0, |r| r.hints.len())
    }
}

/// Result of one requirement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequirementResult {
    pub text: String,
    pub passed: bool,
    /// Virtual time of the first failed check, to point at the moment that went wrong.
    pub failed_at_ms: Option<u64>,
}

/// Result of grading a project against a challenge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub requirements: Vec<RequirementResult>,
    /// Why the program could not run (syntax, compilation or wiring); no requirement passes then.
    pub error: Option<String>,
    pub instructions: usize,
    pub duplicate_coils: usize,
    /// 0 when a requirement fails, otherwise 1..=3.
    pub stars: u8,
    pub feedback: String,
}

impl Outcome {
    pub fn passed(&self) -> usize {
        self.requirements.iter().filter(|r| r.passed).count()
    }

    pub fn solved(&self) -> bool {
        self.error.is_none() && self.requirements.iter().all(|r| r.passed)
    }
}

/// A challenge bundled with the program, so the GUI and the CLI work outside the source tree.
pub struct Challenge {
    pub id: &'static str,
    pub spec: &'static str,
    pub solution: &'static str,
}

macro_rules! challenge {
    ($id:literal) => {
        Challenge {
            id: $id,
            spec: include_str!(concat!("../../../examples/challenges/", $id, ".toml")),
            solution: include_str!(concat!("../../../examples/challenges/", $id, ".ld")),
        }
    };
}

pub const CHALLENGES: &[Challenge] = &[
    challenge!("partida_direta"),
    challenge!("estrela_triangulo"),
    challenge!("semaforo"),
    challenge!("esteira_contagem"),
    challenge!("reversao"),
    challenge!("partida_sequencial"),
    challenge!("alarme_reconhecimento"),
    challenge!("dosagem_tempo"),
];

impl Challenge {
    pub fn find(id: &str) -> Option<&'static Self> {
        CHALLENGES.iter().find(|c| c.id == id)
    }

    pub fn spec(&self) -> Result<Spec> {
        Spec::parse(self.spec)
    }

    /// The project the challenge starts from, in the profile of the lesson or in IEC for panels.
    fn base_project(spec: &Spec) -> Result<Project> {
        if let Some(id) = &spec.base {
            return LESSONS
                .iter()
                .find(|l| l.id == *id)
                .ok_or_else(|| Error::Invalid(format!("Lição base '{id}' não encontrada")))?
                .project();
        }
        let mut project = Project::free(&spec.title, "iec")?;
        for device in &spec.devices {
            project.add_io(device.clone())?;
        }
        Ok(project)
    }

    fn project(&self, program: Diagram, profile: Profile) -> Result<Project> {
        let spec = self.spec()?;
        let mut project = Self::base_project(&spec)?;
        project.program = program;
        let scenario = &mut project.scenarios[0];
        scenario.name = spec.title;
        scenario.description = spec.statement;
        scenario.assertions.clear();
        scenario.events.clear();
        project.challenge = Some(self.id.to_owned());
        project.converted(profile)
    }

    /// Empty program with the plant, wiring and tags ready, in a bundled profile.
    /// Fails when the plant needs more addresses than the profile has.
    pub fn starter(&self, profile_id: &str) -> Result<Project> {
        self.starter_in(Profile::builtin(profile_id)?)
    }

    /// Same as [`Self::starter`] for any valid profile, such as one loaded from a file.
    pub fn starter_in(&self, profile: Profile) -> Result<Project> {
        self.project(Diagram::default(), profile)
    }

    /// Reference solution in a bundled profile.
    pub fn solution(&self, profile_id: &str) -> Result<Project> {
        self.project(self.solution.parse()?, Profile::builtin(profile_id)?)
    }

    /// Run every hidden requirement against `project`. `hints_used` counts the hints the student
    /// asked for; it only affects the stars.
    pub fn grade(&self, project: &Project, hints_used: usize) -> Result<Outcome> {
        let spec = self.spec()?;
        let base_project = Self::base_project(&spec)?;
        let base = base_project.scenario()?.clone();
        let student = project.scenario()?;
        if student.plant != base.plant {
            return Err(Error::Invalid(format!(
                "Este projeto usa a planta '{}', mas o desafio é da planta '{}'",
                student.plant, base.plant
            )));
        }
        let metrics = program_metrics_with_udts(
            &project.program,
            &project.profile,
            &project.tags,
            &project.udts,
        );
        let (instructions, duplicate_coils) = metrics
            .as_ref()
            .map_or((0, 0), |m| (m.instructions, m.duplicate_coils));
        let mut requirements = Vec::new();
        let mut error = metrics.err().map(|e| e.to_string());
        for requirement in &spec.requirements {
            let mut result = RequirementResult {
                text: requirement.text.clone(),
                passed: false,
                failed_at_ms: None,
            };
            if error.is_none() {
                match self.run_requirement(project, &base_project, requirement) {
                    Ok(report) => {
                        result.passed = report.passed();
                        result.failed_at_ms = report
                            .checks
                            .iter()
                            .filter(|c| !c.passed)
                            .map(|c| c.time_ms)
                            .min();
                    }
                    Err(e) => error = Some(e.to_string()),
                }
            }
            requirements.push(result);
        }
        if error.is_some() {
            for r in &mut requirements {
                r.passed = false;
                r.failed_at_ms = None;
            }
        }
        let solved = error.is_none() && requirements.iter().all(|r| r.passed);
        let (stars, feedback) = if !solved {
            let done = requirements.iter().filter(|r| r.passed).count();
            (
                0,
                format!("{done}/{} requisitos atendidos.", requirements.len()),
            )
        } else if duplicate_coils > 0 || hints_used > 1 {
            let reason = if duplicate_coils > 0 {
                format!("há {duplicate_coils} bobina(s) duplicada(s)")
            } else {
                format!("foram usadas {hints_used} dicas")
            };
            (
                1,
                format!("1/3 estrelas · Todos os requisitos atendidos, mas {reason}."),
            )
        } else if hints_used > 0 || instructions > spec.par_instructions {
            (
                2,
                format!(
                    "2/3 estrelas · Para a 3ª, resolva sem dicas e com até {} instruções ({instructions} agora).",
                    spec.par_instructions
                ),
            )
        } else {
            (
                3,
                format!(
                    "3/3 estrelas · Sem dicas, com {instructions} instruções e sem bobinas duplicadas."
                ),
            )
        };
        Ok(Outcome {
            requirements,
            error,
            instructions,
            duplicate_coils,
            stars,
            feedback,
        })
    }

    /// Hidden scenario of one requirement, on top of the student's profile, tags and wiring.
    fn run_requirement(
        &self,
        project: &Project,
        base_project: &Project,
        requirement: &Requirement,
    ) -> Result<crate::Report> {
        let student = project.scenario()?;
        let wiring: Wiring = project.wiring.clone();
        let scenario = Scenario {
            name: requirement.text.clone(),
            description: String::new(),
            profile: student.profile.clone(),
            tags: project.tags.clone(),
            wiring,
            retain: Vec::new(),
            duration_ms: requirement.duration_ms,
            events: requirement.events.clone(),
            assertions: requirement.assertions.clone(),
            ..base_project.scenario()?.clone()
        };
        scenario.validate()?;
        let mut hidden = project.clone();
        // The devices belong to the challenge: the student's wiring is what gets tested.
        hidden.panel.clone_from(&base_project.panel);
        hidden.scenarios = vec![scenario];
        hidden.active = 0;
        verify(&hidden)
    }
}
