use super::{Direction, Error, Plant, Port, Signals};
use clp_core::Value::{self, Bool, DInt, Real};

fn real(v: f64) -> Value {
    Real(v as f32)
}
fn signals<const N: usize>(values: [(&str, Value); N]) -> Signals {
    values.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}
fn active(a: &Signals, name: &str) -> bool {
    a.get(name) == Some(&Bool(true))
}
fn analog(a: &Signals, name: &str) -> f64 {
    a.get(name).map_or(0.0, |v| v.as_number())
}
fn control(name: &'static str) -> Port {
    Port::new(name, Direction::Control, Bool(false))
}
fn sensor(name: &'static str) -> Port {
    Port::new(name, Direction::Sensor, Bool(false))
}
fn output(name: &'static str) -> Port {
    Port::new(name, Direction::Actuator, Bool(false))
}
/// A transmitter reading over its full scale (`min` to `max`, in `unit`).
fn measurement(name: &'static str, min: f32, max: f32, unit: &'static str) -> Port {
    Port::new(name, Direction::Sensor, Real(0.0)).ranged(min, max, unit)
}
fn drive(name: &'static str) -> Port {
    Port::new(name, Direction::Actuator, Real(0.0))
}
fn seconds(ms: u64) -> f64 {
    ms as f64 * 0.001
}
fn approach(v: f64, setpoint: f64, tau: f64, dt: f64) -> f64 {
    setpoint + (v - setpoint) * libm::exp(-dt / tau)
}

mod coldroom;
mod filling;
mod gate;
mod motion;
mod parking;
mod process;
use gate::*;
mod pumps;
use coldroom::*;
use filling::*;
use motion::*;
use parking::*;
use process::*;
use pumps::*;

pub(super) fn create(id: &str, rate: f64) -> Result<Box<dyn Plant>, Error> {
    Ok(match id {
        "motor" | "star_delta" => Box::new(Motor::new(id == "star_delta", rate)),
        "panel" => Box::new(Panel::new(rate)),
        "conveyor" => Box::new(Conveyor::new(rate)),
        "traffic" => Box::new(Traffic::new(rate)),
        "tank" => Box::new(Tank::new(rate)),
        "pneumatic" => Box::new(Cylinders::new(rate)),
        "elevator" => Box::new(Elevator::new(rate)),
        "mixer" => Box::new(Mixer::new(rate)),
        "oven" => Box::new(Oven::new(rate)),
        "gate" => Box::new(Gate::new(rate)),
        "parking" => Box::new(Parking::new(rate)),
        "pumps" => Box::new(Pumps::new(rate)),
        "filling" => Box::new(Filling::new(rate)),
        "coldroom" => Box::new(ColdRoom::new(rate)),
        _ => return Err(Error::Unknown(id.into())),
    })
}
