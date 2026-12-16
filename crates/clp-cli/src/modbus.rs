//! Virtual device. Each request sees a single, committed scan.
mod guard;
mod map;
#[cfg(test)]
mod tests;

use anyhow::{Context, Result};
use clp_core::Mode;
use clp_scenario::{Event, Project, Simulation};
use std::{
    collections::VecDeque,
    future::{Ready, ready},
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{net::TcpListener, time::MissedTickBehavior};
use tokio_modbus::{
    ExceptionCode, Request, Response,
    server::{Service, tcp::Server},
};

struct Device {
    sim: Mutex<Simulation>,
    writable: bool,
}

impl Device {
    fn new(project: &Project, writable: bool) -> Result<Self> {
        let mut sim = Simulation::new(project)?;
        for warning in &sim.warnings {
            eprintln!("Aviso: {warning}");
        }
        sim.mode(Mode::Run)?;
        Ok(Self {
            sim: Mutex::new(sim),
            writable,
        })
    }

    fn tick(&self, events: &mut VecDeque<Event>) -> Result<()> {
        let mut sim = self
            .sim
            .lock()
            .map_err(|_| anyhow::anyhow!("Simulação indisponível"))?;
        while let Some(event) = events.front()
            && event.at_ms <= sim.next_scan_ms
        {
            sim.scheduled_event(event)?;
            events.pop_front();
        }
        sim.tick(false)?;
        Ok(())
    }
}

impl Service for Device {
    type Request = Request<'static>;
    type Response = Response;
    type Exception = ExceptionCode;
    type Future = Ready<Result<Response, ExceptionCode>>;

    fn call(&self, request: Self::Request) -> Self::Future {
        ready(
            self.sim
                .lock()
                .map_err(|_| ExceptionCode::ServerDeviceFailure)
                .and_then(|mut sim| map::handle(&mut sim, self.writable, request)),
        )
    }
}

async fn listen(listener: TcpListener, device: Arc<Device>) -> std::io::Result<()> {
    let connect = move |stream, peer| {
        let device = Arc::clone(&device);
        async move {
            let writable = device.writable;
            Ok(Some((device, guard::guarded(stream, peer, writable))))
        }
    };
    Server::new(listener)
        .serve(&connect, |error| eprintln!("Conexão Modbus: {error}"))
        .await
}

pub fn serve(project: &Project, address: SocketAddr, write: bool, play: bool) -> Result<()> {
    let scenario = project.scenario()?;
    let device = Arc::new(Device::new(project, write)?);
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
            let listener = TcpListener::bind(address)
                .await
                .with_context(|| format!("Falha ao abrir a porta Modbus em {address}"))?;
            println!(
                "Modbus TCP · {} · {} · {} · Ctrl+C para encerrar",
                listener.local_addr()?,
                scenario.name,
                if write {
                    "leitura e escrita"
                } else {
                    "somente leitura"
                }
            );
            // Wall time paces requests only. Every tick advances the virtual clock by one period.
            let mut timer = tokio::time::interval(period);
            timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
            timer.tick().await;
            device.tick(&mut events)?;
            let scans = async {
                loop {
                    timer.tick().await;
                    device.tick(&mut events)?;
                }
            };
            tokio::select! {
                result = listen(listener, Arc::clone(&device)) => Ok(result?),
                result = scans => result,
                result = tokio::signal::ctrl_c() => Ok(result?),
            }
        })
}
