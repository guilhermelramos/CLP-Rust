//! EtherNet/IP explicit-messaging server for the virtual PLC.
//!
//! Listens on TCP 44818 for encapsulated CIP explicit messages (Read Tag and
//! Write Tag by project tag name) and on UDP 44818 for ListIdentity and
//! ListServices discovery. Only localhost is bound by default.
mod map;
mod protocol;
mod server;
#[cfg(test)]
mod tests;

use anyhow::{Context, Result};
use clp_scenario::Project;
use std::{collections::VecDeque, net::SocketAddr, sync::Arc, time::Duration};
use tokio::{
    net::{TcpListener, UdpSocket},
    time::MissedTickBehavior,
};

pub(crate) fn serve(project: &Project, address: SocketAddr, write: bool, play: bool) -> Result<()> {
    let scenario = project.scenario()?;
    let device = Arc::new(crate::device::Device::new(project, write)?);
    let mut events = if play {
        scenario.events.clone()
    } else {
        vec![]
    };
    events.sort_by_key(|event| event.at_ms);
    let mut events = VecDeque::from(events);
    let period = Duration::from_millis(scenario.scan_ms);
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let tcp = TcpListener::bind(address).await.with_context(|| {
                format!("Falha ao abrir a porta EtherNet/IP (TCP) em {address}")
            })?;
            let local = tcp.local_addr()?;
            let udp = UdpSocket::bind(local)
                .await
                .with_context(|| format!("Falha ao abrir a porta EtherNet/IP (UDP) em {local}"))?;
            println!(
                "EtherNet/IP · {} (TCP/UDP) · {} · {} · Ctrl+C para encerrar",
                local,
                scenario.name,
                if write {
                    "leitura e escrita"
                } else {
                    "somente leitura"
                }
            );
            // Wall time paces scans only; requests read the last committed state.
            let mut timer = tokio::time::interval(period);
            timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
            timer.tick().await;
            device.tick(&mut events)?;
            let shared = Arc::new(server::Shared::new(
                Arc::clone(&device),
                protocol::Limits::default(),
            ));
            let scans = async {
                loop {
                    timer.tick().await;
                    device.tick(&mut events)?;
                }
            };
            let network = server::serve(tcp, udp, shared);
            tokio::select! {
                result = network => Ok(result?),
                result = scans => result,
                result = tokio::signal::ctrl_c() => Ok(result?),
            }
        })
}
