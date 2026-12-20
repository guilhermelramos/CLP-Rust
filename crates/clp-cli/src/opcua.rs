//! OPC UA binary server for the virtual PLC.
//!
//! Exposes the project's scalar tags over UA-TCP (`SecurityPolicy#None` with
//! anonymous identity) for OPC UA clients on the laboratory network. Reads are
//! always available; `--write` also enables writes to command and memory tags,
//! keeping outputs and plant sensors protected. See
//! `docs/interoperabilidade.md` for the supported services and limits.

mod map;
mod protocol;
mod server;
#[cfg(test)]
mod tests;

use crate::device::Device;
use anyhow::{Context, Result};
use clp_scenario::Project;
use std::{collections::VecDeque, net::SocketAddr, sync::Arc, time::Duration};
use tokio::{
    net::TcpListener,
    time::{MissedTickBehavior, interval},
};

pub(crate) fn serve(project: &Project, address: SocketAddr, write: bool, play: bool) -> Result<()> {
    let scenario = project.scenario()?;
    let device = Arc::new(Device::new(project, write)?);
    let space = {
        let sim = device
            .sim
            .lock()
            .map_err(|_| anyhow::anyhow!("Simulação indisponível"))?;
        map::AddressSpace::build(&sim, write)
    };
    let mut events = if play {
        scenario.events.clone()
    } else {
        Vec::new()
    };
    events.sort_by_key(|event| event.at_ms);
    let mut events = VecDeque::from(events);
    let period = Duration::from_millis(scenario.scan_ms);
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let listener = TcpListener::bind(address)
                .await
                .with_context(|| format!("Falha ao abrir a porta OPC UA em {address}"))?;
            let local = listener.local_addr()?;
            let endpoint_url = format!("opc.tcp://{local}");
            println!(
                "OPC UA · {endpoint_url} · {} · {} · Ctrl+C para encerrar",
                scenario.name,
                if write {
                    "leitura e escrita"
                } else {
                    "somente leitura"
                }
            );
            let mut timer = interval(period);
            timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
            timer.tick().await;
            device.tick(&mut events)?;
            let shared = Arc::new(server::Shared::new(
                Arc::clone(&device),
                space,
                protocol::Limits::default(),
                endpoint_url,
            ));
            let scans = async {
                loop {
                    timer.tick().await;
                    device.tick(&mut events)?;
                }
            };
            tokio::select! {
                result = server::serve(listener, shared) => Ok(result?),
                result = scans => result,
                result = tokio::signal::ctrl_c() => Ok(result?),
            }
        })
}
