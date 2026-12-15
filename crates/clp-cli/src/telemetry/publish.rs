//! MQTT client loop. Credentials only come from the environment, never from arguments or files.
use super::{payload, topic};
use anyhow::{Context, Result};
use clp_core::Mode;
use clp_scenario::{Event, Project, Simulation};
use rumqttc::{AsyncClient, MqttOptions, QoS};
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::time::MissedTickBehavior;

pub const USER_VAR: &str = "CLPSIM_MQTT_USER";
pub const PASSWORD_VAR: &str = "CLPSIM_MQTT_PASSWORD";

pub struct Options {
    pub host: String,
    pub port: u16,
    pub prefix: String,
    pub client_id: String,
    /// Publish once every this many scans.
    pub every: u64,
    pub play: bool,
    pub user: Option<String>,
    pub password: Option<String>,
    /// Stop after this many messages; `None` runs until Ctrl+C.
    pub limit: Option<u64>,
}

impl Options {
    /// Reads the credentials from `CLPSIM_MQTT_USER` and `CLPSIM_MQTT_PASSWORD`.
    pub fn credentials_from_env(&mut self) {
        self.user = std::env::var(USER_VAR).ok().filter(|v| !v.is_empty());
        self.password = std::env::var(PASSWORD_VAR).ok().filter(|v| !v.is_empty());
    }

    fn is_local(&self) -> bool {
        self.host == "localhost"
            || self
                .host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    }
}

/// Publishes until Ctrl+C or `limit` messages; returns how many were queued.
pub fn run(project: &Project, options: &Options) -> Result<u64> {
    anyhow::ensure!(options.every > 0, "--every precisa ser maior que zero");
    // This build has no TLS, so a password would cross the network in clear text.
    anyhow::ensure!(
        options.password.is_none() || options.is_local(),
        "Esta versão não usa TLS: com {PASSWORD_VAR} só é permitido um broker local"
    );
    let scenario = project.scenario()?;
    let mut sim = Simulation::new(project)?;
    for warning in &sim.warnings {
        eprintln!("Aviso: {warning}");
    }
    sim.mode(Mode::Run)?;
    let mut events = if options.play {
        scenario.events.clone()
    } else {
        vec![]
    };
    events.sort_by_key(|event| event.at_ms);
    let mut events: VecDeque<Event> = events.into();
    let topic = topic(&options.prefix, &scenario.plant);
    let mut mqtt = MqttOptions::new(&options.client_id, &options.host, options.port);
    mqtt.set_keep_alive(Duration::from_secs(30));
    if let Some(user) = &options.user {
        mqtt.set_credentials(user, options.password.as_deref().unwrap_or_default());
    }
    let period = Duration::from_millis(scenario.scan_ms);
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let (client, mut link) = AsyncClient::new(mqtt, 32);
            println!(
                "MQTT · {}:{} · {topic} · a cada {} scans · Ctrl+C para encerrar",
                options.host, options.port, options.every
            );
            let closing = Arc::new(AtomicBool::new(false));
            let pump = tokio::spawn({
                let closing = Arc::clone(&closing);
                async move {
                    let mut announced = false;
                    loop {
                        match link.poll().await {
                            Ok(_) => announced = false,
                            Err(_) if closing.load(Ordering::Relaxed) => break,
                            Err(error) => {
                                if !announced {
                                    eprintln!("MQTT: {error}; tentando de novo");
                                    announced = true;
                                }
                                tokio::time::sleep(Duration::from_secs(1)).await;
                            }
                        }
                    }
                }
            });
            // Wall time only paces the publishing; each tick advances the virtual clock.
            let mut timer = tokio::time::interval(period);
            timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
            let (mut scans, mut sent) = (0_u64, 0_u64);
            let finished = loop {
                tokio::select! {
                    _ = timer.tick() => {
                        while let Some(event) = events.front()
                            && event.at_ms <= sim.next_scan_ms
                        {
                            sim.scheduled_event(event)?;
                            events.pop_front();
                        }
                        sim.tick(false)?;
                        scans += 1;
                        if scans % options.every == 0 {
                            let text = payload(&sim, &scenario.plant);
                            // A full queue drops the sample: a slow broker never slows the simulation.
                            if client.try_publish(&topic, QoS::AtMostOnce, false, text).is_ok() {
                                sent += 1;
                            }
                            if options.limit.is_some_and(|limit| sent >= limit) {
                                break true;
                            }
                        }
                    }
                    result = tokio::signal::ctrl_c() => {
                        result?;
                        break false;
                    }
                }
            };
            closing.store(true, Ordering::Relaxed);
            if finished {
                client
                    .disconnect()
                    .await
                    .context("Falha ao encerrar o MQTT")?;
                // The loop sends the queued messages before the disconnect.
                let _ = tokio::time::timeout(Duration::from_secs(5), pump).await;
            }
            Ok(sent)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use clp_scenario::LESSONS;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn varint(stream: &mut impl Read) -> Result<usize> {
        let (mut value, mut shift) = (0, 0);
        loop {
            let mut byte = [0];
            stream.read_exact(&mut byte)?;
            value |= usize::from(byte[0] & 0x7f) << shift;
            if byte[0] & 0x80 == 0 {
                return Ok(value);
            }
            shift += 7;
        }
    }

    /// Minimal broker: accepts one client and returns every PUBLISH as (topic, payload).
    fn broker(listener: TcpListener) -> Result<Vec<(String, String)>> {
        let (mut stream, _) = listener.accept()?;
        let mut messages = vec![];
        loop {
            let mut kind = [0];
            if stream.read_exact(&mut kind).is_err() {
                return Ok(messages);
            }
            let length = varint(&mut stream)?;
            let mut body = vec![0; length];
            stream.read_exact(&mut body)?;
            match kind[0] >> 4 {
                1 => stream.write_all(&[0x20, 2, 0, 0])?,
                3 => {
                    let size = usize::from(u16::from_be_bytes([body[0], body[1]]));
                    messages.push((
                        String::from_utf8(body[2..2 + size].to_vec())?,
                        String::from_utf8(body[2 + size..].to_vec())?,
                    ));
                }
                14 => return Ok(messages),
                _ => {}
            }
        }
    }

    fn options(port: u16) -> Options {
        Options {
            host: "127.0.0.1".into(),
            port,
            prefix: "clpsim".into(),
            client_id: "clpsim-test".into(),
            every: 10,
            play: false,
            user: None,
            password: None,
            limit: Some(3),
        }
    }

    #[test]
    fn publishes_plant_telemetry_to_a_local_broker() -> Result<()> {
        let project = LESSONS
            .iter()
            .find(|item| item.id == "tank")
            .context("lesson")?
            .project()?;
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let server = std::thread::spawn(move || broker(listener));
        assert_eq!(run(&project, &options(port))?, 3);
        let messages = server
            .join()
            .map_err(|_| anyhow::anyhow!("broker thread"))??;
        assert_eq!(messages.len(), 3);
        assert!(messages.iter().all(|(t, _)| t == "clpsim/tank/telemetry"));
        assert!(messages[0].1.contains("\"volume\":"));
        assert!(messages[0].1.contains("\"t_ms\":"));
        Ok(())
    }

    #[test]
    fn refuses_a_password_for_a_remote_broker() -> Result<()> {
        let project = LESSONS
            .iter()
            .find(|item| item.id == "tank")
            .context("lesson")?
            .project()?;
        let mut remote = options(1883);
        remote.host = "broker.example.org".into();
        remote.password = Some("secret".into());
        let error = run(&project, &remote).err().context("must fail")?;
        assert!(error.to_string().contains("TLS"));
        Ok(())
    }
}
