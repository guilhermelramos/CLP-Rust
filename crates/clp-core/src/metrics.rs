/// Wall-clock measurements of actual scan execution, kept apart from the
/// deterministic virtual clock. A disabled wall clock (the wasm default)
/// leaves every field at zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScanMetrics {
    /// Real duration of the last completed scan, in microseconds.
    pub last_scan_us: u64,
    /// Largest real scan duration seen since the last restart or reset, in microseconds.
    pub max_scan_us: u64,
    /// Absolute difference between the last two scan durations, in microseconds.
    pub jitter_us: u64,
    /// Completed scans whose real duration exceeded the configured scan period.
    pub overrun_count: u64,
}

/// A monotonic microsecond clock used only for [`ScanMetrics`]. It never
/// advances the virtual PLC time.
pub type WallClock = Box<dyn Fn() -> u64 + Send>;
