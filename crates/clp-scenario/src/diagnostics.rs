//! Deterministic CPU diagnostic ring buffer.
//!
//! The PLC records operator actions, runtime faults, scan overruns and
//! communication events into a bounded circular buffer owned by the
//! [`crate::Simulation`]. Timestamps come from the deterministic virtual clock
//! (`Clock { now_ms, scans }`), never from wall time, so the same command and
//! scan sequence produces the same buffer contents. The GUI reads a cloned
//! snapshot from the published runtime frame or from `Simulation::diagnostics`
//! without blocking the engine thread.
use clp_core::Clock;
use std::collections::VecDeque;
use std::fmt;

/// How serious a CPU diagnostic event is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagnosticClass {
    Info,
    Warning,
    Fault,
}

impl DiagnosticClass {
    /// Stable lowercase label used by tooling and the future diagnostics panel.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "aviso",
            Self::Fault => "falha",
        }
    }
}

impl fmt::Display for DiagnosticClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Stable code of a CPU diagnostic event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagnosticCode {
    /// RUN/STOP/PROGRAM transition or resume from pause.
    Mode,
    /// Execution paused (PAUSE).
    Pause,
    /// Single-step scan executed (STEP).
    Step,
    /// Watchdog fault in a Ladder/ST network.
    Watchdog,
    /// Arithmetic fault that aborted the scan (Structured Text, #203).
    ArithmeticFault,
    /// Ladder arithmetic flag `$DIV0` or `$OVERFLOW` raised during a scan.
    ArithmeticWarning,
    /// Any other runtime fault that aborted the scan.
    ScanFault,
    /// Real scan duration exceeded the configured period.
    ScanOverrun,
    /// Online edit accepted (hot-swap between scans in RUN).
    HotSwapAccepted,
    /// Online edit/hot-swap refused.
    HotSwapRefused,
    /// Project download accepted into the PLC (between STOP/PROGRAM and the new project).
    DownloadAccepted,
    /// Project download refused (PLC in RUN or invalid project).
    DownloadRefused,
    /// An I/O address was forced to a value.
    ForceOn,
    /// A forced I/O address was released.
    ForceOff,
    /// All active forces were released.
    ForcesCleared,
    /// The engine backend changed (embedded Rust, OpenPLC Modbus, ...).
    BackendChanged,
    /// The remote Modbus server refused an input address (`IllegalDataAddress`).
    ModbusRefused,
    /// Modbus communication failed (connect, protocol or decode error).
    ModbusError,
    /// An alarm object was activated by its boolean tag.
    AlarmActivated,
    /// An alarm object was acknowledged by the operator.
    AlarmAcknowledged,
    /// An alarm condition returned to normal.
    AlarmCleared,
}

impl DiagnosticCode {
    pub const ALL: [Self; 21] = [
        Self::Mode,
        Self::Pause,
        Self::Step,
        Self::Watchdog,
        Self::ArithmeticFault,
        Self::ArithmeticWarning,
        Self::ScanFault,
        Self::ScanOverrun,
        Self::HotSwapAccepted,
        Self::HotSwapRefused,
        Self::DownloadAccepted,
        Self::DownloadRefused,
        Self::ForceOn,
        Self::ForceOff,
        Self::ForcesCleared,
        Self::BackendChanged,
        Self::ModbusRefused,
        Self::ModbusError,
        Self::AlarmActivated,
        Self::AlarmAcknowledged,
        Self::AlarmCleared,
    ];

    /// Stable machine-readable code (`MODE`, `WATCHDOG`, ...).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mode => "MODE",
            Self::Pause => "PAUSE",
            Self::Step => "STEP",
            Self::Watchdog => "WATCHDOG",
            Self::ArithmeticFault => "ARITHMETIC_FAULT",
            Self::ArithmeticWarning => "ARITHMETIC_WARNING",
            Self::ScanFault => "SCAN_FAULT",
            Self::ScanOverrun => "SCAN_OVERRUN",
            Self::HotSwapAccepted => "HOT_SWAP_ACCEPTED",
            Self::HotSwapRefused => "HOT_SWAP_REFUSED",
            Self::DownloadAccepted => "DOWNLOAD_ACCEPTED",
            Self::DownloadRefused => "DOWNLOAD_REFUSED",
            Self::ForceOn => "FORCE_ON",
            Self::ForceOff => "FORCE_OFF",
            Self::ForcesCleared => "FORCES_CLEARED",
            Self::BackendChanged => "BACKEND_CHANGED",
            Self::ModbusRefused => "MODBUS_REFUSED",
            Self::ModbusError => "MODBUS_ERROR",
            Self::AlarmActivated => "ALARM_ACTIVATED",
            Self::AlarmAcknowledged => "ALARM_ACKNOWLEDGED",
            Self::AlarmCleared => "ALARM_CLEARED",
        }
    }

    pub fn class(self) -> DiagnosticClass {
        match self {
            Self::Mode
            | Self::Pause
            | Self::Step
            | Self::HotSwapAccepted
            | Self::DownloadAccepted
            | Self::ForceOn
            | Self::ForceOff
            | Self::ForcesCleared
            | Self::BackendChanged
            | Self::AlarmAcknowledged
            | Self::AlarmCleared => DiagnosticClass::Info,
            Self::ArithmeticWarning
            | Self::ScanOverrun
            | Self::HotSwapRefused
            | Self::DownloadRefused
            | Self::ModbusRefused
            | Self::AlarmActivated => DiagnosticClass::Warning,
            Self::Watchdog | Self::ArithmeticFault | Self::ScanFault | Self::ModbusError => {
                DiagnosticClass::Fault
            }
        }
    }
}

impl fmt::Display for DiagnosticCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Source location of a diagnostic event, with every field optional.
///
/// `network` is the 0-based rung/source index used by breakpoints and Ladder
/// diagnostics; `line` is 1-based like the Structured Text compiler diagnostics;
/// `address` is the profile-formatted PLC address or the Modbus endpoint/coil
/// label when applicable.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiagnosticOrigin {
    pub network: Option<usize>,
    pub line: Option<usize>,
    pub pou: Option<String>,
    pub address: Option<String>,
}

impl DiagnosticOrigin {
    pub fn network(network: usize) -> Self {
        Self {
            network: Some(network),
            ..Self::default()
        }
    }

    pub fn line(line: usize) -> Self {
        Self {
            line: Some(line),
            ..Self::default()
        }
    }

    pub fn address(address: impl Into<String>) -> Self {
        Self {
            address: Some(address.into()),
            ..Self::default()
        }
    }

    pub fn with_pou(mut self, pou: impl Into<String>) -> Self {
        self.pou = Some(pou.into());
        self
    }

    pub fn is_empty(&self) -> bool {
        self.network.is_none()
            && self.line.is_none()
            && self.pou.is_none()
            && self.address.is_none()
    }
}

/// One entry of the CPU diagnostic buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CpuEvent {
    pub code: DiagnosticCode,
    pub class: DiagnosticClass,
    /// Event text in Brazilian Portuguese.
    pub message: String,
    /// Virtual PLC clock at the moment the event was recorded.
    pub clock: Clock,
    pub origin: DiagnosticOrigin,
}

impl CpuEvent {
    pub fn new(
        code: DiagnosticCode,
        message: impl Into<String>,
        clock: Clock,
        origin: DiagnosticOrigin,
    ) -> Self {
        Self {
            code,
            class: code.class(),
            message: message.into(),
            clock,
            origin,
        }
    }
}

/// Copy of the diagnostic buffer published with a runtime frame or read by
/// the synchronous GUI. Events are ordered oldest first, newest last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticSnapshot {
    pub capacity: usize,
    pub events: Vec<CpuEvent>,
}

impl Default for DiagnosticSnapshot {
    fn default() -> Self {
        Self {
            capacity: DiagnosticBuffer::DEFAULT_CAPACITY,
            events: Vec::new(),
        }
    }
}

impl DiagnosticSnapshot {
    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn latest(&self) -> Option<&CpuEvent> {
        self.events.last()
    }

    pub fn iter(&self) -> impl Iterator<Item = &CpuEvent> {
        self.events.iter()
    }
}

/// Bounded circular buffer of [`CpuEvent`] values. Pushing past capacity
/// discards the oldest event and keeps the newest ones in insertion order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticBuffer {
    capacity: usize,
    events: VecDeque<CpuEvent>,
}

impl DiagnosticBuffer {
    pub const DEFAULT_CAPACITY: usize = 128;

    pub fn new(capacity: usize) -> crate::Result<Self> {
        if capacity == 0 {
            return Err(crate::Error::Invalid(
                "A capacidade do buffer de diagnóstico deve ser positiva".into(),
            ));
        }
        Ok(Self {
            capacity,
            events: VecDeque::with_capacity(capacity),
        })
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn clear(&mut self) {
        self.events.clear();
    }

    /// Appends an event, returning the evicted oldest event when full.
    pub fn record(
        &mut self,
        code: DiagnosticCode,
        message: impl Into<String>,
        clock: Clock,
        origin: DiagnosticOrigin,
    ) -> Option<CpuEvent> {
        self.push(CpuEvent::new(code, message, clock, origin))
    }

    /// Appends a pre-built event, normalizing its class to the code class.
    pub fn push(&mut self, mut event: CpuEvent) -> Option<CpuEvent> {
        event.class = event.code.class();
        let evicted = if self.events.len() == self.capacity {
            self.events.pop_front()
        } else {
            None
        };
        self.events.push_back(event);
        evicted
    }

    pub fn events(&self) -> impl Iterator<Item = &CpuEvent> {
        self.events.iter()
    }

    pub fn latest(&self) -> Option<&CpuEvent> {
        self.events.back()
    }

    pub fn snapshot(&self) -> DiagnosticSnapshot {
        DiagnosticSnapshot {
            capacity: self.capacity,
            events: self.events.iter().cloned().collect(),
        }
    }
}

impl Default for DiagnosticBuffer {
    fn default() -> Self {
        Self {
            capacity: Self::DEFAULT_CAPACITY,
            events: VecDeque::with_capacity(Self::DEFAULT_CAPACITY),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_expose_stable_strings_and_classes() {
        let mut seen = std::collections::BTreeSet::new();
        for code in DiagnosticCode::ALL {
            assert!(seen.insert(code.as_str()), "duplicate code {code}");
            assert_eq!(code.to_string(), code.as_str());
            assert!(!code.class().as_str().is_empty());
        }
        assert_eq!(DiagnosticClass::Info.as_str(), "info");
        assert_eq!(DiagnosticClass::Warning.as_str(), "aviso");
        assert_eq!(DiagnosticClass::Fault.as_str(), "falha");
        assert_eq!(DiagnosticCode::Watchdog.class(), DiagnosticClass::Fault);
        assert_eq!(
            DiagnosticCode::ModbusRefused.class(),
            DiagnosticClass::Warning
        );
        assert_eq!(DiagnosticCode::Mode.class(), DiagnosticClass::Info);
    }

    #[test]
    fn zero_capacity_is_rejected() {
        assert!(DiagnosticBuffer::new(0).is_err());
        assert_eq!(
            DiagnosticBuffer::default().capacity(),
            DiagnosticBuffer::DEFAULT_CAPACITY
        );
    }

    #[test]
    fn push_normalizes_the_class_to_the_code_class() {
        let mut buffer = DiagnosticBuffer::default();
        let mut event = CpuEvent::new(
            DiagnosticCode::Watchdog,
            "falha",
            Clock::default(),
            DiagnosticOrigin::default(),
        );
        event.class = DiagnosticClass::Info;
        buffer.push(event);
        assert_eq!(
            buffer.latest().map(|event| event.class),
            Some(DiagnosticClass::Fault)
        );
    }
}
