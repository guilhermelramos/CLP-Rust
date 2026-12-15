//! Cold room: insulated box with a door, evaporator coil with frost, compressor and a thermometer.
use super::*;

impl Scene<'_> {
    pub(super) fn coldroom(&self) {
        let temp = self.state("room_temp");
        let frost = self.state("frost").clamp(0.0, 1.0);
        let door_open = self.on("door");
        self.room(temp, door_open);
        self.coil(frost);
        self.plant_room();
        self.lamps();
    }

    /// Box tinted from warm to cold with the real temperature, plus the swinging door.
    fn room(&self, temp: f32, door_open: bool) {
        let cold = ((25.0 - temp) / 25.0).clamp(0.0, 1.0);
        self.fill(30.0, 40.0, 220.0, 170.0, 10.0, DEEP);
        self.fill(38.0, 48.0, 204.0, 154.0, 6.0, mix(WARM, COOL, cold));
        let open = self.opening("door", door_open);
        let width = 44.0 * (1.0 - 0.8 * open);
        self.fill(198.0, 90.0, 44.0, 112.0, 3.0, INK);
        self.fill(198.0, 90.0, width, 112.0, 3.0, STEEL);
        self.fill(198.0 + width - 6.0, 142.0, 3.0, 12.0, 1.0, INK);
        self.text(220.0, 214.0, "Porta", 10.0, SUB);
        self.fill(70.0, 168.0, 28.0, 22.0, 3.0, mix(WHITE, COOL, 0.4));
        self.fill(104.0, 176.0, 28.0, 14.0, 3.0, mix(WHITE, COOL, 0.4));
    }

    /// Evaporator coil with a fan; frost grows as white fins covering it.
    fn coil(&self, frost: f32) {
        self.fill(60.0, 56.0, 120.0, 22.0, 4.0, STEEL);
        for i in 0..8 {
            let x = 66.0 + i as f32 * 15.0;
            self.fill(x, 60.0, 8.0, 14.0, 2.0, mix(STEEL, WHITE, frost));
        }
        if frost > 0.05 {
            self.fill(60.0, 78.0, 120.0 * frost, 5.0 + 5.0 * frost, 3.0, WHITE);
        }
        self.text(
            120.0,
            96.0,
            format!("Gelo {:.0}%", frost * 100.0),
            11.0,
            WHITE,
        );
    }

    /// Compressor, heater and the digital thermometer on the right side.
    fn plant_room(&self) {
        let running = self.on("compressor");
        let angle = if running { self.time() * 9.0 } else { 0.0 };
        self.fill(266.0, 40.0, 110.0, 80.0, 8.0, DEEP);
        self.fill(272.0, 46.0, 98.0, 68.0, 5.0, STEEL);
        self.rotor(300.0, 80.0, 14.0, angle);
        self.dot(344.0, 80.0, 6.0, if running { LIVE } else { LINE });
        self.text(321.0, 106.0, "Compressor", 10.0, INK);
        let heater = self.on("heater");
        self.line(
            (60.0, 86.0),
            (180.0, 86.0),
            2.0,
            if heater { WARM } else { LINE },
        );
        self.fill(266.0, 132.0, 110.0, 70.0, 8.0, INK);
        let shown = self.signal("temp");
        let ink = if shown > 10.0 { RED } else { WHITE };
        self.text(321.0, 158.0, format!("{shown:.1} °C"), 20.0, ink);
    }

    /// Defrost heater lamp and the high-temperature warning lamp.
    fn lamps(&self) {
        let heater = self.on("heater");
        let warning = self.on("warning");
        self.dot(272.0, 222.0, 7.0, if heater { WARM } else { LINE });
        self.text(302.0, 222.0, "Degelo", 10.0, SUB);
        self.dot(338.0, 222.0, 7.0, if warning { RED } else { LINE });
        self.text(366.0, 222.0, "Alarme", 10.0, SUB);
    }
}
