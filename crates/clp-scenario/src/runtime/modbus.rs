//! Optional Modbus TCP client backend for an external OpenPLC Runtime.
//!
//! The external controller executes the PLC program. This backend advances
//! the clpsim virtual plant and exchanges the field I/O over Modbus TCP:
//! digital outputs come from remote coils (`%QX`), analog outputs from remote
//! holding registers (`%QW`, two IEEE-754 words each); field inputs are
//! written to the configured writable input windows. OpenPLC exposes `%IX`
//! and `%IW` read-only to Modbus clients, so the exchange windows are
//! normally OpenPLC marker segments (`%MX` coils after `%QX`, `%MW` holding
//! registers after `%QW`). The same bounds also address the `clp-cli serve`
//! map directly (coils 1000+ for inputs, holding 4000+ for analog inputs and
//! 3000+ for analog outputs).
use super::backend::{PlcRuntimeBackend, unsupported};
use super::{Error, FrameSnapshot, Result};
use crate::diagnostics::DiagnosticOrigin;
use crate::{DiagnosticCode, Event, Project, Simulation};
use clp_core::{Address, Area, Clock, Mode, Outcome, PhaseOutcome, Value};
use clp_plant::Fault;
use std::{
    collections::BTreeSet,
    net::SocketAddr,
    time::{Duration, Instant},
};
use tokio_modbus::{
    ExceptionCode,
    client::sync::{Context, Reader, Writer, tcp},
    prelude::Slave,
};

const MAX_READ_COILS: usize = 2000;
const MAX_READ_REGISTERS: usize = 125;
const MAX_WRITE_COILS: usize = 1968;
const MAX_WRITE_REGISTERS: usize = 123;
const MAX_WRITE_ANALOG_INPUTS: usize = MAX_WRITE_REGISTERS / 2;

/// Modbus TCP mapping for [`OpenPlcModbusBackend`].
///
/// Addresses are zero-based protocol offsets. Analog values occupy two
/// consecutive 16-bit registers in IEEE-754 big-endian (most significant
/// word first), the same convention used by the clpsim Modbus server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPlcModbusConfig {
    pub address: SocketAddr,
    pub unit_id: u8,
    /// First coil read as remote `%QX` digital output.
    pub output_coils: u16,
    /// First holding register read as remote `%QW` analog output.
    pub output_registers: u16,
    /// First coil written with clpsim field digital inputs.
    pub input_coils: u16,
    /// First holding register written with clpsim field analog inputs.
    pub input_registers: u16,
    pub timeout: Duration,
}

impl OpenPlcModbusConfig {
    /// OpenPLC Runtime mapping: outputs start at coil/register 0 and field
    /// inputs go to writable marker windows starting after the `%QX` and
    /// `%QW` segments (`qx_bits` coils and `qw_words` holding registers).
    pub fn openplc(address: SocketAddr, qx_bits: u16, qw_words: u16) -> Self {
        Self {
            address,
            unit_id: 1,
            output_coils: 0,
            output_registers: 0,
            input_coils: qx_bits,
            input_registers: qw_words,
            timeout: Duration::from_secs(1),
        }
    }

    /// Mapping compatible with the `clp-cli serve` Modbus table: inputs on
    /// coils 1000+, analog inputs on holding 4000+ and analog outputs on 3000+.
    pub fn clpsim_serve(address: SocketAddr) -> Self {
        Self {
            address,
            unit_id: 1,
            output_coils: 0,
            output_registers: 3000,
            input_coils: 1000,
            input_registers: 4000,
            timeout: Duration::from_secs(1),
        }
    }

    /// Explicit mapping with default unit id 1, outputs at 0 and a 1 s timeout.
    pub fn new(address: SocketAddr, input_coils: u16, input_registers: u16) -> Self {
        Self {
            address,
            unit_id: 1,
            output_coils: 0,
            output_registers: 0,
            input_coils,
            input_registers,
            timeout: Duration::from_secs(1),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModbusAddress {
    Coil(u16),
    HoldingRegister(u16),
}

#[derive(Debug, Clone, Copy)]
struct FieldCounts {
    digital_inputs: usize,
    analog_inputs: usize,
    digital_outputs: usize,
    analog_outputs: usize,
}

impl FieldCounts {
    fn from_profile(profile: &clp_profiles::Profile) -> Self {
        Self {
            digital_inputs: profile.memory.count(Area::Input),
            analog_inputs: profile.memory.count(Area::AnalogInput),
            digital_outputs: profile.memory.count(Area::Output),
            analog_outputs: profile.memory.count(Area::AnalogOutput),
        }
    }

    fn input_words(self) -> usize {
        self.analog_inputs.saturating_mul(2)
    }

    fn output_words(self) -> usize {
        self.analog_outputs.saturating_mul(2)
    }
}

/// Modbus TCP client backend that uses clpsim plants and terminals as a
/// virtual field around an external OpenPLC Runtime.
pub struct OpenPlcModbusBackend {
    sim: Simulation,
    config: OpenPlcModbusConfig,
    counts: FieldCounts,
    client: Option<Context>,
    previous_scan_us: Option<u64>,
    /// Input slots refused with `IllegalDataAddress` by the remote server.
    /// They are left to the remote PLC (for example derived plant sensors in
    /// the `clp-cli serve` map) and omitted from later writes.
    refused_coils: BTreeSet<usize>,
    refused_registers: BTreeSet<usize>,
}

impl OpenPlcModbusBackend {
    /// Validates the project and prepares the field exchange. The TCP
    /// connection is opened lazily on the first tick and re-opened after a
    /// communication failure.
    pub fn new(project: &Project, config: OpenPlcModbusConfig) -> Result<Self> {
        let mut sim = Simulation::new(project)?;
        let counts = FieldCounts::from_profile(&sim.profile);
        validate_config(&config, counts)?;
        sim.switch_backend(&format!("OpenPLC Modbus ({})", config.address));
        Ok(Self {
            sim,
            config,
            counts,
            client: None,
            previous_scan_us: None,
            refused_coils: BTreeSet::new(),
            refused_registers: BTreeSet::new(),
        })
    }

    pub fn simulation(&self) -> &Simulation {
        &self.sim
    }

    pub fn config(&self) -> &OpenPlcModbusConfig {
        &self.config
    }

    fn record_metrics(&mut self, elapsed: Duration, period_ms: u64) {
        let elapsed_us = u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX);
        let metrics = &mut self.sim.plc.metrics;
        metrics.last_scan_us = elapsed_us;
        metrics.max_scan_us = metrics.max_scan_us.max(elapsed_us);
        metrics.jitter_us = self
            .previous_scan_us
            .map_or(0, |previous| elapsed_us.abs_diff(previous));
        self.previous_scan_us = Some(elapsed_us);
        if elapsed_us > period_ms.saturating_mul(1_000) {
            metrics.overrun_count = metrics.overrun_count.saturating_add(1);
        }
    }

    fn roundtrip(&mut self, inputs: &[(Address, Value)]) -> Result<(Vec<bool>, Vec<u16>)> {
        let (coils_in, words_in) = encode_inputs(self.counts, inputs)?;
        if self.client.is_none() {
            match tcp::connect_slave_with_timeout(
                self.config.address,
                Slave(self.config.unit_id),
                Some(self.config.timeout),
            ) {
                Ok(client) => self.client = Some(client),
                Err(error) => {
                    let error = modbus_error("conectar", &error);
                    self.record_modbus_failure(&error);
                    return Err(error);
                }
            }
        }
        let config = self.config.clone();
        let counts = self.counts;
        let mut refusals = Vec::new();
        let exchange_result = match self.client.as_mut() {
            Some(client) => exchange(
                client,
                &config,
                counts,
                &coils_in,
                &words_in,
                Refusals {
                    coils: &mut self.refused_coils,
                    registers: &mut self.refused_registers,
                    events: &mut refusals,
                },
            ),
            None => Err(Error::Invalid("OpenPLC Modbus: cliente ausente".into())),
        };
        for refusal in refusals {
            let (label, message) = match refusal {
                ModbusAddress::Coil(address) => (
                    format!("coil {address}"),
                    format!(
                        "Modbus recusou o coil {address} (IllegalDataAddress); endereço ignorado nos próximos scans"
                    ),
                ),
                ModbusAddress::HoldingRegister(address) => (
                    format!("holding register {address}"),
                    format!(
                        "Modbus recusou o holding register {address} (IllegalDataAddress); endereço ignorado nos próximos scans"
                    ),
                ),
            };
            self.sim.record_diagnostic(
                DiagnosticCode::ModbusRefused,
                message,
                DiagnosticOrigin::address(label),
            );
        }
        if let Err(error) = &exchange_result {
            self.client = None;
            self.record_modbus_failure(error);
        }
        exchange_result
    }

    fn record_modbus_failure(&mut self, error: &Error) {
        self.sim.record_diagnostic(
            DiagnosticCode::ModbusError,
            format!("Erro de comunicação Modbus: {error}"),
            DiagnosticOrigin::address(self.config.address.to_string()),
        );
    }

    fn decode_outputs(&self, coils: &[bool], words: &[u16]) -> Result<Vec<(Address, Value)>> {
        if coils.len() != self.counts.digital_outputs || words.len() != self.counts.output_words() {
            return Err(Error::Invalid(
                "OpenPLC Modbus: tamanho da resposta não confere com o perfil".into(),
            ));
        }
        let mut outputs =
            Vec::with_capacity(self.counts.digital_outputs + self.counts.analog_outputs);
        for (index, value) in coils.iter().copied().enumerate() {
            outputs.push((Address::new(Area::Output, index), Value::Bool(value)));
        }
        for index in 0..self.counts.analog_outputs {
            let high = words[index * 2];
            let low = words[index * 2 + 1];
            let value = f32::from_bits((u32::from(high) << 16) | u32::from(low));
            if !value.is_finite() {
                return Err(Error::Invalid(format!(
                    "OpenPLC Modbus: saída analógica {index} não é finita"
                )));
            }
            outputs.push((Address::new(Area::AnalogOutput, index), Value::Real(value)));
        }
        Ok(outputs)
    }
}

impl PlcRuntimeBackend for OpenPlcModbusBackend {
    fn mode(&self) -> Mode {
        self.sim.plc.mode()
    }

    fn set_mode(&mut self, mode: Mode) -> Result<()> {
        self.sim.mode(mode)
    }

    fn pause(&mut self) {
        self.sim.pause();
    }

    fn paused(&self) -> bool {
        self.sim.plc.paused()
    }

    fn phase_active(&self) -> bool {
        self.sim.plc.phase_active()
    }

    fn powered(&self) -> bool {
        self.sim.plant.powered()
    }

    fn period_ms(&self) -> u64 {
        self.sim.plc.timing.period_ms
    }

    fn tick(&mut self, single_step: bool) -> Result<Outcome> {
        if !self.sim.plant.powered() {
            return Ok(Outcome::Idle);
        }
        let previous_mode = self.sim.plc.mode();
        if single_step {
            if previous_mode == Mode::Stop && self.sim.plc.fault().is_none() {
                self.sim.mode(Mode::Run)?;
            } else if previous_mode != Mode::Run {
                return Err(Error::Invalid(
                    "OpenPLC Modbus: passo exige RUN ou STOP sem falha".into(),
                ));
            }
        } else if previous_mode != Mode::Run || self.sim.plc.paused() {
            return Ok(Outcome::Idle);
        }
        let overruns = self.sim.plc.metrics.overrun_count;
        let started = Instant::now();
        let t = self.sim.next_scan_ms;
        self.sim.advance_to(t)?;
        let inputs = self.sim.external_inputs()?;
        let (coils, words) = self.roundtrip(&inputs)?;
        let outputs = match self.decode_outputs(&coils, &words) {
            Ok(outputs) => outputs,
            Err(error) => {
                self.record_modbus_failure(&error);
                return Err(error);
            }
        };
        let period_ms = self.sim.plc.timing.period_ms;
        let clock = Clock {
            scans: self.sim.plc.clock.scans.saturating_add(1),
            now_ms: self.sim.plc.clock.now_ms.saturating_add(period_ms),
        };
        self.sim.external_commit(&outputs, clock)?;
        self.sim.next_scan_ms = self.sim.next_scan_ms.saturating_add(period_ms);
        if single_step {
            self.sim.plc.pause();
        }
        self.record_metrics(started.elapsed(), period_ms);
        if single_step {
            self.sim.note_step(previous_mode);
        }
        self.sim.record_scan_overrun_since(overruns);
        Ok(Outcome::Complete)
    }

    fn step_phase(&mut self) -> Result<PhaseOutcome> {
        unsupported("passo por fases (step_phase) no OpenPLC externo")
    }

    fn force(&mut self, address: Address, value: Option<Value>) -> Result<()> {
        self.sim.force(address, value)
    }

    fn force_with_reason(
        &mut self,
        address: Address,
        value: Option<Value>,
        reason: &str,
    ) -> Result<()> {
        self.sim.force_with_reason(address, value, reason)
    }

    fn clear_forces(&mut self) -> Result<()> {
        self.sim.clear_forces()
    }

    fn set_force_enabled(&mut self, address: Address, enabled: bool) -> Result<()> {
        self.sim.set_force_enabled(address, enabled)
    }

    fn set_all_forces_enabled(&mut self, enabled: bool) -> Result<()> {
        self.sim.set_all_forces_enabled(enabled)
    }

    fn set_force_reason(&mut self, address: Address, reason: &str) -> Result<()> {
        self.sim.set_force_reason(address, reason)
    }

    fn input(&mut self, address: Address, value: Value) -> Result<()> {
        self.sim.input(address, value)
    }

    fn set_control(&mut self, name: &str, value: Value) -> Result<()> {
        self.sim.set_control(name, value)
    }

    fn inject(&mut self, name: &str, fault: Option<Fault>) -> Result<()> {
        self.sim.inject(name, fault)
    }

    fn event(&mut self, event: &Event) -> Result<()> {
        self.sim.event(event)
    }

    fn scheduled_event(&mut self, event: &Event) -> Result<()> {
        self.sim.scheduled_event(event)
    }

    fn restart(&mut self, cold: bool) -> Result<()> {
        self.previous_scan_us = None;
        self.sim.restart(cold)
    }

    fn hot_swap(&mut self, _project: &Project) -> Result<()> {
        let result: Result<()> = unsupported("hot-swap de programa no OpenPLC externo");
        if let Err(error) = &result {
            self.sim.record_hot_swap_refused(&error.to_string());
        }
        result
    }

    fn set_breakpoints(&mut self, _breakpoints: BTreeSet<usize>) -> Result<()> {
        unsupported("breakpoints no OpenPLC externo")
    }

    fn frame(&self, sequence: u64) -> FrameSnapshot {
        FrameSnapshot::capture(&self.sim, sequence)
    }
}

fn validate_config(config: &OpenPlcModbusConfig, counts: FieldCounts) -> Result<()> {
    if config.unit_id == 0 {
        return Err(Error::Invalid(
            "OpenPLC Modbus: unit id 0 é reservado para broadcast".into(),
        ));
    }
    if config.timeout.is_zero() {
        return Err(Error::Invalid(
            "OpenPLC Modbus: o timeout deve ser positivo".into(),
        ));
    }
    validate_span(
        "coils de saída",
        config.output_coils,
        counts.digital_outputs,
    )?;
    validate_span(
        "registradores de saída",
        config.output_registers,
        counts.output_words(),
    )?;
    validate_span(
        "coils de entrada",
        config.input_coils,
        counts.digital_inputs,
    )?;
    validate_span(
        "registradores de entrada",
        config.input_registers,
        counts.input_words(),
    )?;
    if overlaps(
        config.output_coils,
        counts.digital_outputs,
        config.input_coils,
        counts.digital_inputs,
    ) {
        return Err(Error::Invalid(
            "OpenPLC Modbus: as faixas de coils de entrada e saída se sobrepõem".into(),
        ));
    }
    if overlaps(
        config.output_registers,
        counts.output_words(),
        config.input_registers,
        counts.input_words(),
    ) {
        return Err(Error::Invalid(
            "OpenPLC Modbus: as faixas de registradores de entrada e saída se sobrepõem".into(),
        ));
    }
    Ok(())
}

fn validate_span(name: &str, base: u16, count: usize) -> Result<()> {
    if count == 0 {
        return Ok(());
    }
    let end = u32::from(base).saturating_add(u32::try_from(count).unwrap_or(u32::MAX));
    if end > 65_536 {
        return Err(Error::Invalid(format!(
            "OpenPLC Modbus: faixa de {name} excede o endereço 65535"
        )));
    }
    Ok(())
}

fn overlaps(a_base: u16, a_count: usize, b_base: u16, b_count: usize) -> bool {
    if a_count == 0 || b_count == 0 {
        return false;
    }
    let a_end = u32::from(a_base) + a_count as u32;
    let b_end = u32::from(b_base) + b_count as u32;
    u32::from(a_base) < b_end && u32::from(b_base) < a_end
}

fn encode_inputs(
    counts: FieldCounts,
    inputs: &[(Address, Value)],
) -> Result<(Vec<bool>, Vec<u16>)> {
    let mut digital = vec![false; counts.digital_inputs];
    let mut analog = vec![0.0_f32; counts.analog_inputs];
    for &(address, value) in inputs {
        match address.area {
            Area::Input => {
                let slot = digital.get_mut(address.index).ok_or_else(|| {
                    Error::Invalid("OpenPLC Modbus: entrada digital fora da faixa".into())
                })?;
                *slot = value.as_bool()?;
            }
            Area::AnalogInput => {
                let slot = analog.get_mut(address.index).ok_or_else(|| {
                    Error::Invalid("OpenPLC Modbus: entrada analógica fora da faixa".into())
                })?;
                *slot = match value {
                    Value::Real(value) => value,
                    _ => {
                        return Err(Error::Invalid(
                            "OpenPLC Modbus: entrada analógica deve ser REAL".into(),
                        ));
                    }
                };
            }
            _ => {}
        }
    }
    let mut words = Vec::with_capacity(counts.input_words());
    for value in analog {
        let bits = value.to_bits();
        words.push((bits >> 16) as u16);
        words.push(bits as u16);
    }
    Ok((digital, words))
}

struct Refusals<'a> {
    coils: &'a mut BTreeSet<usize>,
    registers: &'a mut BTreeSet<usize>,
    events: &'a mut Vec<ModbusAddress>,
}

fn exchange(
    client: &mut Context,
    config: &OpenPlcModbusConfig,
    counts: FieldCounts,
    coils_in: &[bool],
    words_in: &[u16],
    refusals: Refusals<'_>,
) -> Result<(Vec<bool>, Vec<u16>)> {
    let Refusals {
        coils: refused_coils,
        registers: refused_registers,
        events,
    } = refusals;
    write_coils(client, config.input_coils, coils_in, refused_coils, events)?;
    write_registers(
        client,
        config.input_registers,
        words_in,
        refused_registers,
        events,
    )?;
    let coils = read_coils(client, config.output_coils, counts.digital_outputs)?;
    let words = read_registers(client, config.output_registers, counts.output_words())?;
    Ok((coils, words))
}

fn chunk_address(base: u16, offset: usize) -> Result<u16> {
    let offset = u16::try_from(offset)
        .map_err(|_| Error::Invalid("OpenPLC Modbus: deslocamento excede u16".into()))?;
    base.checked_add(offset)
        .ok_or_else(|| Error::Invalid("OpenPLC Modbus: endereço excede 65535".into()))
}

enum Reply<T> {
    Ok(T),
    Exception(ExceptionCode),
}

fn reply<T>(action: &str, result: tokio_modbus::Result<T>) -> Result<Reply<T>> {
    match result {
        Ok(Ok(value)) => Ok(Reply::Ok(value)),
        Ok(Err(code)) => Ok(Reply::Exception(code)),
        Err(error) => Err(modbus_error(action, &error)),
    }
}

fn exception(action: &str, code: ExceptionCode) -> Error {
    Error::Invalid(format!("OpenPLC Modbus ({action}): exceção {code:?}"))
}

fn call<T>(action: &str, result: tokio_modbus::Result<T>) -> Result<T> {
    match reply(action, result)? {
        Reply::Ok(value) => Ok(value),
        Reply::Exception(code) => Err(exception(action, code)),
    }
}

fn modbus_error(action: &str, error: &dyn std::fmt::Display) -> Error {
    Error::Invalid(format!("OpenPLC Modbus ({action}): {error}"))
}

fn read_coils(client: &mut Context, base: u16, count: usize) -> Result<Vec<bool>> {
    let mut out = Vec::with_capacity(count);
    let mut offset = 0;
    while offset < count {
        let qty = (count - offset).min(MAX_READ_COILS);
        let address = chunk_address(base, offset)?;
        let qty_u16 = u16::try_from(qty)
            .map_err(|_| Error::Invalid("OpenPLC Modbus: quantidade inválida".into()))?;
        let mut part = call("ler coils", client.read_coils(address, qty_u16))?;
        if part.len() != qty {
            return Err(Error::Invalid(
                "OpenPLC Modbus: resposta de coils com tamanho divergente".into(),
            ));
        }
        out.append(&mut part);
        offset += qty;
    }
    Ok(out)
}

fn read_registers(client: &mut Context, base: u16, count: usize) -> Result<Vec<u16>> {
    let mut out = Vec::with_capacity(count);
    let mut offset = 0;
    while offset < count {
        let qty = (count - offset).min(MAX_READ_REGISTERS);
        let address = chunk_address(base, offset)?;
        let qty_u16 = u16::try_from(qty)
            .map_err(|_| Error::Invalid("OpenPLC Modbus: quantidade inválida".into()))?;
        let mut part = call(
            "ler holding registers",
            client.read_holding_registers(address, qty_u16),
        )?;
        if part.len() != qty {
            return Err(Error::Invalid(
                "OpenPLC Modbus: resposta de registradores com tamanho divergente".into(),
            ));
        }
        out.append(&mut part);
        offset += qty;
    }
    Ok(out)
}

fn write_coils(
    client: &mut Context,
    base: u16,
    coils: &[bool],
    refused: &mut BTreeSet<usize>,
    refusals: &mut Vec<ModbusAddress>,
) -> Result<()> {
    let mut start = 0;
    while start < coils.len() {
        if refused.contains(&start) {
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end < coils.len() && end - start < MAX_WRITE_COILS && !refused.contains(&end) {
            end += 1;
        }
        write_coil_block(client, base, coils, refused, refusals, start, end)?;
        start = end;
    }
    Ok(())
}

fn write_coil_block(
    client: &mut Context,
    base: u16,
    coils: &[bool],
    refused: &mut BTreeSet<usize>,
    refusals: &mut Vec<ModbusAddress>,
    start: usize,
    end: usize,
) -> Result<()> {
    let address = chunk_address(base, start)?;
    match reply(
        "escrever coils",
        client.write_multiple_coils(address, &coils[start..end]),
    )? {
        Reply::Ok(()) => Ok(()),
        Reply::Exception(ExceptionCode::IllegalDataAddress) if end - start > 1 => {
            let middle = start + (end - start) / 2;
            write_coil_block(client, base, coils, refused, refusals, start, middle)?;
            write_coil_block(client, base, coils, refused, refusals, middle, end)
        }
        Reply::Exception(ExceptionCode::IllegalDataAddress) => {
            if refused.insert(start) {
                refusals.push(ModbusAddress::Coil(address));
            }
            Ok(())
        }
        Reply::Exception(code) => Err(exception("escrever coils", code)),
    }
}

fn write_registers(
    client: &mut Context,
    base: u16,
    words: &[u16],
    refused: &mut BTreeSet<usize>,
    refusals: &mut Vec<ModbusAddress>,
) -> Result<()> {
    if !words.len().is_multiple_of(2) {
        return Err(Error::Invalid(
            "OpenPLC Modbus: quantidade ímpar de palavras de entrada analógica".into(),
        ));
    }
    let slots = words.len() / 2;
    let mut start = 0;
    while start < slots {
        if refused.contains(&start) {
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end < slots && end - start < MAX_WRITE_ANALOG_INPUTS && !refused.contains(&end) {
            end += 1;
        }
        write_register_block(client, base, words, refused, refusals, start, end)?;
        start = end;
    }
    Ok(())
}

fn write_register_block(
    client: &mut Context,
    base: u16,
    words: &[u16],
    refused: &mut BTreeSet<usize>,
    refusals: &mut Vec<ModbusAddress>,
    start: usize,
    end: usize,
) -> Result<()> {
    let address = chunk_address(base, start * 2)?;
    match reply(
        "escrever holding registers",
        client.write_multiple_registers(address, &words[start * 2..end * 2]),
    )? {
        Reply::Ok(()) => Ok(()),
        Reply::Exception(ExceptionCode::IllegalDataAddress) if end - start > 1 => {
            let middle = start + (end - start) / 2;
            write_register_block(client, base, words, refused, refusals, start, middle)?;
            write_register_block(client, base, words, refused, refusals, middle, end)
        }
        Reply::Exception(ExceptionCode::IllegalDataAddress) => {
            if refused.insert(start) {
                refusals.push(ModbusAddress::HoldingRegister(address));
            }
            Ok(())
        }
        Reply::Exception(code) => Err(exception("escrever holding registers", code)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_is_send() {
        fn assert_send<T: Send>() {}
        assert_send::<OpenPlcModbusBackend>();
    }
}
