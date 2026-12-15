//! "Share experiment": render the current project from the start into a GIF
//! using the same CPU renderer as the documentation snapshots.
use super::*;
use crate::capture::{CaptureError, Renderer};
use std::fs;
use std::{
    io::{BufWriter, Write},
    path::Path,
    sync::mpsc::{self, Receiver},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GifConfig {
    pub width: u16,
    pub height: u16,
    pub fps: u8,
    pub max_ms: u64,
}

impl Default for GifConfig {
    fn default() -> Self {
        Self {
            width: 920,
            height: 620,
            fps: 10,
            max_ms: 6_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShareReport {
    pub frames: usize,
    pub duration_ms: u64,
    pub bytes: u64,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ShareError {
    #[error("Não foi possível gravar o GIF: {0}")]
    Io(#[from] std::io::Error),
    #[error("Falha ao codificar o GIF: {0}")]
    Gif(#[from] gif::EncodingError),
    #[error(transparent)]
    Capture(#[from] CaptureError),
    #[error(transparent)]
    Scenario(#[from] clp_scenario::Error),
    #[error("Opções de GIF inválidas")]
    InvalidOptions,
}

pub(super) enum ShareEvent {
    Progress(usize, usize),
    Finished(Result<ShareReport, ShareError>),
}

pub(super) struct ShareJob {
    pub rx: Receiver<ShareEvent>,
    pub path: PathBuf,
    pub done: usize,
    pub total: usize,
}

/// Encodes a deterministic replay of `project` from t=0 to the scenario
/// duration (capped at `max_ms`) as an animated GIF.
pub(crate) fn render_gif(
    project: &Project,
    path: &Path,
    dark: bool,
    config: GifConfig,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<ShareReport, ShareError> {
    let result = write_gif(project, path, dark, config, progress);
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

fn write_gif(
    project: &Project,
    path: &Path,
    dark: bool,
    config: GifConfig,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<ShareReport, ShareError> {
    if config.fps == 0 || config.fps > 25 || config.max_ms == 0 || config.max_ms > 30_000 {
        return Err(ShareError::InvalidOptions);
    }
    let width = usize::from(config.width);
    let height = usize::from(config.height);
    let mut renderer = Renderer::new(width, height, dark)?;
    let mut app = Workbench::new(project.clone())?;
    app.theme = if dark {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    };
    app.page = Page::Ladder;
    app.sidebar = Sidebar::Plant;
    app.dock = Dock::Trend;
    if app.editor.project.scenario().is_ok() {
        app.play_lesson();
    } else {
        app.mode(Mode::Run);
    }
    let frame_ms = 1000 / u64::from(config.fps);
    let requested = app
        .editor
        .project
        .scenario()
        .map_or(config.max_ms, |s| s.duration_ms);
    let duration_ms = requested.min(config.max_ms);
    let frames = (duration_ms / frame_ms) as usize + 1;
    let delay = u16::try_from((frame_ms / 10).max(1)).unwrap_or(10);

    let mut writer = BufWriter::new(fs::File::create(path)?);
    let mut encoder = gif::Encoder::new(&mut writer, config.width, config.height, &[])?;
    encoder.set_repeat(gif::Repeat::Infinite)?;
    for index in 0..frames {
        let target = index as u64 * frame_ms;
        while app.playing && app.sim.now_ms < target {
            app.scan(false);
        }
        let passes = if index == 0 { 4 } else { 2 };
        let pixels = renderer.render(&mut app, passes)?;
        let mut frame = gif::Frame::from_rgb_speed(config.width, config.height, pixels, 10);
        frame.delay = delay;
        encoder.write_frame(&frame)?;
        progress(index + 1, frames);
    }
    encoder.into_inner()?;
    writer.flush()?;
    let bytes = fs::metadata(path)?.len();
    Ok(ShareReport {
        frames,
        duration_ms: (frames as u64 - 1) * frame_ms,
        bytes,
    })
}

impl Workbench {
    pub(super) fn start_share(&mut self, path: PathBuf, dark: bool) {
        if self.share.is_some() {
            self.log("Aguarde o GIF atual terminar.", true);
            return;
        }
        let project = self.editor.project.clone();
        let worker_path = path.clone();
        let (tx, rx) = mpsc::channel();
        platform::background(move || {
            let result = render_gif(
                &project,
                &worker_path,
                dark,
                GifConfig::default(),
                &mut |done, total| {
                    let _ = tx.send(ShareEvent::Progress(done, total));
                },
            );
            let _ = tx.send(ShareEvent::Finished(result));
        });
        self.share = Some(ShareJob {
            rx,
            path: path.clone(),
            done: 0,
            total: 0,
        });
        self.log(
            format!("Gerando GIF do experimento em {}…", path.display()),
            false,
        );
    }

    pub(super) fn poll_share(&mut self) {
        let Some(job) = self.share.as_mut() else {
            return;
        };
        let mut finished = None;
        while let Ok(event) = job.rx.try_recv() {
            match event {
                ShareEvent::Progress(done, total) => {
                    job.done = done;
                    job.total = total;
                }
                ShareEvent::Finished(result) => finished = Some(result),
            }
        }
        let Some(result) = finished else {
            return;
        };
        let path = self.share.take().map_or_else(PathBuf::new, |job| job.path);
        match result {
            Ok(report) => self.log(
                format!(
                    "GIF salvo em {} · {} quadros · {} KB",
                    path.display(),
                    report.frames,
                    report.bytes.div_ceil(1024)
                ),
                false,
            ),
            Err(error) => self.log(format!("Falha ao gerar GIF: {error}"), true),
        }
    }

    pub(super) fn share_progress(&self) -> Option<(usize, usize)> {
        self.share.as_ref().map(|job| (job.done, job.total))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn project() -> Result<Project, clp_scenario::Error> {
        LESSONS
            .iter()
            .find(|l| l.id == "motor")
            .ok_or_else(|| clp_scenario::Error::Invalid("motor".into()))?
            .project()
    }

    #[test]
    fn gif_is_deterministic_and_has_the_requested_timing() -> TestResult {
        let dir = tempfile::tempdir()?;
        let project = project()?;
        let config = GifConfig {
            width: 360,
            height: 220,
            fps: 5,
            max_ms: 800,
        };
        let first = dir.path().join("a.gif");
        let second = dir.path().join("b.gif");
        let mut calls = Vec::new();
        let report = render_gif(&project, &first, false, config, &mut |done, total| {
            calls.push((done, total));
        })?;
        let mut ignored = |_: usize, _: usize| {};
        render_gif(&project, &second, false, config, &mut ignored)?;
        assert_eq!(report.frames, 5);
        assert_eq!(report.duration_ms, 800);
        assert_eq!(calls, [(1, 5), (2, 5), (3, 5), (4, 5), (5, 5)]);
        let bytes = fs::read(&first)?;
        assert_eq!(bytes, fs::read(&second)?);
        assert_eq!(&bytes[..6], b"GIF89a");
        assert_eq!(u16::from_le_bytes([bytes[6], bytes[7]]), 360);
        assert_eq!(u16::from_le_bytes([bytes[8], bytes[9]]), 220);
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::Indexed);
        let mut decoder = options.read_info(Cursor::new(&bytes))?;
        let mut frames = 0;
        while let Some(frame) = decoder.read_next_frame()? {
            assert_eq!(frame.delay, 20);
            frames += 1;
        }
        assert_eq!(frames, 5);
        Ok(())
    }

    #[test]
    fn invalid_options_are_rejected() -> TestResult {
        let dir = tempfile::tempdir()?;
        let project = project()?;
        let path = dir.path().join("bad.gif");
        let mut ignored = |_: usize, _: usize| {};
        for config in [
            GifConfig {
                fps: 0,
                ..GifConfig::default()
            },
            GifConfig {
                width: 0,
                ..GifConfig::default()
            },
            GifConfig {
                max_ms: 0,
                ..GifConfig::default()
            },
        ] {
            assert!(render_gif(&project, &path, false, config, &mut ignored).is_err());
            assert!(!path.exists());
        }
        Ok(())
    }
}
