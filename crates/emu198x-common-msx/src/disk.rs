//! A floppy disk interface: a disk ROM and a WD2793, both in one slot.
//!
//! The MSX standard names no disk controller. The disk ROM hides whichever one
//! the maker chose, so each interface wires its own. This is the wiring Philips
//! and Sony shared. The ROM is at `$4000-$7FFF`, with the controller over its
//! last eight bytes:
//!
//! | Address | Read                        | Write            |
//! |---------|-----------------------------|------------------|
//! | `$7FF8` | status                      | command          |
//! | `$7FF9` | track                       | track            |
//! | `$7FFA` | sector                      | sector           |
//! | `$7FFB` | data                        | data             |
//! | `$7FFC` | side, bit 0                 | the same         |
//! | `$7FFD` | drive, motor, disk change   | the same         |
//! | `$7FFF` | bit 7 `/DRQ`, bit 6 `/IRQ`  |                  |
//!
//! `$7FFD` holds the drive in bits 0-1 (0 is drive A, 1 is drive B, and the
//! others select nothing), the disk-change flag in bit 2, the drive's light in
//! bit 6 and the motor in bit 7. The flag reads 0 after a disk change, and
//! writing 0 to it clears it.
//!
//! The registers answer at `$BFF8-$BFFF` too, where the Philips ROM uses them
//! while it loads into page 1.
//!
//! Sources: *HBD-50 Service Manual* (Sony), chapter 3, for the registers;
//! *VG8235/00/02/19 Service Manual* (Philips) for the ROM's slot and the drive;
//! the VG-8235's disk ROM for the second page; *WD279X-02 Floppy Disk
//! Formatter/Controller Family* (Western Digital) for the status bits.
//!
//! # Not modelled
//!
//! - The head moves at once, whatever step rate a command asks for.
//! - A format can't change the number or size of an image's sectors, and it
//!   doesn't wait for the index hole.
//! - The status register's Head Loaded bit is always 0.
//! - Data the CPU is late to collect waits for it, so Lost Data happens only
//!   when the CPU stops part-way through formatting a track.

use emu198x_western_digital_wd1770::Wd1770;
use format198x_fat12::Layout;
use serde::{Deserialize, Serialize};

use crate::SlotAddress;

pub use emu198x_western_digital_wd1770::Disk;

/// Bytes in a disk ROM.
pub const DISK_ROM_SIZE: usize = 0x4000;

const SECTOR_SIZE: usize = 512;
const TRACKS: usize = 80;

/// CPU cycles between bytes: 32 µs in double density, at 3.579545 MHz.
const BYTE_TSTATES: u32 = 115;
/// CPU cycles to step one track at the WD2793's fastest rate, 6 ms.
const STEP_TSTATES: u32 = 21_477;
/// Steps a Restore takes before it gives up on finding track 0.
const RESTORE_STEPS: u32 = 255;

const STATUS_BUSY: u8 = 0x01;
const STATUS_INDEX_OR_DRQ: u8 = 0x02;
const STATUS_TRACK_0: u8 = 0x04;
const STATUS_WRITE_PROTECT: u8 = 0x40;
const STATUS_NOT_READY: u8 = 0x80;

const DRIVE_MASK: u8 = 0x03;
const DISK_UNCHANGED: u8 = 0x04;
const MOTOR_ON: u8 = 0x80;

/// The drive a board has built in, and the slot its interface is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltInDrive {
    /// Where the disk ROM and the controller are.
    pub slot: SlotAddress,
    /// Whether the drive has a head for each side.
    pub double_sided: bool,
}

/// Reads a disk image: the sectors of an 80-track disk in order, 8 or 9 to a
/// track, on one side or two.
///
/// # Errors
///
/// Returns why the image isn't a 3.5-inch MSX disk.
pub fn disk_from_image(bytes: &[u8], writable: bool) -> Result<Disk, String> {
    let (sides, sectors) = match bytes.len() / SECTOR_SIZE {
        640 => (1, 8),
        720 => (1, 9),
        1280 => (2, 8),
        1440 => (2, 9),
        _ => (0, 0),
    };
    if sides == 0 || !bytes.len().is_multiple_of(SECTOR_SIZE) {
        return Err(format!(
            "this disk image is {} bytes, and a 3.5-inch MSX disk is 320, 360, 640 or 720 KB",
            bytes.len()
        ));
    }
    // A 40-track, two-sided disk is the same size as an 80-track, one-sided one.
    // The first byte of its file allocation table tells them apart.
    if matches!(bytes[SECTOR_SIZE], 0xFC..=0xFF) && bytes[SECTOR_SIZE + 1..][..2] == [0xFF; 2] {
        return Err("this is a 40-track disk, for a 5.25-inch drive".to_owned());
    }
    Ok(Disk::new(bytes.to_vec(), TRACKS, sides, sectors, SECTOR_SIZE).write_protected(!writable))
}

/// The image of an empty, formatted disk: 360 KB, or 720 KB for a double-sided
/// drive.
///
/// # Panics
///
/// Never: an empty disk always fits its own layout.
#[must_use]
pub fn blank_disk_image(double_sided: bool) -> Vec<u8> {
    let mut disk = format198x_fat12::Disk::new(if double_sided {
        Layout::DOUBLE_SIDED_720K
    } else {
        Layout::SINGLE_SIDED_360K
    });
    disk.boot[..11].copy_from_slice(b"\xEB\xFE\x90EMU198X ");
    // The disk ROM calls this byte of the boot sector to let a disk start
    // itself. This one returns, so BASIC starts.
    disk.boot[30] = 0xC9;
    disk.write().expect("an empty disk fits its own layout")
}

/// A disk ROM, its controller and one drive.
#[derive(Clone, Serialize, Deserialize)]
pub struct DiskInterface {
    slot: SlotAddress,
    double_sided: bool,
    rom: Vec<u8>,
    controller: Wd1770,
    /// `$7FFC` as last written.
    side_select: u8,
    /// `$7FFD` as last written.
    drive_select: u8,
    disk_changed: bool,
    /// Whether the status register shows a head movement's bits.
    head_command: bool,
    /// CPU cycles left of a head movement on a drive that isn't there.
    missing_drive_tstates: u32,
}

impl DiskInterface {
    /// Fits `rom` where `drive` says, with no disk in.
    ///
    /// # Errors
    ///
    /// Returns an error if the ROM isn't 16 KB.
    pub fn new(drive: BuiltInDrive, rom: Vec<u8>) -> Result<Self, String> {
        if rom.len() != DISK_ROM_SIZE {
            return Err(format!(
                "disk ROM is {} bytes; expected {DISK_ROM_SIZE}",
                rom.len()
            ));
        }
        let mut controller = Wd1770::new();
        controller.set_byte_cycles(BYTE_TSTATES);
        controller.reset();
        Ok(Self {
            slot: drive.slot,
            double_sided: drive.double_sided,
            rom,
            controller,
            side_select: 0,
            drive_select: 0,
            disk_changed: false,
            head_command: true,
            missing_drive_tstates: 0,
        })
    }

    /// Where the disk ROM and the controller are.
    #[must_use]
    pub const fn slot(&self) -> SlotAddress {
        self.slot
    }

    /// Whether `addr` in `slot` is this interface's. It has only the middle two
    /// pages: the HB-F1XD's SUB-ROM is in the first page of the same slot.
    pub(crate) fn answers(&self, slot: SlotAddress, addr: u16) -> bool {
        self.slot == slot && (0x4000..0xC000).contains(&addr)
    }

    /// The disk ROM.
    #[must_use]
    pub fn rom(&self) -> &[u8] {
        &self.rom
    }

    /// Puts a disk in the drive, in place of any that was there.
    pub fn insert_disk(&mut self, disk: Disk) {
        self.controller.insert_disk(0, disk);
        self.disk_changed = true;
    }

    /// Takes the disk out, with everything written to it.
    pub fn eject_disk(&mut self) -> Option<Disk> {
        let disk = self.controller.eject_disk(0);
        self.disk_changed |= disk.is_some();
        disk
    }

    /// The disk in the drive.
    #[must_use]
    pub fn disk(&self) -> Option<&Disk> {
        self.controller.disk(0)
    }

    /// Whether the drive's motor is running.
    #[must_use]
    pub const fn motor_on(&self) -> bool {
        self.drive_select & MOTOR_ON != 0
    }

    /// The track the head is over.
    #[must_use]
    pub fn head_track(&self) -> u8 {
        self.controller.head_track()
    }

    /// Whether drive A, the only one here, is selected.
    const fn drive_selected(&self) -> bool {
        self.drive_select & DRIVE_MASK == 0
    }

    fn ready(&self) -> bool {
        self.drive_selected() && self.motor_on() && self.disk().is_some()
    }

    /// The register at `addr`, if one is there.
    fn register(addr: u16) -> Option<u8> {
        matches!(addr, 0x7FF8..=0x7FFF | 0xBFF8..=0xBFFF).then_some((addr & 0x07) as u8)
    }

    /// What the CPU reads at `addr`. Reading a register can change it.
    pub(crate) fn read(&mut self, addr: u16) -> u8 {
        match Self::register(addr) {
            Some(0) => {
                let status = self.controller.read(0);
                self.status(status)
            }
            Some(register @ 1..=3) => self.controller.read(register),
            _ => self.peek(addr),
        }
    }

    /// What the CPU would read at `addr`, changing nothing.
    pub(crate) fn peek(&self, addr: u16) -> u8 {
        match Self::register(addr) {
            Some(0) => self.status(self.controller.peek_status()),
            Some(1) => self.controller.track_register(),
            // The controller has no other way to look at these two.
            Some(register @ 2..=3) => self.controller.clone().read(register),
            Some(4) => self.side_select,
            Some(5) => {
                let unchanged = if self.disk_changed { 0 } else { DISK_UNCHANGED };
                self.drive_select & !DISK_UNCHANGED | unchanged
            }
            Some(7) => {
                let data = if self.controller.drq() { 0 } else { 0x80 };
                let interrupt = if self.interrupt() { 0 } else { 0x40 };
                0x3F | data | interrupt
            }
            Some(_) => 0xFF,
            None if (0x4000..0x8000).contains(&addr) => self
                .rom
                .get(usize::from(addr - 0x4000))
                .copied()
                .unwrap_or(0xFF),
            None => 0xFF,
        }
    }

    pub(crate) fn write(&mut self, addr: u16, value: u8) {
        match Self::register(addr) {
            Some(0) => self.command(value),
            Some(register @ 1..=3) => self.controller.write(register, value),
            Some(4) => {
                self.side_select = value;
                self.controller
                    .set_side(if self.double_sided { value & 1 } else { 0 });
            }
            Some(5) => {
                self.drive_select = value;
                self.disk_changed &= value & DISK_UNCHANGED != 0;
                // Position 1 stands for any drive that isn't fitted.
                self.controller
                    .set_drive(usize::from(!self.drive_selected()));
            }
            _ => {}
        }
    }

    fn command(&mut self, command: u8) {
        let force_interrupt = command & 0xF0 == 0xD0;
        if self.missing_drive_tstates > 0 && !force_interrupt {
            return;
        }
        self.missing_drive_tstates = 0;
        self.head_command = command & 0x80 == 0 || force_interrupt;
        if command & 0x80 == 0 && !self.drive_selected() {
            // Nothing says the head has reached track 0, so a Restore keeps
            // stepping. The disk ROM counts drives by how long it takes.
            let steps = if command & 0xF0 == 0 {
                RESTORE_STEPS
            } else {
                1
            };
            self.missing_drive_tstates = steps * STEP_TSTATES;
            // The command clears the last one's interrupt.
            self.controller.read(0);
        } else {
            self.controller.write(0, command);
        }
    }

    fn interrupt(&self) -> bool {
        self.missing_drive_tstates == 0 && self.controller.intrq()
    }

    /// The WD2793's status register, from the WD1770's. They differ in bit 7,
    /// which is Not Ready here and Motor On there.
    fn status(&self, controller: u8) -> u8 {
        let not_ready = if self.ready() { 0 } else { STATUS_NOT_READY };
        if self.missing_drive_tstates > 0 {
            return STATUS_BUSY | STATUS_NOT_READY;
        }
        let mut status = controller & !STATUS_NOT_READY | not_ready;
        if self.head_command {
            if !self.drive_selected() {
                status &= !STATUS_TRACK_0;
            }
            if not_ready != 0 {
                status &= !STATUS_INDEX_OR_DRQ;
            }
            if self.drive_selected() && self.disk().is_some_and(Disk::is_write_protected) {
                status |= STATUS_WRITE_PROTECT;
            }
        }
        status
    }

    /// Advances the controller by one CPU cycle.
    pub(crate) fn tick(&mut self) {
        if self.missing_drive_tstates > 0 {
            self.missing_drive_tstates -= 1;
            if self.missing_drive_tstates == 0 {
                self.controller.write(0, 0xD0);
            }
        }
        self.controller.tick();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS: u16 = 0x7FF8;
    const SECTOR: u16 = 0x7FFA;
    const DATA: u16 = 0x7FFB;
    const SIDE: u16 = 0x7FFC;
    const DRIVE: u16 = 0x7FFD;
    const LINES: u16 = 0x7FFF;

    /// Each sector is filled with its own number.
    fn image(sectors: usize) -> Vec<u8> {
        (0..sectors)
            .flat_map(|sector| [sector as u8; SECTOR_SIZE])
            .collect()
    }

    fn interface(double_sided: bool, image: Option<&[u8]>) -> DiskInterface {
        let drive = BuiltInDrive {
            slot: SlotAddress::expanded(3, 3),
            double_sided,
        };
        let mut disk = DiskInterface::new(drive, vec![0xA5; DISK_ROM_SIZE]).expect("16 KB ROM");
        if let Some(image) = image {
            disk.insert_disk(disk_from_image(image, true).expect("a good image"));
        }
        for _ in 0..1000 {
            disk.tick();
        }
        disk.write(DRIVE, 0xC4);
        disk
    }

    /// Runs a read command as the disk ROM does, returning the data and status.
    fn read_sector(disk: &mut DiskInterface, sector: u8) -> (Vec<u8>, u8) {
        disk.write(SECTOR, sector);
        disk.write(STATUS, 0x80);
        let mut data = Vec::new();
        for _ in 0..200_000 {
            disk.tick();
            let lines = disk.read(LINES);
            if lines & 0x40 == 0 {
                return (data, disk.read(STATUS));
            }
            if lines & 0x80 == 0 {
                data.push(disk.read(DATA));
            }
        }
        panic!("the command never finished");
    }

    #[test]
    fn it_answers_only_in_the_middle_two_pages_of_its_slot() {
        let slot = SlotAddress::expanded(3, 0);
        let drive = BuiltInDrive {
            slot,
            double_sided: true,
        };
        let drive = DiskInterface::new(drive, vec![0; DISK_ROM_SIZE]).expect("a 16 KB ROM");
        for (address, answers) in [
            (0x0000, false),
            (0x3FFF, false),
            (0x4000, true),
            (0xBFFF, true),
            (0xC000, false),
        ] {
            assert_eq!(drive.answers(slot, address), answers, "{address:04X}");
            assert!(!drive.answers(SlotAddress::expanded(3, 3), address));
        }
    }

    #[test]
    fn a_good_read_ends_with_a_clear_status() {
        let mut disk = interface(false, Some(&image(720)));
        assert_eq!(read_sector(&mut disk, 4), (vec![3; SECTOR_SIZE], 0));
    }

    #[test]
    fn a_double_sided_drive_reads_both_sides_and_a_single_sided_one_does_not() {
        let image = image(1440);
        for (double_sided, sector) in [(true, 9), (false, 0)] {
            let mut disk = interface(double_sided, Some(&image));
            disk.write(SIDE, 1);
            assert_eq!(read_sector(&mut disk, 1).0, vec![sector; SECTOR_SIZE]);
        }
    }

    #[test]
    fn a_write_changes_the_disk() {
        let mut disk = interface(false, Some(&image(720)));
        disk.write(SECTOR, 2);
        disk.write(STATUS, 0xA0);
        for _ in 0..200_000 {
            disk.tick();
            let lines = disk.read(LINES);
            if lines & 0x40 == 0 {
                break;
            }
            if lines & 0x80 == 0 {
                disk.write(DATA, 0x5A);
            }
        }
        assert_eq!(disk.read(STATUS), 0);
        let data = disk.disk().expect("a disk").data();
        assert_eq!(data[SECTOR_SIZE..][..SECTOR_SIZE], [0x5A; SECTOR_SIZE]);
        assert_eq!(data[2 * SECTOR_SIZE], 2);
    }

    #[test]
    fn a_read_only_disk_refuses_writes() {
        let mut disk = interface(false, None);
        disk.insert_disk(disk_from_image(&image(720), false).expect("a good image"));
        disk.write(STATUS, 0xA0);
        for _ in 0..1000 {
            disk.tick();
        }
        assert_eq!(disk.read(STATUS), STATUS_WRITE_PROTECT);
    }

    #[test]
    fn an_empty_or_stopped_drive_is_not_ready() {
        let mut empty = interface(false, None);
        assert_ne!(read_sector(&mut empty, 1).1 & STATUS_NOT_READY, 0);
        let mut stopped = interface(false, Some(&image(720)));
        stopped.write(DRIVE, 0x04);
        assert_ne!(stopped.read(STATUS) & STATUS_NOT_READY, 0);
    }

    #[test]
    fn restoring_a_missing_drive_takes_until_it_gives_up() {
        let mut disk = interface(false, Some(&image(720)));
        disk.write(DRIVE, 0xC1);
        disk.write(STATUS, 0x00);
        for _ in 0..3_579_545 {
            disk.tick();
        }
        assert_ne!(
            disk.read(STATUS) & STATUS_BUSY,
            0,
            "still looking after a second"
        );
        disk.write(STATUS, 0xD0);
        assert_eq!(disk.read(STATUS) & (STATUS_BUSY | STATUS_TRACK_0), 0);
        disk.write(DRIVE, 0xC4);
        disk.write(STATUS, 0x00);
        for _ in 0..1000 {
            disk.tick();
        }
        assert_eq!(
            disk.read(STATUS) & (STATUS_BUSY | STATUS_TRACK_0),
            STATUS_TRACK_0
        );
    }

    #[test]
    fn the_change_flag_is_low_until_it_is_written_low() {
        let mut disk = interface(false, None);
        assert_eq!(disk.read(DRIVE), 0xC4);
        disk.insert_disk(disk_from_image(&image(720), true).expect("a good image"));
        assert_eq!(disk.read(DRIVE), 0xC0);
        disk.write(DRIVE, 0xC4);
        assert_eq!(disk.read(DRIVE), 0xC0);
        disk.write(DRIVE, 0xC0);
        assert_eq!(disk.read(DRIVE), 0xC4);
    }

    #[test]
    fn looking_at_the_registers_changes_nothing() {
        let mut disk = interface(false, Some(&image(720)));
        disk.write(SECTOR, 3);
        disk.write(STATUS, 0x80);
        while disk.peek(LINES) & 0x80 != 0 {
            disk.tick();
        }
        for addr in 0x7FF8..=0x7FFF {
            assert_eq!(disk.peek(addr), disk.peek(addr + 0x4000));
        }
        assert_eq!((disk.peek(SECTOR), disk.peek(DATA)), (3, 2));
        assert_eq!(disk.peek(LINES) & 0x80, 0, "the byte is still waiting");
        assert_eq!((disk.peek(0x7FF7), disk.peek(0xBFF7)), (0xA5, 0xFF));
    }

    #[test]
    fn a_blank_disk_is_the_size_of_its_drive() {
        for (double_sided, sides, length) in [(false, 1, 368_640), (true, 2, 737_280)] {
            let image = blank_disk_image(double_sided);
            assert_eq!(image.len(), length);
            let disk = disk_from_image(&image, true).expect("a good image");
            assert_eq!((disk.sides(), disk.sectors_per_track()), (sides, 9));
            let files = format198x_fat12::Disk::read(&image).expect("a formatted disk");
            assert!(files.files.is_empty());
        }
    }

    #[test]
    fn images_are_checked() {
        for sectors in [640, 720, 1280, 1440] {
            assert!(disk_from_image(&image(sectors), true).is_ok());
        }
        assert!(disk_from_image(&[], true).is_err());
        assert!(disk_from_image(&image(719), true).is_err());
        let mut long = image(720);
        long.push(0);
        assert!(disk_from_image(&long, true).is_err());
        let mut forty_track = image(720);
        forty_track[SECTOR_SIZE..][..3].copy_from_slice(&[0xFD, 0xFF, 0xFF]);
        assert!(
            disk_from_image(&forty_track, true)
                .expect_err("the wrong kind of disk")
                .contains("40-track")
        );
    }
}
