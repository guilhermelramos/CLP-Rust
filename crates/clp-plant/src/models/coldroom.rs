use super::*;

/// Cold room with a compressor, a defrost heater and a door that opens on a schedule.
///
/// The model only sees `compressor`, `heater` and `warning`. Frost builds on the evaporator while
/// the compressor runs and cuts its cooling; the `ice` sensor latches at 50 % and releases when the
/// heater has nearly cleared it. The door opens on a fixed virtual-time schedule, so the program
/// only has to react to the `door` sensor. `peak` is the warmest the room has been after the
/// first pull-down.
pub(super) struct ColdRoom {
    rate: f64,
    clock: f64,
    temp: f64,
    frost: f64,
    ice: bool,
    peak: f64,
    pulled_down: bool,
}

const AMBIENT: f64 = 25.0;
const START_TEMP: f64 = 8.0;
/// Heat leaking in per second per degree of difference; the door adds to it while it is open.
const LEAK: f64 = 0.008;
const DOOR_LEAK: f64 = 0.02;
/// Cooling in degrees per second at a clean evaporator, and the share frost can take away.
const COOLING: f64 = 0.5;
const FROST_LOSS: f64 = 0.75;
/// Heat the defrost heater adds to the room, in degrees per second.
const HEATER_HEAT: f64 = 0.1;
/// Frost built per second of compressor running, and cleared per second of heater on.
const FROST_RATE: f64 = 0.012;
const DEFROST_RATE: f64 = 0.06;
const ICE_ON: f64 = 0.5;
const ICE_OFF: f64 = 0.03;
/// The door opens for this long every period, starting at this offset.
const DOOR_PERIOD: f64 = 80.0;
const DOOR_OFFSET: f64 = 40.0;
const DOOR_OPEN: f64 = 8.0;
/// Below this the first pull-down is over and `peak` starts to count.
const PULLED_DOWN: f64 = 6.0;

impl ColdRoom {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            clock: 0.0,
            temp: START_TEMP,
            frost: 0.0,
            ice: false,
            peak: 0.0,
            pulled_down: false,
        }
    }

    fn door_open(&self) -> bool {
        let phase = self.clock % DOOR_PERIOD;
        self.clock >= DOOR_OFFSET && (DOOR_OFFSET..DOOR_OFFSET + DOOR_OPEN).contains(&phase)
    }
}

impl Plant for ColdRoom {
    fn ports(&self) -> Vec<Port> {
        vec![
            measurement("temp", -20.0, 40.0, " °C"),
            sensor("door"),
            sensor("ice"),
            output("compressor"),
            output("heater"),
            output("warning"),
        ]
    }

    fn advance(&mut self, dt_ms: u64, a: &Signals) {
        let dt = seconds(dt_ms) * self.rate;
        self.clock += dt;
        let compressor = active(a, "compressor");
        let heater = active(a, "heater");
        let leak = LEAK + if self.door_open() { DOOR_LEAK } else { 0.0 };
        let cooling = if compressor {
            COOLING * (1.0 - FROST_LOSS * self.frost)
        } else {
            0.0
        };
        let warming = if heater { HEATER_HEAT } else { 0.0 };
        self.temp += (leak * (AMBIENT - self.temp) - cooling + warming) * dt;
        if compressor {
            self.frost += FROST_RATE * dt;
        }
        if heater {
            self.frost -= DEFROST_RATE * dt;
        }
        self.frost = self.frost.clamp(0.0, 1.0);
        if self.frost >= ICE_ON {
            self.ice = true;
        } else if self.frost <= ICE_OFF {
            self.ice = false;
        }
        self.pulled_down |= self.temp <= PULLED_DOWN;
        if self.pulled_down {
            self.peak = self.peak.max(self.temp);
        }
    }

    fn sensors(&self) -> Signals {
        signals([
            ("temp", real(self.temp)),
            ("door", Bool(self.door_open())),
            ("ice", Bool(self.ice)),
        ])
    }

    fn state(&self) -> Signals {
        signals([
            ("room_temp", real(self.temp)),
            ("frost", real(self.frost)),
            ("peak", real(self.peak)),
        ])
    }
}
