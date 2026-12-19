use super::{Error, Profile, Syntax};
use Area::*;
use clp_core::{Address, Area, SYSTEM_BITS};

/// Result of checking an operand as the user types it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressStatus {
    /// Blank input: neither valid nor invalid yet.
    Empty,
    /// Prefix of at least one valid address for the profile.
    Incomplete,
    /// Complete address accepted by the profile.
    Valid(Address),
    /// Cannot become a valid address by typing more characters.
    Invalid,
}

/// Incremental check plus deterministic autocomplete suggestions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressAssist {
    pub status: AddressStatus,
    pub suggestions: Vec<String>,
}

#[derive(Clone, Copy)]
enum Numbering {
    Decimal,
    Byte,
    Slot,
    Octal,
    OneBased,
}

impl Numbering {
    fn matches_shape(self, text: &str) -> bool {
        fn digits(text: &str) -> bool {
            !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
        }
        fn pair(text: &str, separator: char) -> bool {
            text.split_once(separator)
                .is_some_and(|(left, right)| digits(left) && digits(right))
        }
        match self {
            Self::Decimal | Self::OneBased | Self::Octal => digits(text),
            Self::Byte => pair(text, '.'),
            Self::Slot => pair(text, '/'),
        }
    }

    fn parse(self, digits: &str) -> Option<usize> {
        fn unsigned(s: &str, base: u32) -> Option<usize> {
            if !s.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            usize::from_str_radix(s, base).ok()
        }
        match self {
            Self::Decimal => unsigned(digits, 10),
            Self::OneBased => unsigned(digits, 10)?.checked_sub(1),
            Self::Octal => unsigned(digits, 8),
            Self::Byte | Self::Slot => {
                let (sep, width) = if matches!(self, Self::Byte) {
                    ('.', 8)
                } else {
                    ('/', 16)
                };
                let (group, bit) = digits.split_once(sep)?;
                let bit = unsigned(bit, 10)?;
                if bit >= width {
                    return None;
                }
                unsigned(group, 10)?.checked_mul(width)?.checked_add(bit)
            }
        }
    }
    fn format(self, index: usize) -> String {
        match self {
            Self::Decimal => index.to_string(),
            Self::OneBased => index.saturating_add(1).to_string(),
            Self::Octal => format!("{index:o}"),
            Self::Byte => format!("{}.{}", index / 8, index % 8),
            Self::Slot => format!("{}/{}", index / 16, index % 16),
        }
    }
}

const BASES: [Area; 11] = [
    Input,
    Output,
    Marker,
    AnalogInput,
    AnalogOutput,
    Word,
    DWord,
    Real,
    Time,
    TimerQ,
    CounterQ,
];

/// Status bit of a timer instance in vendor bit syntax (SLC `T4:0/EN`, `/TT`, `/DN`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerBit {
    /// Rung enabled: the timer input is true (`EN`, same storage as `.IN`).
    Enable,
    /// Timing: input true and not done yet (`TT`, `IN && !Q`).
    Timing,
    /// Done: the timer output is true (`DN`, same storage as `.Q`).
    Done,
}

impl TimerBit {
    /// Storage address of the bit for bits stored directly in the image.
    /// `Timing` is computed from `TimerIn` and `TimerQ` and returns `None`.
    pub fn address(self, instance: Address) -> Option<Address> {
        let base = match instance.area {
            TimerQ => instance.index,
            _ => return None,
        };
        match self {
            Self::Enable => Some(Address::new(TimerIn, base)),
            Self::Done => Some(Address::new(TimerQ, base)),
            Self::Timing => None,
        }
    }
}

impl Syntax {
    fn prefix(self, area: Area) -> Option<(&'static str, Numbering)> {
        use Numbering::*;
        let list = match self {
            Self::Iec => [
                "%IX", "%QX", "%MX", "%IW", "%QW", "%MW", "%MD", "%MR", "%MT", "T", "C",
            ],
            Self::Siemens => ["I", "Q", "M", "AI", "AQ", "MW", "MD", "MR", "MT", "T", "C"],
            Self::Slc => [
                "I:", "O:", "B3:", "I:1.", "O:1.", "N7:", "L9:", "F8:", "ST10:", "T4:", "C5:",
            ],
            Self::Mitsubishi => ["X", "Y", "M", "AI", "AO", "D", "DD", "R", "TM", "T", "C"],
            Self::Clic => ["I", "Q", "M", "AI", "AQ", "W", "D", "R", "TM", "T", "C"],
        };
        let i = BASES.iter().position(|&a| a == area)?;
        let style = match (self, area) {
            (Self::Iec | Self::Siemens, Input | Output | Marker) => Byte,
            (Self::Slc, Input | Output | Marker) => Slot,
            (Self::Mitsubishi, Input | Output) => Octal,
            (Self::Clic, _) => OneBased,
            _ => Decimal,
        };
        Some((list[i], style))
    }
}

impl Profile {
    fn field_area(&self, base: Area, suffix: &str) -> Option<Area> {
        match (base, suffix) {
            (TimerQ, "Q") => Some(TimerQ),
            (TimerQ, "IN") => Some(TimerIn),
            (TimerQ, "ET") => Some(TimerEt),
            (TimerQ, "PT") => Some(TimerPt),
            (TimerQ, "EN") if self.syntax == Syntax::Slc => Some(TimerIn),
            (TimerQ, "DN") if self.syntax == Syntax::Slc => Some(TimerQ),
            (TimerQ, "ACC") if self.syntax == Syntax::Slc => Some(TimerEt),
            (TimerQ, "PRE") if self.syntax == Syntax::Slc => Some(TimerPt),
            (CounterQ, "Q" | "QU") => Some(CounterQ),
            (CounterQ, "CV") => Some(CounterCv),
            (CounterQ, "QD") => Some(CounterDown),
            _ => None,
        }
    }

    fn parse_address_token(&self, text: &str) -> Option<(Area, usize)> {
        let token = text.to_ascii_uppercase();
        if let Some(index) = SYSTEM_BITS.iter().position(|&name| name == token) {
            return Some((System, index));
        }
        for base in BASES {
            let Some((prefix, numbering)) = self.syntax.prefix(base) else {
                continue;
            };
            let Some(digits) = token.strip_prefix(prefix) else {
                continue;
            };
            let (area, digits) = match base {
                TimerQ if self.syntax == Syntax::Slc && digits.contains('/') => {
                    let Some((digits, suffix)) = digits.split_once('/') else {
                        continue;
                    };
                    let area = match suffix {
                        "EN" => TimerIn,
                        "DN" => TimerQ,
                        _ => continue,
                    };
                    (area, digits)
                }
                TimerQ | CounterQ if digits.contains('.') => {
                    let Some((digits, suffix)) = digits.split_once('.') else {
                        continue;
                    };
                    let Some(area) = self.field_area(base, suffix) else {
                        continue;
                    };
                    (area, digits)
                }
                _ => (base, digits),
            };
            if let Some(index) = numbering.parse(digits) {
                return Some((area, index));
            }
        }
        None
    }

    /// Recognise an SLC-style timer status bit operand such as `T4:0/EN`,
    /// `T4:0/TT` or `T4:0/DN`. The returned address is the timer instance
    /// (`TimerQ`); use [`TimerBit::address`] for directly stored bits and
    /// compute `Timing` as `TimerIn && !TimerQ`.
    pub fn timer_bit(&self, text: &str) -> Option<(Address, TimerBit)> {
        if self.syntax != Syntax::Slc {
            return None;
        }
        let token = text.trim().to_ascii_uppercase();
        let (prefix, _numbering) = self.syntax.prefix(TimerQ)?;
        let rest = token.strip_prefix(prefix)?;
        let (digits, suffix) = rest.split_once('/').or_else(|| rest.split_once('.'))?;
        let bit = match suffix {
            "EN" => TimerBit::Enable,
            "TT" => TimerBit::Timing,
            "DN" => TimerBit::Done,
            _ => return None,
        };
        let index = Numbering::Decimal.parse(digits)?;
        if index >= self.memory.count(TimerQ) {
            return None;
        }
        Some((Address::new(TimerQ, index), bit))
    }

    pub fn address(&self, text: &str) -> Result<Address, Error> {
        if let Some((area, index)) = self.parse_address_token(text)
            && index < self.memory.count(area)
        {
            return Ok(Address::new(area, index));
        }
        Err(Error::Address {
            address: text.into(),
            profile: self.name.clone(),
        })
    }

    fn matches_address_shape(&self, token: &str) -> bool {
        if let Some((prefix, numbering)) = self.syntax.prefix(TimerQ)
            && let Some(rest) = token.strip_prefix(prefix)
            && let Some((digits, suffix)) = rest.split_once('/')
            && self.syntax == Syntax::Slc
            && matches!(suffix, "EN" | "TT" | "DN")
            && numbering.matches_shape(digits)
        {
            return true;
        }
        BASES.iter().any(|&base| {
            let Some((prefix, numbering)) = self.syntax.prefix(base) else {
                return false;
            };
            let Some(rest) = token.strip_prefix(prefix) else {
                return false;
            };
            if numbering.matches_shape(rest) {
                return true;
            }
            if matches!(base, TimerQ | CounterQ)
                && let Some((digits, suffix)) = rest.split_once('.')
            {
                return self.field_area(base, suffix).is_some() && numbering.matches_shape(digits);
            }
            false
        })
    }

    /// True when `text` has the complete address shape of this profile: prefix,
    /// numeric grammar with the profile's separators and, for timer/counter
    /// addresses, an optional valid field suffix. Addresses outside the configured
    /// memory range or with rejected index values (such as octal `X8`) are still
    /// address-like, while trailing letters (`T1Done`, `M1Start`) are not, so they
    /// can be reported as undeclared symbolic tags.
    pub fn is_address_like(&self, text: &str) -> bool {
        if self.parse_address_token(text).is_some() {
            return true;
        }
        let token = text.trim().to_ascii_uppercase();
        self.matches_address_shape(&token)
    }

    pub fn format(&self, address: Address) -> String {
        if address.area == System {
            return SYSTEM_BITS
                .get(address.index)
                .copied()
                .unwrap_or("?")
                .into();
        }
        let (base, suffix) = address_shape(address.area);
        let Some((prefix, notation)) = self.syntax.prefix(base) else {
            return "?".into();
        };
        format!("{prefix}{}{suffix}", notation.format(address.index))
    }

    /// Classifies an operand prefix without rejecting partial addresses.
    pub fn check_address(&self, text: &str) -> AddressStatus {
        let token = text.trim().to_ascii_uppercase();
        if token.is_empty() {
            return AddressStatus::Empty;
        }
        if let Ok(address) = self.address(&token) {
            return AddressStatus::Valid(address);
        }
        let mut none = Vec::new();
        if self.matches_address_prefix(&token, 0, &mut none) {
            AddressStatus::Incomplete
        } else {
            AddressStatus::Invalid
        }
    }

    /// Canonical addresses for the profile that start with `text`, in memory
    /// order, capped at `limit`.
    pub fn suggest_addresses(&self, text: &str, limit: usize) -> Vec<String> {
        let token = text.trim().to_ascii_uppercase();
        if token.is_empty() || limit == 0 {
            return Vec::new();
        }
        let mut suggestions = Vec::new();
        self.matches_address_prefix(&token, limit, &mut suggestions);
        suggestions
    }

    /// One-pass status and suggestions for autocomplete widgets.
    pub fn assist_address(&self, text: &str, limit: usize) -> AddressAssist {
        let token = text.trim().to_ascii_uppercase();
        if token.is_empty() {
            return AddressAssist {
                status: AddressStatus::Empty,
                suggestions: Vec::new(),
            };
        }
        let mut suggestions = Vec::new();
        let matched = self.matches_address_prefix(&token, limit, &mut suggestions);
        let status = match self.address(&token) {
            Ok(address) => AddressStatus::Valid(address),
            Err(_) if matched => AddressStatus::Incomplete,
            Err(_) => AddressStatus::Invalid,
        };
        AddressAssist {
            status,
            suggestions,
        }
    }

    fn matches_address_prefix(&self, token: &str, limit: usize, out: &mut Vec<String>) -> bool {
        let mut found = false;
        for area in Area::ALL {
            if area == System {
                for &bit in &SYSTEM_BITS {
                    if bit.starts_with(token) {
                        found = true;
                        if out.len() < limit {
                            out.push(bit.to_string());
                        }
                        if out.len() >= limit {
                            return true;
                        }
                    }
                }
                continue;
            }
            let count = self.memory.count(area);
            if count == 0 {
                continue;
            }
            let (base, suffix) = address_shape(area);
            let Some((prefix, notation)) = self.syntax.prefix(base) else {
                continue;
            };
            if !prefix.starts_with(token) && !token.starts_with(prefix) {
                continue;
            }
            for index in 0..count {
                let text = format!("{prefix}{}{suffix}", notation.format(index));
                if text.starts_with(token) {
                    found = true;
                    if out.len() < limit {
                        out.push(text);
                    }
                    if out.len() >= limit {
                        return true;
                    }
                }
            }
        }
        // Explicit field spellings accepted by `address`: T0.Q, C0.Q and C0.QU.
        for (area, aliases) in [(TimerQ, &[".Q"][..]), (CounterQ, &[".Q", ".QU"][..])] {
            let count = self.memory.count(area);
            let Some((prefix, notation)) = self.syntax.prefix(area) else {
                continue;
            };
            if count == 0 || (!prefix.starts_with(token) && !token.starts_with(prefix)) {
                continue;
            }
            for index in 0..count {
                let base = format!("{prefix}{}", notation.format(index));
                for suffix in aliases {
                    let text = format!("{base}{suffix}");
                    if text.starts_with(token) {
                        found = true;
                        if out.len() < limit {
                            out.push(text);
                        }
                        if out.len() >= limit {
                            return true;
                        }
                    }
                }
            }
        }
        found
    }
}

fn address_shape(area: Area) -> (Area, &'static str) {
    match area {
        TimerIn => (TimerQ, ".IN"),
        TimerPt => (TimerQ, ".PT"),
        TimerEt => (TimerQ, ".ET"),
        CounterCv => (CounterQ, ".CV"),
        CounterDown => (CounterQ, ".QD"),
        area => (area, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_every_address() -> Result<(), Error> {
        for &(id, text) in crate::BUILTINS {
            let p = Profile::parse(&text.replace('\n', "\r\n"))?;
            assert_eq!(p, Profile::builtin(id)?);
            for addr in p.memory.addresses() {
                assert_eq!(p.address(&p.format(addr))?, addr);
            }
        }
        Ok(())
    }

    #[test]
    fn rejects_wrong_syntax_ranges_and_octal() -> Result<(), Error> {
        let fx = Profile::builtin("mitsubishi")?;
        assert_eq!(fx.address("X10")?, Address::new(Input, 8));
        for bad in ["X8", "Y9", "X40", "I0.0", "X-1", "T0.CV", "D128", "X"] {
            assert!(fx.address(bad).is_err(), "{bad}");
        }
        let clic = Profile::builtin("clic")?;
        assert!(clic.address("Q5").is_err());
        assert!(clic.address("I0").is_err());
        for (id, text) in [
            ("siemens", "I0.8"),
            ("iec", "MW10"),
            ("slc", "B3:0/16"),
            ("slc", "I:18446744073709551615/1"),
        ] {
            assert!(Profile::builtin(id)?.address(text).is_err());
        }
        Ok(())
    }

    #[test]
    fn slc_timer_status_bits() -> Result<(), Error> {
        let slc = Profile::builtin("slc")?;
        assert_eq!(slc.address("T4:0/EN")?, Address::new(TimerIn, 0));
        assert_eq!(slc.address("T4:0/DN")?, Address::new(TimerQ, 0));
        assert_eq!(slc.address("t4:3/dn")?, Address::new(TimerQ, 3));
        assert_eq!(slc.address("T4:2.ACC")?, Address::new(TimerEt, 2));
        assert_eq!(slc.address("T4:2.PRE")?, Address::new(TimerPt, 2));
        assert_eq!(
            slc.timer_bit("T4:0/EN"),
            Some((Address::new(TimerQ, 0), TimerBit::Enable))
        );
        assert_eq!(
            slc.timer_bit("T4:0/TT"),
            Some((Address::new(TimerQ, 0), TimerBit::Timing))
        );
        assert_eq!(
            slc.timer_bit("T4:0/DN"),
            Some((Address::new(TimerQ, 0), TimerBit::Done))
        );
        assert_eq!(TimerBit::Timing.address(Address::new(TimerQ, 0)), None);
        assert_eq!(
            TimerBit::Enable.address(Address::new(TimerQ, 0)),
            Some(Address::new(TimerIn, 0))
        );
        assert_eq!(
            TimerBit::Done.address(Address::new(TimerQ, 0)),
            Some(Address::new(TimerQ, 0))
        );
        assert!(slc.address("T4:0/TT").is_err());
        assert!(slc.is_address_like("T4:0/TT"));
        assert!(slc.is_address_like("T4:0/EN"));
        assert!(!slc.is_address_like("T4:0/XX"));
        assert!(slc.timer_bit("T4:64/TT").is_none());
        assert!(slc.address("T4:0/XX").is_err());
        let siemens = Profile::builtin("siemens")?;
        assert!(siemens.timer_bit("T0/TT").is_none());
        assert!(siemens.address("T0/EN").is_err());
        assert!(siemens.address("T0.DN").is_err());
        Ok(())
    }

    #[test]
    fn rejects_invalid_timing() {
        assert!(
            Profile::parse(
                &crate::BUILTINS[0]
                    .1
                    .replace("watchdog_us = 50000", "watchdog_us = 0")
            )
            .is_err()
        );
    }
}
