//! Separate input/output force masks and values with stable queries.
use clp_core::{Address, Area, ForceLayer, Layout, Value};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn layout() -> Layout {
    Layout {
        inputs: 2,
        outputs: 2,
        analog_inputs: 1,
        analog_outputs: 1,
        markers: 1,
        words: 1,
        dwords: 1,
        reals: 1,
        times: 1,
        timers: 1,
        counters: 1,
    }
}

#[test]
fn force_layer_keeps_typed_masks_for_inputs_and_outputs() -> Result {
    let mut forces = ForceLayer::new(&layout());
    let input = Address::new(Area::Input, 0);
    let analog_input = Address::new(Area::AnalogInput, 0);
    let output = Address::new(Area::Output, 1);
    let analog_output = Address::new(Area::AnalogOutput, 0);

    assert!(forces.is_empty());
    assert_eq!(forces.forced(input), None);
    assert_eq!(forces.active(), []);

    forces.force(input, Some(Value::Bool(true)))?;
    forces.force(analog_input, Some(Value::Real(4.5)))?;
    forces.force(output, Some(Value::Bool(false)))?;
    forces.force(analog_output, Some(Value::Real(12.0)))?;
    assert!(!forces.is_empty());
    assert_eq!(forces.forced(input), Some(Value::Bool(true)));
    assert_eq!(forces.forced(output), Some(Value::Bool(false)));
    assert_eq!(forces.forced(Address::new(Area::Input, 1)), None);
    assert_eq!(
        forces.active(),
        [
            (input, Value::Bool(true)),
            (analog_input, Value::Real(4.5)),
            (output, Value::Bool(false)),
            (analog_output, Value::Real(12.0)),
        ]
    );

    // Wrong types and non-I/O areas are rejected without touching active forces.
    assert!(forces.force(input, Some(Value::Int(7))).is_err());
    assert!(
        forces
            .force(Address::new(Area::Output, 0), Some(Value::Real(1.0)))
            .is_err()
    );
    assert!(
        forces
            .force(Address::new(Area::Marker, 0), Some(Value::Bool(true)))
            .is_err()
    );
    assert!(
        forces
            .force(Address::new(Area::System, 0), Some(Value::Bool(true)))
            .is_err()
    );
    assert!(
        forces
            .force(Address::new(Area::Input, 9), Some(Value::Bool(true)))
            .is_err()
    );
    assert_eq!(forces.forced(input), Some(Value::Bool(true)));
    assert_eq!(forces.active().len(), 4);

    forces.force(output, None)?;
    assert_eq!(forces.forced(output), None);
    assert_eq!(forces.active().len(), 3);
    forces.clear_all();
    assert!(forces.is_empty());
    assert_eq!(forces.active(), []);
    assert_eq!(forces.forced(input), None);
    assert_eq!(forces.forced(analog_output), None);
    Ok(())
}
