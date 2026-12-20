//! Editing a free I/O panel: devices come with addresses already picked from the profile.
use super::{Error, FREE, IoElement, IoPanel, Project, Result};
use clp_core::{Address, Area, DataType};
use clp_ladder::{literal, resolve_typed};
use clp_plant::{Direction, PortSpec};
use std::collections::BTreeSet;

/// Where a signal lives in the PLC image: sensors and commands feed inputs, actuators read outputs.
fn area_of(port: &PortSpec) -> Area {
    match (port.direction, port.kind) {
        (Direction::Actuator, DataType::Real) => Area::AnalogOutput,
        (Direction::Actuator, _) => Area::Output,
        (_, DataType::Real) => Area::AnalogInput,
        _ => Area::Input,
    }
}

fn area_label(area: Area) -> &'static str {
    match area {
        Area::Input => "entradas digitais",
        Area::Output => "saídas digitais",
        Area::AnalogInput => "entradas analógicas",
        _ => "saídas analógicas",
    }
}

impl Project {
    fn panel_mut(&mut self) -> Result<&mut IoPanel> {
        let free = self.scenario()?.plant == FREE;
        match (&mut self.panel, free) {
            (Some(panel), true) => Ok(panel),
            _ => Err(Error::Invalid(
                "O projeto não usa painel de E/S livre".into(),
            )),
        }
    }

    /// Addresses already wired, so a new device never lands on one in use.
    fn wired(&self) -> BTreeSet<Address> {
        self.wiring
            .values()
            .filter_map(|token| resolve_typed(&self.profile, &self.tags, &self.udts, token).ok())
            .collect()
    }

    /// Addresses named by tags other than `except`: in use even when nothing is wired to them.
    fn tag_addresses(&self, except: &BTreeSet<String>) -> BTreeSet<Address> {
        self.tags
            .iter()
            .filter(|(name, _)| !except.contains(*name))
            .filter_map(|(_, token)| {
                resolve_typed(&self.profile, &self.tags, &self.udts, token).ok()
            })
            .collect()
    }

    /// The active scenario keeps a copy of the tags and the wiring: keep it equal to the project's,
    /// as a saved and reopened project would have it.
    fn sync_active_copies(&mut self) {
        if let Some(scenario) = self.scenarios.get_mut(self.active) {
            scenario.tags.clone_from(&self.tags);
            scenario.wiring.clone_from(&self.wiring);
        }
    }

    /// Add a device, wire each of its signals to the first free address of the right area and
    /// create a tag per signal. Returns `(signal, address)` pairs. Nothing changes on error.
    pub fn add_io(&mut self, element: IoElement) -> Result<Vec<(String, String)>> {
        let mut panel = self.panel_mut()?.clone();
        panel.elements.push(element.clone());
        panel.validate()?;
        // The tags of this device's own signals are left out: they keep the address they have.
        let own: BTreeSet<String> = element
            .ports()
            .iter()
            .map(|port| port.name.to_ascii_uppercase())
            .collect();
        let mut taken = self.wired();
        taken.extend(self.tag_addresses(&own));
        let mut wiring = self.wiring.clone();
        let mut tags = self.tags.clone();
        let mut assigned = vec![];
        for port in element.ports() {
            let tag = port.name.to_ascii_uppercase();
            if literal(&tag).is_some() || self.profile.address(&tag).is_ok() {
                return Err(Error::Invalid(format!(
                    "O nome '{}' se confunde com um endereço ou valor do perfil; escolha outro",
                    port.name
                )));
            }
            let area = area_of(&port);
            let capacity = self.hardware_capacity(area);
            // A tag that already exists keeps its address, so the program and the wiring agree.
            let address = if let Some(existing) = tags.get(&tag) {
                let address = resolve_typed(&self.profile, &tags, &self.udts, existing)?;
                if address.area != area || taken.contains(&address) {
                    return Err(Error::Invalid(format!(
                        "A etiqueta {tag} já existe e aponta para {existing}, que não serve para '{}'; escolha outro nome",
                        port.name
                    )));
                }
                if !self.hardware_allows(address) {
                    return Err(Error::Invalid(format!(
                        "O endereço {existing} da etiqueta {tag} não pertence à configuração de hardware"
                    )));
                }
                address
            } else if capacity == 0 {
                let message = if self.hardware.is_some() {
                    format!(
                        "A configuração de hardware não tem {} para '{}'",
                        area_label(area),
                        port.name
                    )
                } else {
                    format!(
                        "O perfil {} não tem {} para '{}'",
                        self.profile.name,
                        area_label(area),
                        port.name
                    )
                };
                return Err(Error::Invalid(message));
            } else {
                (0..capacity)
                    .map(|index| Address::new(area, index))
                    .find(|a| !taken.contains(a))
                    .ok_or_else(|| {
                        if self.hardware.is_some() {
                            Error::Invalid(format!(
                                "A configuração de hardware não tem mais endereços livres ({}) para '{}'",
                                area_label(area),
                                port.name
                            ))
                        } else {
                            Error::Invalid(format!(
                                "O perfil {} não tem mais endereços livres ({}) para '{}'",
                                self.profile.name,
                                area_label(area),
                                port.name
                            ))
                        }
                    })?
            };
            let token = self.profile.format(address);
            taken.insert(address);
            tags.entry(tag).or_insert_with(|| token.clone());
            wiring.insert(port.name.clone(), token.clone());
            assigned.push((port.name, token));
        }
        self.wiring = wiring;
        self.tags = tags;
        *self.panel_mut()? = panel;
        self.sync_active_copies();
        Ok(assigned)
    }

    /// Remove a device with its wiring and every tag that names one of its addresses, whatever the
    /// tag is called now (it may have been renamed), so the addresses are free for the next device.
    pub fn remove_io(&mut self, name: &str) -> Result<()> {
        let panel = self.panel_mut()?;
        let at = panel
            .elements
            .iter()
            .position(|e| e.name == name)
            .ok_or_else(|| Error::Invalid(format!("Dispositivo '{name}' não existe")))?;
        let element = panel.elements.remove(at);
        let freed: BTreeSet<Address> = element
            .ports()
            .iter()
            .filter_map(|port| self.wiring.remove(&port.name))
            .filter_map(|token| resolve_typed(&self.profile, &self.tags, &self.udts, &token).ok())
            .collect();
        let orphans: Vec<String> = self
            .tags
            .iter()
            .filter(|(_, token)| {
                resolve_typed(&self.profile, &self.tags, &self.udts, token)
                    .is_ok_and(|address| freed.contains(&address))
            })
            .map(|(tag, _)| tag.clone())
            .collect();
        let removed: BTreeSet<String> = orphans.iter().cloned().collect();
        for tag in orphans {
            self.tags.remove(&tag);
            self.tag_meta.remove(&tag);
        }
        self.forget_recipe_tags(&removed);
        self.sync_active_copies();
        Ok(())
    }

    /// Point a signal at another address or tag, checking that it exists, fits the signal and is free.
    pub fn rewire(&mut self, port: &str, token: &str) -> Result<()> {
        let spec = self
            .panel_mut()?
            .ports()
            .into_iter()
            .find(|p| p.name == port)
            .ok_or_else(|| Error::Invalid(format!("Sinal '{port}' não existe")))?;
        let address = resolve_typed(&self.profile, &self.tags, &self.udts, token)?;
        let fits = address.area.kind() == spec.kind
            && if spec.direction == Direction::Actuator {
                address.area.is_output()
            } else {
                address.area.is_input()
            };
        if !fits {
            return Err(Error::Invalid(format!(
                "Fiação incompatível: {port} → {token}"
            )));
        }
        if !self.hardware_allows(address) {
            return Err(Error::Invalid(format!(
                "{token} não pertence à configuração de hardware"
            )));
        }
        let others: BTreeSet<_> = self
            .wiring
            .iter()
            .filter(|(name, _)| name.as_str() != port)
            .filter_map(|(_, t)| resolve_typed(&self.profile, &self.tags, &self.udts, t).ok())
            .collect();
        let own_tag = BTreeSet::from([port.to_ascii_uppercase()]);
        if others.contains(&address) || self.tag_addresses(&own_tag).contains(&address) {
            return Err(Error::Invalid(format!(
                "{token} já está ligado a outro sinal"
            )));
        }
        // The signal's own tag follows the wiring, so the program keeps reading the same device.
        let tag = port.to_ascii_uppercase();
        let previous = self
            .wiring
            .get(port)
            .and_then(|t| resolve_typed(&self.profile, &self.tags, &self.udts, t).ok());
        let follows = self
            .tags
            .get(&tag)
            .map(|t| resolve_typed(&self.profile, &self.tags, &self.udts, t).ok())
            .is_none_or(|current| current.is_some() && current == previous);
        let formatted = self.profile.format(address);
        if follows {
            self.tags.insert(tag, formatted.clone());
        }
        self.wiring.insert(port.into(), formatted);
        self.sync_active_copies();
        Ok(())
    }
}
