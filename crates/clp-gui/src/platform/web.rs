use super::{Import, Kind, Profile, Project, Selection};
use clp_scenario::{Error, Report};
use std::path::PathBuf;
use wasm_bindgen::prelude::*;

pub const OPEN_LABEL: &str = "Abrir projeto .clpsim…    Ctrl+O";

#[wasm_bindgen(module = "/web/files.js")]
extern "C" {
    #[wasm_bindgen(catch)]
    async fn pick(extension: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    fn download(name: &str, bytes: &[u8]) -> Result<(), JsValue>;
}

pub fn select(kind: Kind, ctx: &eframe::egui::Context) -> Selection {
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = ctx.clone();
    wasm_bindgen_futures::spawn_local(async move {
        let ext = match kind {
            Kind::Project => "clpsim,ron",
            Kind::Ladder => "ld",
            Kind::Profile => "toml",
        };
        let result = match pick(ext).await {
            Ok(value) if value.is_null() => return,
            Ok(value) => value
                .as_string()
                .ok_or_else(|| "Arquivo inválido".to_owned())
                .and_then(|text| match kind {
                    Kind::Project => Project::parse_clpsim(&text)
                        .map(|p| Import::Project(Box::new(p), None))
                        .map_err(|e| e.to_string()),
                    Kind::Profile => Profile::parse(&text)
                        .map(|p| Import::Profile(Box::new(p)))
                        .map_err(|e| e.to_string()),
                    Kind::Ladder => Ok(Import::Ladder(text)),
                }),
            Err(_) => Err("Não foi possível ler o arquivo. Use UTF-8 e até 16 MiB.".into()),
        };
        let _ = tx.send(result);
        ctx.request_repaint();
    });
    rx
}

fn offer(name: &str, bytes: &[u8]) -> clp_scenario::Result<()> {
    download(name, bytes).map_err(|_| Error::Invalid("Não foi possível iniciar o download".into()))
}

pub fn export(extension: &str, text: &str) -> clp_scenario::Result<Option<PathBuf>> {
    offer(&format!("projeto.{extension}"), text.as_bytes())?;
    Ok(None)
}

#[derive(Default)]
struct TraceBuffer(Vec<u8>);

impl std::io::Write for TraceBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.0.len() + bytes.len() > 16 * 1024 * 1024 {
            return Err(std::io::Error::other(
                "CSV acima de 16 MiB. Exporte pela CLI.",
            ));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub fn trace(project: &Project) -> clp_scenario::Result<Option<Report>> {
    let scenario = project.scenario()?;
    scenario.validate()?;
    if scenario.duration_ms / scenario.scan_ms.min(scenario.step_ms) > 100_000 {
        return Err(Error::Invalid(
            "Cenário longo demais para a web. Exporte o CSV pela CLI.".into(),
        ));
    }
    let mut data = TraceBuffer::default();
    let report = clp_scenario::run(project, &mut data)?;
    offer("trace.csv", &data.0)?;
    Ok(Some(report))
}

pub fn save_project(
    project: &Project,
    _: Option<PathBuf>,
) -> clp_scenario::Result<Option<PathBuf>> {
    // A browser cannot confirm a completed download or overwrite the original.
    export("clpsim", &project.to_clpsim()?)
}

pub(super) const PROGRESS_KEY: &str = "clpsim.progress.v1";
pub(super) const DRAFT_KEY: &str = "clpsim.draft.v1";

pub(super) use eframe::web::storage::local_storage_get as read;

/// Unlike eframe's set_string, set_item reports quota and permission errors.
pub(super) fn write(key: &str, value: &str) -> std::io::Result<()> {
    let storage = eframe::web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .ok_or_else(|| std::io::Error::other("Armazenamento do navegador indisponível"))?;
    storage.set_item(key, value).map_err(|_| {
        std::io::Error::other(
            "O navegador não pôde salvar os dados. Verifique o espaço e as permissões do site.",
        )
    })
}

// No native configuration or session files in the browser.
pub fn config_dir() -> Option<PathBuf> {
    None
}
pub fn data_dir() -> Option<PathBuf> {
    None
}
