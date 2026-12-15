//! Cross-platform packaging commands, run from the workspace root.
use anyhow::{Context, Result, ensure};
use std::{env, fs, path::PathBuf, process::Command};

fn main() -> Result<()> {
    ensure!(env::args().skip(1).eq(["web"]), "Uso: cargo xtask web");
    let target = PathBuf::from("target");
    let output = target.join("web");
    let status = Command::new(env!("CARGO"))
        .args([
            "build",
            "--locked",
            "-p",
            "clp-gui",
            "--release",
            "--target",
            "wasm32-unknown-unknown",
            "--target-dir",
        ])
        .arg(&target)
        .status()?;
    ensure!(status.success(), "Falha ao compilar clp-gui para a web");
    let status = Command::new("wasm-bindgen")
        .args(["--target", "web", "--out-name", "clpsim", "--out-dir"])
        .arg(&output)
        .arg(target.join("wasm32-unknown-unknown/release/clp-gui.wasm"))
        .status()
        .context("Instale o wasm-bindgen-cli indicado no README")?;
    ensure!(status.success(), "Falha ao gerar o módulo JavaScript");
    fs::copy("crates/clp-gui/web/index.html", output.join("index.html"))?;
    Ok(())
}
