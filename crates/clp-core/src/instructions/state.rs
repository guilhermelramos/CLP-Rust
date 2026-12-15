//! Deterministic little-endian encoding for instruction snapshots.
use crate::Error;

pub(super) fn invalid_state() -> Error {
    Error::Invalid("Estado de instrução inválido".into())
}

pub(super) struct Writer(Vec<u8>);

impl Writer {
    pub(super) fn new() -> Self {
        Self(Vec::new())
    }

    pub(super) fn bool(&mut self, value: bool) {
        self.0.push(u8::from(value));
    }

    pub(super) fn u64(&mut self, value: u64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub(super) fn f64(&mut self, value: f64) {
        self.0.extend_from_slice(&value.to_bits().to_le_bytes());
    }

    pub(super) fn opt_u64(&mut self, value: Option<u64>) {
        match value {
            Some(value) => {
                self.bool(true);
                self.u64(value);
            }
            None => self.bool(false),
        }
    }

    pub(super) fn opt_sample(&mut self, value: Option<(u64, f64)>) {
        match value {
            Some((time, sample)) => {
                self.bool(true);
                self.u64(time);
                self.f64(sample);
            }
            None => self.bool(false),
        }
    }

    pub(super) fn finish(self) -> Vec<u8> {
        self.0
    }
}

pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let end = self.pos.checked_add(N).ok_or_else(invalid_state)?;
        let slice = self.bytes.get(self.pos..end).ok_or_else(invalid_state)?;
        self.pos = end;
        slice.try_into().map_err(|_| invalid_state())
    }

    pub(super) fn bool(&mut self) -> Result<bool, Error> {
        match self.take::<1>()?[0] {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(invalid_state()),
        }
    }

    pub(super) fn u64(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(self.take::<8>()?))
    }

    pub(super) fn f64(&mut self) -> Result<f64, Error> {
        Ok(f64::from_bits(self.u64()?))
    }

    pub(super) fn opt_u64(&mut self) -> Result<Option<u64>, Error> {
        if self.bool()? {
            Ok(Some(self.u64()?))
        } else {
            Ok(None)
        }
    }

    pub(super) fn opt_sample(&mut self) -> Result<Option<(u64, f64)>, Error> {
        if self.bool()? {
            let time = self.u64()?;
            let sample = self.f64()?;
            Ok(Some((time, sample)))
        } else {
            Ok(None)
        }
    }

    pub(super) fn finish(self) -> Result<(), Error> {
        if self.pos == self.bytes.len() {
            Ok(())
        } else {
            Err(invalid_state())
        }
    }
}
