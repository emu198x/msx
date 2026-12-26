//! A blank tape with RECORD pressed, and reading back what an MSX saved on it.
//!
//! The tape keeps the length of each half wave, as the sound would. The bytes
//! are worked out only when they are asked for, so a program that writes a
//! format of its own is still recorded faithfully.

use format198x_microsoft_msx_cassette::{Leader, Record, Speed, write_cas};
use serde::{Deserialize, Serialize};

use crate::CPU_CLOCK_HZ;

/// Short half waves in a row that make a leader. The shortest an MSX writes
/// has 7,680.
const LEADER: usize = 256;
/// Half waves in the two stop bits.
const STOP_BITS: usize = 8;

/// What has been recorded so far. Lengths are in the MSX's CPU T-states, and
/// count only while the motor runs and RECORD is down.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recording {
    halves: Vec<u32>,
    level: bool,
    held: u32,
    recording: bool,
}

impl Recording {
    /// A blank tape with RECORD down, and the signal now at `level`.
    #[must_use]
    pub const fn new(level: bool) -> Self {
        Self {
            halves: Vec::new(),
            level,
            held: 0,
            recording: true,
        }
    }

    /// Press RECORD (`true`) or STOP.
    pub const fn set_recording(&mut self, recording: bool) {
        self.recording = recording;
    }

    /// Whether RECORD is down.
    #[must_use]
    pub const fn is_recording(&self) -> bool {
        self.recording
    }

    /// Half waves on the tape.
    #[must_use]
    pub fn half_waves(&self) -> usize {
        self.halves.len()
    }

    /// Move the tape one T-state past the head, with the signal at `level`.
    pub fn tick(&mut self, level: bool) {
        self.held = self.held.saturating_add(1);
        if level != self.level {
            self.halves.push(self.held);
            self.held = 0;
            self.level = level;
        }
    }

    /// The tape as a `.cas` image, or `None` if nothing was saved.
    ///
    /// A save that was cut short gives the bytes that reached the tape.
    ///
    /// # Errors
    ///
    /// Returns why a `.cas` image can't hold the recording: it isn't in the
    /// MSX's own format, or its bytes include the image's own marker.
    pub fn to_cas(&self) -> Result<Option<Vec<u8>>, String> {
        let records = records(&self.halves)?;
        if records.is_empty() {
            return Ok(None);
        }
        write_cas(&records).map(Some).map_err(|e| e.to_string())
    }
}

/// The records in a run of half waves.
fn records(halves: &[u32]) -> Result<Vec<Record>, String> {
    let mut records = Vec::new();
    let mut at = 0;
    while let Some(window) = halves.get(at..at + LEADER) {
        let (low, high) = window
            .iter()
            .fold((u32::MAX, 0), |(l, h), &n| (l.min(n), h.max(n)));
        if u64::from(high) * 2 > u64::from(low) * 3 {
            at += 1;
            continue;
        }
        let total: u64 = window.iter().map(|&n| u64::from(n)).sum();
        // Between a short half wave and one twice as long.
        let long = u32::try_from(total * 3 / 2 / LEADER as u64).unwrap_or(u32::MAX);
        let start = at;
        while halves.get(at).is_some_and(|&n| n < long) {
            at += 1;
        }
        let waves = (at - start) / 2;
        let data = bytes(halves, &mut at, long)?;
        if !data.is_empty() {
            let leader = if waves > long_leader(long) {
                Leader::Long
            } else {
                Leader::Short
            };
            records.push(Record { leader, data });
        }
    }
    Ok(records)
}

/// The bytes from `at`, which is left after them.
fn bytes(halves: &[u32], at: &mut usize, long: u32) -> Result<Vec<u8>, String> {
    let is_long = |at: usize| halves.get(at).map(|&n| n >= long);
    let mut data = Vec::new();
    while is_long(*at) == Some(true) && is_long(*at + 1) == Some(true) {
        *at += 2;
        let mut byte = 0;
        for bit in 0..8 {
            let one = match is_long(*at) {
                Some(long) => !long,
                None => return Ok(data),
            };
            for half in 0..if one { 4 } else { 2 } {
                match is_long(*at + half) {
                    Some(long) if long != one => {}
                    None => {
                        *at = halves.len();
                        return Ok(data);
                    }
                    Some(_) => {
                        return Err(
                            "The recording isn't in the MSX's own tape format, so it can't be \
                             kept as a .cas file."
                                .to_owned(),
                        );
                    }
                }
            }
            *at += if one { 4 } else { 2 };
            byte |= u8::from(one) << bit;
        }
        data.push(byte);
        // The last of these can last into the silence after the record.
        *at = (*at + STOP_BITS).min(halves.len());
    }
    Ok(data)
}

/// Waves midway between a short leader and a long one, at the tape's speed.
fn long_leader(long: u32) -> usize {
    let half =
        |speed: Speed| u64::from(speed.half_wave_ns()) * u64::from(CPU_CLOCK_HZ) / 1_000_000_000;
    let midway = (half(Speed::Baud1200) + half(Speed::Baud2400)) / 2;
    let speed = if u64::from(long) * 2 / 3 < midway {
        Speed::Baud2400
    } else {
        Speed::Baud1200
    };
    let waves = |leader| usize::from(speed.leader_waves(leader));
    usize::midpoint(waves(Leader::Short), waves(Leader::Long))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cas::records_to_stream;
    use emu198x_tape_playback::TapeSpan;
    use format198x_microsoft_msx_cassette::{CAS_SYNC, CassetteFile, Contents};

    fn half_waves(records: &[Record], speed: Speed) -> Vec<u32> {
        records_to_stream(records, speed)
            .iter()
            .map(|span| match span {
                TapeSpan::Pulse(n) | TapeSpan::Level { duration: n, .. } => *n,
                TapeSpan::Stop => 0,
            })
            .collect()
    }

    fn file() -> Vec<Record> {
        let file = CassetteFile {
            name: b"DATA".to_vec(),
            contents: Contents::Binary {
                load_address: 0x9000,
                entry_address: 0x9000,
                data: (0..=255).collect(),
            },
        };
        file.to_records().expect("records")
    }

    #[test]
    fn a_recording_reads_back_at_either_speed() {
        for speed in [Speed::Baud1200, Speed::Baud2400] {
            assert_eq!(records(&half_waves(&file(), speed)), Ok(file()));
        }
    }

    #[test]
    fn stray_edges_between_records_are_passed_over() {
        let mut halves = vec![90, 4_000, 12];
        halves.extend(half_waves(&file(), Speed::Baud1200));
        halves.extend([300_000, 5]);
        assert_eq!(records(&halves), Ok(file()));
        assert_eq!(records(&[90, 4_000, 12]), Ok(vec![]));
    }

    #[test]
    fn a_save_cut_short_keeps_its_whole_bytes() {
        let whole = half_waves(&file(), Speed::Baud1200);
        // The silence before the next leader ends the last half wave here.
        for cut in [1, 5, 60] {
            let found = records(&whole[..whole.len() - cut]).expect("records");
            let last = &file()[1].data;
            let kept = &found[1].data;
            assert!(last.starts_with(kept), "{cut}");
            assert!(last.len() - kept.len() <= cut / 40 + 1, "{cut}");
        }
    }

    #[test]
    fn another_format_is_refused() {
        let mut halves = half_waves(&file(), Speed::Baud1200);
        let end = halves.len() - 100;
        // One long half wave where the format has two.
        let odd = halves[end..].iter().position(|&n| n > 1_000).expect("zero") + end;
        halves.remove(odd);
        assert!(records(&halves).is_err());
    }

    #[test]
    fn bytes_a_cas_image_cannot_hold_are_an_error() {
        let record = Record {
            leader: Leader::Short,
            data: CAS_SYNC.to_vec(),
        };
        let mut tape = Recording::new(false);
        tape.halves = half_waves(&[record], Speed::Baud1200);
        assert!(tape.to_cas().is_err());
        assert_eq!(Recording::new(false).to_cas(), Ok(None));
    }
}
