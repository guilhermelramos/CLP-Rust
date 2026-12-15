//! Grade a folder of student programs against one scenario and report the result as CSV.
use crate::{Error, Project, Result, verify};
use clp_ladder::Diagram;
use std::{collections::BTreeSet, fs, path::Path};

pub const CSV_HEADER: &str = "arquivo,aprovadas,total,nota,erro";

/// Result of one student file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grade {
    pub file: String,
    pub passed: usize,
    pub total: usize,
    /// Why the program could not run (syntax, compilation or wiring); the grade is then 0.
    pub error: Option<String>,
}

impl Grade {
    /// Share of passed assertions as a whole percentage, rounded half up.
    pub fn score(&self) -> usize {
        (self.passed * 100 + self.total / 2)
            .checked_div(self.total)
            .unwrap_or(0)
    }

    pub fn csv_row(&self) -> String {
        format!(
            "{},{},{},{},{}",
            field(&self.file),
            self.passed,
            self.total,
            self.score(),
            field(self.error.as_deref().unwrap_or(""))
        )
    }
}

fn field(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!(
            "\"{}\"",
            text.replace('"', "\"\"").replace(['\r', '\n'], " ")
        )
    } else {
        text.to_owned()
    }
}

fn grade_one(base: &Project, total: usize, path: &Path) -> Grade {
    let file = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let outcome = fs::read_to_string(path)
        .map_err(|e| e.to_string())
        .and_then(|text| {
            Diagram::parse_for_profile(&text, &base.profile).map_err(|e| e.to_string())
        })
        .and_then(|program| {
            let mut project = base.clone();
            project.program = program;
            verify(&project).map_err(|e| e.to_string())
        });
    match outcome {
        Ok(report) => Grade {
            file,
            passed: report.checks.iter().filter(|c| c.passed).count(),
            total,
            error: None,
        },
        Err(error) => Grade {
            file,
            passed: 0,
            total,
            error: Some(error),
        },
    }
}

/// Verify every `.ld` file directly inside `folder` against the active scenario of `base`.
/// Files are graded in name order so the CSV is stable.
pub fn grade_folder(folder: &Path, base: &Project) -> Result<Vec<Grade>> {
    let total = base.scenario()?.assertions.len();
    if total == 0 {
        return Err(Error::Invalid(
            "O cenário não tem asserções para pontuar".into(),
        ));
    }
    let entries = fs::read_dir(folder).map_err(|source| Error::File {
        path: folder.to_owned(),
        source,
    })?;
    let mut files = BTreeSet::new();
    for entry in entries {
        let path = entry
            .map_err(|source| Error::File {
                path: folder.to_owned(),
                source,
            })?
            .path();
        if path.is_file()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ld"))
        {
            files.insert(path);
        }
    }
    Ok(files
        .iter()
        .map(|path| grade_one(base, total, path))
        .collect())
}

/// CSV text with a header, one row per file and LF line ends.
pub fn to_csv(grades: &[Grade]) -> String {
    let mut text = format!("{CSV_HEADER}\n");
    for grade in grades {
        text.push_str(&grade.csv_row());
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LESSONS;

    fn base() -> Result<Project> {
        LESSONS
            .iter()
            .find(|l| l.id == "motor")
            .ok_or_else(|| Error::Invalid("motor".into()))?
            .project()
    }

    #[test]
    fn rounds_half_up_and_quotes_csv_fields() {
        let grade = |passed, total| Grade {
            file: "a.ld".into(),
            passed,
            total,
            error: None,
        };
        assert_eq!(grade(1, 8).score(), 13);
        assert_eq!(grade(1, 3).score(), 33);
        assert_eq!(grade(2, 3).score(), 67);
        assert_eq!(grade(0, 0).score(), 0);
        let odd = Grade {
            file: "ana, \"b\".ld".into(),
            passed: 0,
            total: 2,
            error: Some("linha 1\nlinha 2".into()),
        };
        assert_eq!(
            odd.csv_row(),
            "\"ana, \"\"b\"\".ld\",0,2,0,\"linha 1 linha 2\""
        );
    }

    #[test]
    fn grades_a_class_folder_in_name_order() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = base()?;
        let total = base.scenario()?.assertions.len();
        let reference = base.program.to_string();
        fs::write(tmp.path().join("b_ok.ld"), &reference)?;
        fs::write(tmp.path().join("a_empty.ld"), "NO($OFF) COIL(KM)\n")?;
        fs::write(tmp.path().join("c_broken.ld"), "NO(START COIL(KM)\n")?;
        fs::write(tmp.path().join("notes.txt"), "ignored")?;
        let grades = grade_folder(tmp.path(), &base)?;
        let names: Vec<_> = grades.iter().map(|g| g.file.as_str()).collect();
        assert_eq!(names, ["a_empty.ld", "b_ok.ld", "c_broken.ld"]);
        assert_eq!(grades[1].passed, total);
        assert_eq!(grades[1].score(), 100);
        assert!(grades[0].passed < total && grades[0].error.is_none());
        assert_eq!(grades[2].score(), 0);
        assert!(grades[2].error.is_some());
        let csv = to_csv(&grades);
        assert!(csv.starts_with(CSV_HEADER));
        assert!(csv.contains(&format!("b_ok.ld,{total},{total},100,\n")));
        assert!(!csv.contains('\r'));
        assert_eq!(csv, to_csv(&grade_folder(tmp.path(), &base)?));
        Ok(())
    }

    #[test]
    fn a_missing_folder_is_an_error() -> Result<()> {
        assert!(grade_folder(Path::new("/nonexistent/turma"), &base()?).is_err());
        Ok(())
    }
}
