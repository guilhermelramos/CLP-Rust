//! Replace completed files only. A failed simulation must leave the old trace usable.
use crate::{Error, Project, Report, Result, run};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};
use tempfile::NamedTempFile;

fn replace<T>(
    path: &Path,
    write: impl FnOnce(&mut BufWriter<&mut File>) -> Result<T>,
) -> Result<T> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_error = |source| Error::File {
        path: path.to_owned(),
        source,
    };
    let mut tmp = NamedTempFile::new_in(parent).map_err(file_error)?;
    let result = {
        let mut writer = BufWriter::new(tmp.as_file_mut());
        let data = write(&mut writer)?;
        writer.flush().map_err(file_error)?;
        data
    };
    tmp.persist(path).map_err(|error| file_error(error.error))?;
    Ok(result)
}

pub fn save_text(path: impl AsRef<Path>, text: &str) -> Result<()> {
    let path = path.as_ref();
    replace(path, |w| {
        w.write_all(text.as_bytes()).map_err(|source| Error::File {
            path: path.to_owned(),
            source,
        })
    })
}

pub fn save_trace(project: &Project, path: impl AsRef<Path>) -> Result<Report> {
    replace(path.as_ref(), |writer| run(project, writer))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LESSONS;
    use std::fs;

    #[test]
    fn failed_export_preserves_the_previous_recording()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("aula com espaços.csv");
        let mut project = LESSONS[0].project()?;
        save_text(&path, "old")?;
        project.scenarios[0].events[1].target = "missing".into();
        assert!(save_trace(&project, &path).is_err());
        assert_eq!(fs::read_to_string(&path)?, "old");
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        save_text(&path, "updated")?;
        assert_eq!(fs::read_to_string(&path)?, "updated");
        Ok(())
    }
}
