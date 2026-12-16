//! Equipment of each plant that is wired to the PLC: where it sits on the drawing, what to call
//! it, and where its label prefers to go. One table feeds hover details, click-to-rung and labels.

/// Rectangle in scene units: x, y, width, height.
pub type Area = (f32, f32, f32, f32);

/// Preferred side of the equipment for its label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Below,
    Above,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy)]
pub struct Part {
    pub port: &'static str,
    pub area: Area,
    /// Portuguese name shown on hover and on full labels.
    pub name: &'static str,
    pub side: Side,
    /// `true` when the whole area is a click-to-rung hit zone. Controls already have their own
    /// touch zone on the drawing, so they only get a label.
    pub hit: bool,
    /// Centre of the label in scene units, chosen by hand to stay off the drawing's own text.
    pub place: Option<(f32, f32)>,
}

const fn part(port: &'static str, area: Area, name: &'static str) -> Part {
    Part {
        port,
        area,
        name,
        side: Side::Below,
        hit: true,
        place: None,
    }
}

/// Operator control that already has its own touch zone: label only.
const fn control(port: &'static str, area: Area, name: &'static str) -> Part {
    Part {
        port,
        area,
        name,
        side: Side::Above,
        hit: false,
        place: None,
    }
}

impl Part {
    /// Put the label centre at this spot of the 400 x 246 scene.
    const fn to(mut self, x: f32, y: f32) -> Self {
        self.place = Some((x, y));
        self
    }
}

const TANK: &[Part] = &[
    // The pump is wired either as an on/off command or as a speed: whichever the program links.
    part("pump", (36.0, 118.0, 60.0, 78.0), "Bomba").to(62.0, 104.0),
    part("speed", (36.0, 118.0, 60.0, 78.0), "Velocidade da bomba").to(62.0, 88.0),
    part("valve", (292.0, 160.0, 52.0, 56.0), "Válvula").to(338.0, 234.0),
    part("high", (274.0, 58.0, 40.0, 28.0), "Sensor nível alto").to(352.0, 48.0),
    part("low", (274.0, 148.0, 40.0, 28.0), "Sensor nível baixo").to(352.0, 128.0),
    part("level", (111.0, 37.0, 162.0, 161.0), "Nível do tanque").to(194.0, 60.0),
    control("start", (14.0, 222.0, 54.0, 20.0), "Liga").to(190.0, 238.0),
    control("stop", (82.0, 222.0, 64.0, 20.0), "Desliga").to(270.0, 238.0),
];
const MOTOR: &[Part] = &[
    part("main", (80.0, 55.0, 238.0, 125.0), "Motor principal").to(100.0, 40.0),
    part("thermal", (142.0, 204.0, 95.0, 24.0), "Relé térmico").to(190.0, 238.0),
    part("running", (258.0, 204.0, 105.0, 24.0), "Sensor de rotação").to(330.0, 238.0),
    control("start", (14.0, 8.0, 54.0, 20.0), "Liga").to(190.0, 10.0),
    control("stop", (82.0, 8.0, 64.0, 20.0), "Desliga").to(190.0, 27.0),
];
const STAR_DELTA: &[Part] = &[
    part("main", (80.0, 55.0, 238.0, 125.0), "Motor principal").to(100.0, 40.0),
    part("star", (142.0, 204.0, 95.0, 24.0), "Contator estrela").to(190.0, 238.0),
    part("delta", (258.0, 204.0, 105.0, 24.0), "Contator triângulo").to(330.0, 238.0),
    control("start", (14.0, 8.0, 54.0, 20.0), "Liga").to(190.0, 10.0),
    control("stop", (82.0, 8.0, 64.0, 20.0), "Desliga").to(190.0, 27.0),
];
const MIXER: &[Part] = &[
    part("dose_a", (76.0, 36.0, 44.0, 40.0), "Válvula A").to(50.0, 96.0),
    part("dose_b", (280.0, 36.0, 44.0, 40.0), "Válvula B").to(350.0, 92.0),
    part("mix", (140.0, 95.0, 120.0, 90.0), "Misturador").to(150.0, 100.0),
    part("drain", (312.0, 172.0, 48.0, 36.0), "Descarga").to(345.0, 160.0),
    control("start", (14.0, 222.0, 54.0, 20.0), "Iniciar").to(125.0, 236.0),
];
const OVEN: &[Part] = &[
    part("heat", (66.0, 47.0, 175.0, 143.0), "Aquecimento do forno").to(150.0, 154.0),
    part("temperature", (94.0, 96.0, 119.0, 44.0), "Temperatura").to(150.0, 86.0),
    control("setpoint", (257.0, 94.0, 72.0, 16.0), "Referência").to(292.0, 84.0),
    control("automatic", (263.0, 175.0, 60.0, 16.0), "Automático").to(293.0, 165.0),
];
const CONVEYOR: &[Part] = &[
    part("belt", (22.0, 124.0, 356.0, 53.0), "Correia da esteira").to(200.0, 188.0),
    part("reject", (246.0, 54.0, 34.0, 68.0), "Pistão de rejeito").to(278.0, 100.0),
    part("entry", (54.0, 42.0, 32.0, 42.0), "Sensor de entrada").to(70.0, 104.0),
    part("defective", (226.0, 42.0, 22.0, 42.0), "Sensor de defeito").to(190.0, 104.0),
    part("exit", (321.0, 42.0, 32.0, 42.0), "Sensor de saída").to(358.0, 104.0),
    control("start", (14.0, 222.0, 54.0, 20.0), "Liga").to(190.0, 238.0),
    control("stop", (82.0, 222.0, 64.0, 20.0), "Desliga").to(270.0, 238.0),
];
const PNEUMATIC: &[Part] = &[
    part("extend_a", (52.0, 45.0, 190.0, 52.0), "Cilindro A").to(147.0, 108.0),
    part("extend_b", (52.0, 148.0, 190.0, 52.0), "Cilindro B").to(147.0, 214.0),
    part("a_in", (70.0, 34.0, 20.0, 18.0), "Fim de curso A recuado").to(80.0, 22.0),
    part(
        "a_out",
        (194.0, 34.0, 20.0, 18.0),
        "Fim de curso A avançado",
    )
    .to(204.0, 22.0),
    part("b_in", (70.0, 138.0, 20.0, 20.0), "Fim de curso B recuado").to(80.0, 125.0),
    part(
        "b_out",
        (194.0, 138.0, 20.0, 20.0),
        "Fim de curso B avançado",
    )
    .to(204.0, 125.0),
    control("start", (14.0, 222.0, 54.0, 20.0), "Iniciar").to(125.0, 236.0),
];
const TRAFFIC: &[Part] = &[
    part("green_a", (7.0, 21.0, 78.0, 34.0), "Semáforo A").to(46.0, 67.0),
    part("green_b", (265.0, 190.0, 78.0, 34.0), "Semáforo B").to(304.0, 238.0),
    part("walk", (96.0, 64.0, 44.0, 120.0), "Travessia de pedestres").to(60.0, 110.0),
    control("request", (14.0, 222.0, 74.0, 20.0), "Pedestre").to(135.0, 233.0),
];
const ELEVATOR: &[Part] = &[
    part("up", (145.0, 14.0, 111.0, 217.0), "Cabine do elevador").to(335.0, 76.0),
    part("floor1", (94.0, 180.0, 22.0, 22.0), "Sensor 1º andar").to(335.0, 185.0),
    part("floor2", (94.0, 110.0, 22.0, 22.0), "Sensor 2º andar").to(335.0, 135.0),
    part("floor3", (94.0, 40.0, 22.0, 22.0), "Sensor 3º andar").to(335.0, 40.0),
    control("call1", (61.0, 177.0, 28.0, 28.0), "Chamada 1º").to(40.0, 168.0),
    control("call2", (61.0, 107.0, 28.0, 28.0), "Chamada 2º").to(40.0, 98.0),
    control("call3", (61.0, 37.0, 28.0, 28.0), "Chamada 3º").to(40.0, 28.0),
];
const PANEL: &[Part] = &[
    part("main", (20.0, 68.0, 128.0, 88.0), "Motor principal").to(84.0, 168.0),
    part("running", (156.0, 82.0, 62.0, 58.0), "Sensor de rotação").to(178.0, 66.0),
    control("estop", (229.0, 41.0, 58.0, 58.0), "Botão de emergência").to(258.0, 32.0),
    control("sel_manual", (316.0, 42.0, 30.0, 58.0), "Seletora manual").to(354.0, 46.0),
    control("sel_auto", (346.0, 42.0, 30.0, 58.0), "Seletora automático").to(354.0, 32.0),
    control("start", (240.0, 134.0, 36.0, 36.0), "Botão Liga").to(252.0, 126.0),
    control("stop", (284.0, 134.0, 36.0, 36.0), "Botão Desliga").to(306.0, 181.0),
    part("horn", (344.0, 134.0, 36.0, 36.0), "Buzina").to(360.0, 126.0),
    part("lamp_run", (244.0, 190.0, 28.0, 28.0), "Lâmpada ligado").to(228.0, 181.0),
    part("lamp_manual", (288.0, 190.0, 28.0, 28.0), "Lâmpada manual").to(280.0, 232.0),
    part("lamp_fault", (332.0, 190.0, 28.0, 28.0), "Lâmpada falha").to(360.0, 232.0),
];
const PARKING: &[Part] = &[
    part("full_sign", (150.0, 40.0, 100.0, 26.0), "Placa de lotado").to(200.0, 22.0),
    part("entry_arm", (52.0, 150.0, 56.0, 16.0), "Cancela de entrada").to(55.0, 138.0),
    part("exit_arm", (282.0, 150.0, 56.0, 16.0), "Cancela de saída").to(345.0, 138.0),
    part("entry_wait", (12.0, 202.0, 28.0, 8.0), "Espera na entrada").to(40.0, 186.0),
    part("entry_loop", (88.0, 202.0, 28.0, 8.0), "Laço da entrada").to(150.0, 216.0),
    part("exit_wait", (258.0, 202.0, 28.0, 8.0), "Espera na saída").to(255.0, 216.0),
    part("exit_loop", (318.0, 202.0, 28.0, 8.0), "Laço da saída").to(355.0, 214.0),
];
const PUMPS: &[Part] = &[
    part("high", (124.0, 88.0, 12.0, 12.0), "Sensor nível alto").to(62.0, 108.0),
    part("low", (124.0, 160.0, 12.0, 12.0), "Sensor nível baixo").to(62.0, 180.0),
    part("pump2", (270.0, 70.0, 40.0, 40.0), "Bomba 2").to(338.0, 68.0),
    part("pump1", (270.0, 150.0, 40.0, 40.0), "Bomba 1").to(336.0, 148.0),
    part("run2", (284.0, 56.0, 12.0, 12.0), "Retorno da bomba 2").to(246.0, 48.0),
    part("run1", (284.0, 136.0, 12.0, 12.0), "Retorno da bomba 1").to(246.0, 146.0),
    part("alarm", (358.0, 22.0, 16.0, 16.0), "Lâmpada de falha").to(338.0, 12.0),
];
const FILLING: &[Part] = &[
    part("valve", (186.0, 50.0, 28.0, 32.0), "Válvula de enchimento").to(262.0, 66.0),
    part(
        "filled",
        (238.0, 120.0, 12.0, 12.0),
        "Sensor de garrafa cheia",
    )
    .to(345.0, 120.0),
    part("present", (238.0, 140.0, 12.0, 12.0), "Sensor de presença").to(345.0, 140.0),
    part("belt", (20.0, 160.0, 360.0, 12.0), "Esteira").to(200.0, 196.0),
    part("batch", (352.0, 32.0, 16.0, 16.0), "Lâmpada de lote").to(350.0, 76.0),
];
const GATE: &[Part] = &[
    part("opened", (160.0, 122.0, 12.0, 12.0), "Fim de curso aberto").to(120.0, 116.0),
    part("closed", (334.0, 142.0, 12.0, 12.0), "Fim de curso fechado").to(352.0, 116.0),
    part("lamp", (332.0, 74.0, 16.0, 16.0), "Sinaleira").to(290.0, 70.0),
    part("opening", (172.0, 126.0, 160.0, 58.0), "Motor abrindo").to(250.0, 212.0),
    part("closing", (172.0, 126.0, 160.0, 58.0), "Motor fechando").to(335.0, 212.0),
    part("car", (96.0, 221.0, 66.0, 20.0), "Sensor de carro").to(285.0, 236.0),
    control("remote", (14.0, 222.0, 54.0, 20.0), "Abre").to(205.0, 236.0),
];
const COLDROOM: &[Part] = &[
    part("temp", (266.0, 132.0, 110.0, 70.0), "Sensor de temperatura").to(321.0, 186.0),
    part("compressor", (266.0, 40.0, 110.0, 80.0), "Compressor").to(321.0, 94.0),
    part("heater", (60.0, 80.0, 120.0, 12.0), "Resistência de degelo").to(120.0, 126.0),
    part("ice", (60.0, 56.0, 120.0, 22.0), "Serpentina com gelo").to(120.0, 46.0),
    part("door", (198.0, 90.0, 44.0, 112.0), "Porta da câmara").to(150.0, 160.0),
    part("warning", (330.0, 214.0, 16.0, 16.0), "Lâmpada de alarme").to(338.0, 238.0),
];

/// Wired equipment of a bundled plant; the free panel draws and labels its own devices.
pub fn parts(plant: &str) -> &'static [Part] {
    match plant {
        "tank" => TANK,
        "motor" => MOTOR,
        "star_delta" => STAR_DELTA,
        "mixer" => MIXER,
        "oven" => OVEN,
        "conveyor" => CONVEYOR,
        "pneumatic" => PNEUMATIC,
        "traffic" => TRAFFIC,
        "elevator" => ELEVATOR,
        "panel" => PANEL,
        "parking" => PARKING,
        "pumps" => PUMPS,
        "filling" => FILLING,
        "gate" => GATE,
        "coldroom" => COLDROOM,
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clp_plant::{Engine, PLANTS, Variation};

    #[test]
    fn every_part_names_a_real_port_inside_the_board() {
        for (plant, _) in PLANTS {
            let engine = Engine::builtin(plant, 1, 10, Variation::default());
            let Ok(engine) = engine else {
                panic!("{plant} must build");
            };
            for part in parts(plant) {
                assert!(
                    engine.port(part.port).is_ok(),
                    "{plant}: unknown port {}",
                    part.port
                );
                let (x, y, w, h) = part.area;
                assert!(
                    x >= 0.0
                        && y >= 0.0
                        && x + w <= super::super::WIDTH
                        && y + h <= super::super::HEIGHT,
                    "{plant}/{}: area leaves the board",
                    part.port
                );
                if let Some((px, py)) = part.place {
                    assert!(
                        (0.0..=super::super::WIDTH).contains(&px)
                            && (0.0..=super::super::HEIGHT).contains(&py),
                        "{plant}/{}: label centre leaves the board",
                        part.port
                    );
                }
            }
        }
    }

    #[test]
    fn a_port_is_listed_once_per_plant() {
        for (plant, _) in PLANTS {
            let mut seen = std::collections::BTreeSet::new();
            for part in parts(plant) {
                assert!(seen.insert(part.port), "{plant}: {} is repeated", part.port);
            }
        }
    }

    #[test]
    fn every_bundled_plant_labels_its_sensors_and_actuators() {
        for (plant, _) in PLANTS {
            assert!(
                parts(plant).len() >= 3,
                "{plant} has too few labelled parts"
            );
        }
    }
}
