use super::*;

pub(super) struct Tank {
    rate: f64,
    level: f64,
    inflow: f64,
    outflow: f64,
}
impl Tank {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            level: 15.0,
            inflow: 0.0,
            outflow: 0.0,
        }
    }
}

impl Plant for Tank {
    fn ports(&self) -> Vec<Port> {
        vec![
            control("start"),
            control("stop"),
            sensor("low"),
            sensor("high"),
            measurement("level", 0.0, 100.0, " %"),
            output("pump"),
            output("valve"),
            drive("speed"),
        ]
    }
    fn advance(&mut self, dt_ms: u64, a: &Signals) {
        let speed = if active(a, "pump") {
            100.0
        } else {
            analog(a, "speed").clamp(0.0, 100.0)
        };
        self.inflow = 0.15 * self.rate * speed;
        self.outflow = if active(a, "valve") {
            6.0 * libm::sqrt(self.level / 50.0)
        } else {
            0.0
        };
        self.level = (self.level + (self.inflow - self.outflow) * seconds(dt_ms)).clamp(0.0, 100.0);
    }
    fn sensors(&self) -> Signals {
        signals([
            ("low", Bool(self.level <= 20.0)),
            ("high", Bool(self.level >= 80.0)),
            ("level", real(self.level)),
        ])
    }
    fn state(&self) -> Signals {
        signals([
            ("volume", real(self.level)),
            ("inflow", real(self.inflow)),
            ("outflow", real(self.outflow)),
        ])
    }
}

pub(super) struct Mixer {
    rate: f64,
    a: f64,
    b: f64,
    mixing_s: f64,
    cycles: i32,
}
impl Mixer {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            a: 0.0,
            b: 0.0,
            mixing_s: 0.0,
            cycles: 0,
        }
    }
}
impl Plant for Mixer {
    fn ports(&self) -> Vec<Port> {
        vec![
            control("start"),
            sensor("empty"),
            sensor("dose_done"),
            sensor("full"),
            measurement("level", 0.0, 100.0, " %"),
            output("dose_a"),
            output("dose_b"),
            output("mix"),
            output("drain"),
        ]
    }
    fn advance(&mut self, dt_ms: u64, a: &Signals) {
        let dt = seconds(dt_ms);
        let addition = self.rate * 25.0 * dt;
        if active(a, "dose_a") {
            self.a += (100.0 - self.a - self.b).max(0.0).min(addition);
        }
        if active(a, "dose_b") {
            self.b += (100.0 - self.a - self.b).max(0.0).min(addition);
        }
        let level = self.a + self.b;
        if active(a, "mix") && level > 0.0 {
            self.mixing_s += dt;
        }
        if active(a, "drain") && level > 0.0 {
            let keep = (1.0 - 35.0 * self.rate * dt / level).max(0.0);
            self.a *= keep;
            self.b *= keep;
            if keep == 0.0 {
                self.mixing_s = 0.0;
                self.cycles = self.cycles.saturating_add(1);
            }
        }
    }
    fn sensors(&self) -> Signals {
        let level = self.a + self.b;
        signals([
            ("empty", Bool(level == 0.0)),
            ("dose_done", Bool(level >= 30.0)),
            ("full", Bool(level >= 80.0)),
            ("level", real(level)),
        ])
    }
    fn state(&self) -> Signals {
        signals([
            ("volume_a", real(self.a)),
            ("volume_b", real(self.b)),
            ("mixing_s", real(self.mixing_s)),
            ("cycles", DInt(self.cycles)),
        ])
    }
}

pub(super) struct Oven {
    rate: f64,
    temp: f64,
}
impl Oven {
    pub fn new(rate: f64) -> Self {
        Self { rate, temp: 25.0 }
    }
}
impl Plant for Oven {
    fn ports(&self) -> Vec<Port> {
        vec![
            Port::new("automatic", Direction::Control, Bool(true)),
            Port::new("manual", Direction::Control, Real(30.0)).ranged(0.0, 100.0, " %"),
            Port::new("setpoint", Direction::Control, Real(150.0)).ranged(0.0, 240.0, " °C"),
            measurement("temperature", 0.0, 300.0, " °C"),
            drive("heat"),
        ]
    }
    fn advance(&mut self, dt_ms: u64, a: &Signals) {
        let u = analog(a, "heat").clamp(0.0, 100.0);
        self.temp = approach(self.temp, 25.0 + 2.2 * u, 8.0 / self.rate, seconds(dt_ms));
    }
    fn sensors(&self) -> Signals {
        signals([("temperature", real(self.temp))])
    }
    fn state(&self) -> Signals {
        signals([("actual_temp", real(self.temp))])
    }
}
