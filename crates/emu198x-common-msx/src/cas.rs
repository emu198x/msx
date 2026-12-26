//! `.cas` tape images, as the sound a cassette recorder plays.
//!
//! An image holds the bytes of each record on the tape, but not its timing. This
//! plays them at 1200 baud, the MSX's default, with the gaps and leaders an MSX
//! leaves when it saves.

use emu198x_tape_playback::TapeSpan;
use format198x_microsoft_msx_cassette::{GAP_MS, Record, Speed, read_cas};

use crate::CPU_CLOCK_HZ;

/// Turn a `.cas` image into spans, in the MSX's CPU T-states.
///
/// # Errors
///
/// Returns why the image could not be read.
pub fn cas_to_stream(image: &[u8]) -> Result<Vec<TapeSpan>, String> {
    let records = read_cas(image).map_err(|e| e.to_string())?;
    Ok(records_to_stream(&records, Speed::Baud1200))
}

/// Turn records into spans, in the MSX's CPU T-states, at either speed.
#[must_use]
pub fn records_to_stream(records: &[Record], speed: Speed) -> Vec<TapeSpan> {
    let mut tape = Tape::default();
    let half = u64::from(speed.half_wave_ns());
    for record in records {
        tape.silence(u64::from(GAP_MS) * 1_000_000);
        for _ in 0..speed.leader_waves(record.leader) {
            tape.wave(half);
        }
        for &byte in &record.data {
            // A start bit, the byte from its lowest bit up, and two stop bits.
            let bits = (u16::from(byte) << 1) | 0x600;
            for bit in 0..11 {
                if bits >> bit & 1 == 1 {
                    tape.wave(half);
                    tape.wave(half);
                } else {
                    tape.wave(half * 2);
                }
            }
        }
    }
    tape.spans
}

/// Spans, placed by total time so that rounding never adds up.
#[derive(Default)]
struct Tape {
    spans: Vec<TapeSpan>,
    ns: u64,
    tstates: u64,
}

impl Tape {
    fn tstates_for(&mut self, ns: u64) -> u32 {
        self.ns += ns;
        let end = self.ns * u64::from(CPU_CLOCK_HZ) / 1_000_000_000;
        let length = end - self.tstates;
        self.tstates = end;
        u32::try_from(length).unwrap_or(u32::MAX)
    }

    fn silence(&mut self, ns: u64) {
        let duration = self.tstates_for(ns);
        self.spans.push(TapeSpan::Level {
            duration,
            level: false,
        });
    }

    fn wave(&mut self, half_ns: u64) {
        for _ in 0..2 {
            let duration = self.tstates_for(half_ns);
            self.spans.push(TapeSpan::Pulse(duration));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use format198x_microsoft_msx_cassette::Leader;

    fn length(span: &TapeSpan) -> u64 {
        match span {
            TapeSpan::Pulse(d) | TapeSpan::Level { duration: d, .. } => u64::from(*d),
            TapeSpan::Stop => 0,
        }
    }

    #[test]
    fn a_byte_is_a_zero_its_bits_and_two_ones() {
        let record = Record {
            leader: Leader::Short,
            data: vec![0b0000_0101],
        };
        let spans = records_to_stream(&[record], Speed::Baud1200);
        assert!(matches!(spans[0], TapeSpan::Level { level: false, .. }));
        let leader = usize::from(Speed::Baud1200.leader_waves(Leader::Short)) * 2;
        let bits = &spans[1 + leader..];
        // Half a short wave is 745.7 T-states, and half a long one 1,491.5.
        let shape: String = bits
            .iter()
            .map(|s| if length(s) < 1_000 { 's' } else { 'L' })
            .collect();
        let (one, zero) = ("ssss", "LL");
        let expected = [zero, one, zero, one, zero, zero, zero, zero, zero, one, one];
        assert_eq!(shape, expected.concat());
    }

    #[test]
    fn rounding_does_not_add_up() {
        let record = Record {
            leader: Leader::Long,
            data: vec![0x55; 10_000],
        };
        let spans = records_to_stream(&[record], Speed::Baud1200);
        let bits: u64 = 10_000 * 11;
        let half = u64::from(Speed::Baud1200.half_wave_ns());
        let waves = u64::from(Speed::Baud1200.leader_waves(Leader::Long));
        let ns = u64::from(GAP_MS) * 1_000_000 + waves * 2 * half + bits * 4 * half;
        let total: u64 = spans.iter().map(length).sum();
        assert_eq!(total, ns * u64::from(CPU_CLOCK_HZ) / 1_000_000_000);
    }

    #[test]
    fn other_files_are_refused() {
        assert!(cas_to_stream(b"not a tape at all").is_err());
    }
}
