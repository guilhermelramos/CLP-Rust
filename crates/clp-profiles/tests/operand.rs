//! Incremental operand validation and autocomplete per profile.
use clp_core::{Address, Area, SYSTEM_BITS};
use clp_profiles::{AddressStatus, Profile};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn at(area: Area, index: usize) -> Address {
    Address::new(area, index)
}

#[test]
fn partial_address_is_incomplete_then_valid() -> Result {
    let p = Profile::builtin("siemens")?;
    let assist = p.assist_address("q0.", 3);
    assert_eq!(assist.status, AddressStatus::Incomplete);
    assert_eq!(assist.suggestions, ["Q0.0", "Q0.1", "Q0.2"]);
    for suggestion in &assist.suggestions {
        assert!(matches!(
            p.check_address(suggestion),
            AddressStatus::Valid(_)
        ));
    }
    assert_eq!(
        p.check_address("Q0.0"),
        AddressStatus::Valid(at(Area::Output, 0))
    );
    assert_eq!(
        p.check_address("q0.0"),
        AddressStatus::Valid(at(Area::Output, 0))
    );
    assert_eq!(
        p.check_address("Q3.7"),
        AddressStatus::Valid(at(Area::Output, 31))
    );
    assert_eq!(p.check_address("Q"), AddressStatus::Incomplete);
    assert_eq!(p.check_address("Q0.8"), AddressStatus::Invalid);
    assert_eq!(p.check_address("Q0.31"), AddressStatus::Invalid);
    assert_eq!(p.check_address("Q4.0"), AddressStatus::Invalid);
    assert_eq!(p.check_address("Z"), AddressStatus::Invalid);
    assert_eq!(p.check_address("  "), AddressStatus::Empty);
    assert!(p.suggest_addresses("  ", 5).is_empty());
    assert!(p.suggest_addresses("Q0.0", 0).is_empty());
    assert_eq!(p.suggest_addresses("Z", 5), Vec::<String>::new());
    Ok(())
}

#[test]
fn suggestions_stop_at_the_limit_in_memory_order() -> Result {
    let p = Profile::builtin("siemens")?;
    assert_eq!(p.suggest_addresses("Q", 2), ["Q0.0", "Q0.1"]);
    assert_eq!(p.suggest_addresses("Q0.3", 10), ["Q0.3"]);
    assert_eq!(
        p.suggest_addresses("M", 4),
        ["M0.0", "M0.1", "M0.2", "M0.3"]
    );
    assert_eq!(p.suggest_addresses("MW1", 3), ["MW1", "MW10", "MW11"]);
    assert_eq!(p.suggest_addresses("MW", 2), ["MW0", "MW1"]);
    Ok(())
}

#[test]
fn timer_and_counter_fields_are_suggested_and_accepted() -> Result {
    let p = Profile::builtin("siemens")?;
    let assist = p.assist_address("T0.", 10);
    assert_eq!(assist.status, AddressStatus::Incomplete);
    for expected in ["T0.IN", "T0.PT", "T0.ET", "T0.Q"] {
        assert!(
            assist.suggestions.iter().any(|s| s == expected),
            "{expected}"
        );
    }
    assert_eq!(
        p.check_address("T0.ET"),
        AddressStatus::Valid(at(Area::TimerEt, 0))
    );
    assert_eq!(
        p.check_address("T0.Q"),
        AddressStatus::Valid(at(Area::TimerQ, 0))
    );
    assert_eq!(
        p.check_address("T0"),
        AddressStatus::Valid(at(Area::TimerQ, 0))
    );
    assert_eq!(p.check_address("T64"), AddressStatus::Invalid);
    assert_eq!(p.check_address("T64.ET"), AddressStatus::Invalid);
    let counter = p.suggest_addresses("C0.", 10);
    for expected in ["C0.CV", "C0.QD", "C0.Q", "C0.QU"] {
        assert!(counter.iter().any(|s| s == expected), "{expected}");
    }
    assert_eq!(
        p.check_address("C0.CV"),
        AddressStatus::Valid(at(Area::CounterCv, 0))
    );
    assert_eq!(
        p.check_address("C0.QD"),
        AddressStatus::Valid(at(Area::CounterDown, 0))
    );
    Ok(())
}

#[test]
fn numbering_styles_follow_each_profile() -> Result {
    let fx = Profile::builtin("mitsubishi")?;
    assert_eq!(
        fx.check_address("X1"),
        AddressStatus::Valid(at(Area::Input, 1))
    );
    assert_eq!(
        fx.check_address("X10"),
        AddressStatus::Valid(at(Area::Input, 8))
    );
    assert_eq!(fx.check_address("X8"), AddressStatus::Invalid);
    assert_eq!(fx.check_address("X"), AddressStatus::Incomplete);
    assert_eq!(fx.suggest_addresses("X1", 3), ["X1", "X10", "X11"]);
    assert_eq!(fx.suggest_addresses("X7", 5), ["X7"]);
    assert_eq!(fx.check_address("X40"), AddressStatus::Invalid);

    let slc = Profile::builtin("slc")?;
    assert_eq!(
        slc.check_address("B3:0/15"),
        AddressStatus::Valid(at(Area::Marker, 15))
    );
    assert_eq!(slc.check_address("B3:0/16"), AddressStatus::Invalid);
    assert_eq!(slc.check_address("B3:0/"), AddressStatus::Incomplete);
    assert_eq!(slc.suggest_addresses("B3:0/", 2), ["B3:0/0", "B3:0/1"]);
    assert_eq!(
        slc.check_address("I:0/15"),
        AddressStatus::Valid(at(Area::Input, 15))
    );
    assert_eq!(slc.check_address("I:0/16"), AddressStatus::Invalid);
    assert_eq!(slc.suggest_addresses("I:0/", 2), ["I:0/0", "I:0/1"]);
    assert_eq!(slc.suggest_addresses("I:1.", 2), ["I:1.0", "I:1.1"]);
    assert_eq!(
        slc.check_address("I:1.0"),
        AddressStatus::Valid(at(Area::AnalogInput, 0))
    );

    let clic = Profile::builtin("clic")?;
    assert_eq!(
        clic.check_address("I1"),
        AddressStatus::Valid(at(Area::Input, 0))
    );
    assert_eq!(clic.check_address("I0"), AddressStatus::Invalid);
    assert_eq!(clic.check_address("I9"), AddressStatus::Invalid);
    assert_eq!(clic.check_address("I"), AddressStatus::Incomplete);
    assert_eq!(
        clic.suggest_addresses("I", 10),
        ["I1", "I2", "I3", "I4", "I5", "I6", "I7", "I8"]
    );
    assert_eq!(
        clic.check_address("Q4"),
        AddressStatus::Valid(at(Area::Output, 3))
    );
    assert_eq!(clic.check_address("Q5"), AddressStatus::Invalid);
    assert_eq!(clic.check_address("D"), AddressStatus::Invalid);

    let iec = Profile::builtin("iec")?;
    assert_eq!(
        iec.check_address("%QX0.0"),
        AddressStatus::Valid(at(Area::Output, 0))
    );
    assert_eq!(iec.check_address("%QX0."), AddressStatus::Incomplete);
    assert_eq!(iec.suggest_addresses("%QX0.", 2), ["%QX0.0", "%QX0.1"]);
    assert_eq!(iec.check_address("%Q"), AddressStatus::Incomplete);
    assert_eq!(iec.check_address("%QX0.8"), AddressStatus::Invalid);
    Ok(())
}

#[test]
fn system_bits_complete_like_other_operands() -> Result {
    let p = Profile::builtin("iec")?;
    let assist = p.assist_address("$clk", 10);
    assert_eq!(assist.status, AddressStatus::Incomplete);
    assert_eq!(assist.suggestions, ["$CLK10", "$CLK2", "$CLK1"]);
    for (index, name) in SYSTEM_BITS.iter().enumerate() {
        assert_eq!(
            p.check_address(name),
            AddressStatus::Valid(at(Area::System, index))
        );
    }
    assert_eq!(p.check_address("$FIRST$"), AddressStatus::Invalid);
    Ok(())
}

#[test]
fn every_prefix_of_a_valid_address_is_incomplete_or_valid() -> Result {
    for &(id, _) in clp_profiles::BUILTINS {
        let p = Profile::builtin(id)?;
        for address in p.memory.addresses() {
            let text = p.format(address);
            for (i, _) in text.char_indices().skip(1) {
                let status = p.check_address(&text[..i]);
                assert!(
                    matches!(status, AddressStatus::Incomplete | AddressStatus::Valid(_)),
                    "{id}: {:?} ({status:?})",
                    &text[..i]
                );
            }
            let assist = p.assist_address(&text, usize::MAX);
            assert_eq!(assist.status, AddressStatus::Valid(address));
            assert!(
                assist.suggestions.iter().any(|s| s == &text),
                "{id}: {text} missing from {:?}",
                assist.suggestions
            );
        }
    }
    Ok(())
}
