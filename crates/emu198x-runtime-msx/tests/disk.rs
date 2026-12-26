//! The built-in disk drives: their slots, and what a reset, a change of model
//! and a snapshot keep. The last tests have the real disk ROMs save a program
//! and load it back, and format a disk:
//!
//! ```text
//! cargo test --release -p emu198x-runtime-msx --test disk -- --ignored
//! ```
//!
//! They need the BIOS, SUB-ROM and disk ROM, under the names MAME gives them:
//!
//! - `8235_00.u48`, `8235_00.u49` and `8235_00.u50` in the folder
//!   `EMU198X_MSX_VG8235_ROM_DIR`;
//! - `f1xdbios.rom.ic27`, `f1xdext.rom.ic27` and `f1xddisk.rom.ic27` in the
//!   folder `EMU198X_MSX_HBF1XD_ROM_DIR`.

use emu198x_common_msx::disk::blank_disk_image;
use emu198x_runtime_msx::{
    BIOS_FIRMWARE_ID, DISK_ROM_FIRMWARE_ID, Model, MsxRuntime, SUB_ROM_FIRMWARE_ID,
};
use emu198x_shell::{
    FamilyRuntime, FirmwareImage, FirmwareSet, HeadlessSession, MachineCore, MachineError,
    MediaImage, MediaKind, MediaSet, ResetKind,
};

/// Fills sector 1 of the first track on `side` with `$5A` through the
/// controller, then stops. `slots` and `subslots` put the drive in page 1 and
/// RAM in page 3.
#[rustfmt::skip]
const fn write_a_sector(slots: u8, subslots: u8, side: u8) -> [u8; 53] { [
    0xF3,                         // 00 DI
    0x3E, 0x82, 0xD3, 0xAB,       // 01 PPI ports A and C are outputs
    0x3E, slots, 0xD3, 0xA8,      // 05
    0x3E, subslots, 0x32, 0xFF, 0xFF, // 09
    0x3E, 0xC4, 0x32, 0xFD, 0x7F, // 0E drive A, motor on
    0x3E, side, 0x32, 0xFC, 0x7F, // 13
    0x3E, 0x01, 0x32, 0xFA, 0x7F, // 18 sector 1
    0x3E, 0xA0, 0x32, 0xF8, 0x7F, // 1D Write Sector
    0x01, 0xFF, 0x7F,             // 22 LD BC,$7FFF
    0x0A, 0x87,                   // 25 LD A,(BC): ADD A,A
    0xF2, 0x33, 0x00,             // 27 JP P,$0033 when the command has finished
    0x38, 0xF9,                   // 2A JR C,$0025 when it wants nothing yet
    0x3E, 0x5A, 0x32, 0xFB, 0x7F, // 2C the next byte
    0x18, 0xF2,                   // 31 JR $0025
    0x18, 0xFE,                   // 33 JR $0033
] }

fn firmware<'a>(bios: &'a [u8], sub_rom: &'a [u8], disk_rom: Option<&'a [u8]>) -> FirmwareSet<'a> {
    let mut set = FirmwareSet::new();
    set.push(FirmwareImage::new(BIOS_FIRMWARE_ID, bios));
    set.push(FirmwareImage::new(SUB_ROM_FIRMWARE_ID, sub_rom));
    if let Some(rom) = disk_rom {
        set.push(FirmwareImage::new(DISK_ROM_FIRMWARE_ID, rom));
    }
    set
}

fn runtime(disk_rom: bool) -> MsxRuntime {
    let mut bios = write_a_sector(0xCC, 0x8C, 0).to_vec();
    bios.resize(0x8000, 0);
    let rom = [0xA5; 0x4000];
    let set = firmware(&bios, &[0; 0x4000], disk_rom.then_some(&rom));
    MsxRuntime::from_firmware(Model::PhilipsVg8235, &set).expect("runtime")
}

fn load(runtime: &mut MsxRuntime, bytes: &[u8], writable: bool) -> Result<(), MachineError> {
    let mut image = MediaImage::new("disk-1", MediaKind::Disk, bytes);
    image.writable = writable;
    let mut media = MediaSet::new();
    media.push(image);
    runtime.load_media(&media)
}

fn first_sector(runtime: &MsxRuntime) -> &[u8] {
    &runtime.disk().expect("a disk").data()[..512]
}

fn after_writing() -> HeadlessSession<MsxRuntime> {
    let mut runtime = runtime(true);
    load(&mut runtime, &[], true).expect("a blank disk");
    let mut session = HeadlessSession::new(runtime, Model::PhilipsVg8235.frame_ticks());
    session.run_frames(5).expect("run");
    session
}

#[test]
fn the_cpu_writes_a_sector_through_the_slot() {
    assert_eq!(first_sector(after_writing().machine()), [0x5A; 512]);
}

#[test]
fn the_hb_f1xd_writes_to_the_second_side() {
    // The drive is in slot 3-0 and RAM in 3-3. The SUB-ROM shares the drive's
    // slot, so the program carries on there once slot 3 is in page 0.
    let mut sub_rom = write_a_sector(0xFF, 0xC0, 1).to_vec();
    sub_rom.resize(0x4000, 0);
    let mut bios = sub_rom[..9].to_vec();
    bios.extend([0x18, 0xFE]);
    bios.resize(0x8000, 0);
    let set = firmware(&bios, &sub_rom, Some(&[0xA5; 0x4000]));
    let mut runtime = MsxRuntime::from_firmware(Model::SonyHbF1Xd, &set).expect("runtime");
    load(&mut runtime, &[], true).expect("a blank disk");
    let blank = blank_disk_image(true);
    assert_eq!(runtime.disk().expect("a disk").data(), blank);
    let mut session = HeadlessSession::new(runtime, Model::SonyHbF1Xd.frame_ticks());
    session.run_frames(5).expect("run");
    // A track's two sides are together in the image, nine sectors each.
    let mut expected = blank;
    expected[9 * 512..10 * 512].fill(0x5A);
    assert!(session.machine().disk().expect("a disk").data() == expected);
}

#[test]
fn a_reset_and_a_change_of_model_keep_the_disk() {
    let mut session = after_writing();
    session.machine_mut().reset(ResetKind::Hard);
    assert_eq!(first_sector(session.machine()), [0x5A; 512]);

    // The HB-F1 has no drive, so the disk waits for a machine that has.
    let (bios, sub_rom) = ([0; 0x8000], [0; 0x4000]);
    let away = session
        .machine()
        .replacement(Model::SonyHbF1, &firmware(&bios, &sub_rom, None))
        .expect("replacement");
    assert_eq!(first_sector(&away), [0x5A; 512]);
    let back = away
        .replacement(
            Model::PhilipsVg8235,
            &firmware(&bios, &sub_rom, Some(&[0; 0x4000])),
        )
        .expect("replacement");
    let drive = back.machine().and_then(|machine| machine.disk_interface());
    assert!(drive.expect("a drive").disk().is_some());
    assert_eq!(first_sector(&back), [0x5A; 512]);
}

#[test]
fn a_snapshot_keeps_the_disk() {
    let session = after_writing();
    let saved = session.machine().snapshot().expect("snapshot");
    let mut restored = MsxRuntime::blank(Model::PhilipsVg8235);
    restored.restore(&saved).expect("restore");
    assert_eq!(restored.snapshot().expect("snapshot"), saved);
    assert_eq!(first_sector(&restored), [0x5A; 512]);
    assert!(restored.recording().is_none());
    restored.reset(ResetKind::Hard);
    assert_eq!(first_sector(&restored), [0x5A; 512]);
    assert!(restored.restore(&saved[..saved.len() - 1]).is_err());

    // A blank tape beside the disk is kept too.
    let mut runtime = runtime(true);
    runtime.insert_blank_tape();
    let saved = runtime.snapshot().expect("snapshot");
    restored.restore(&saved).expect("restore");
    assert!(restored.recording().is_some() && restored.disk().is_none());
}

#[test]
fn a_snapshot_from_before_the_drive_still_loads() {
    // With no disk ROM, nothing about a drive is written.
    let old = runtime(false).snapshot().expect("snapshot");
    let mut restored = runtime(true);
    assert!(restored.snapshot().expect("snapshot").starts_with(&old));
    restored.restore(&old).expect("restore");
    assert!(
        restored
            .machine()
            .expect("machine")
            .disk_interface()
            .is_none()
    );
    restored.reset(ResetKind::Hard);
    assert!(
        restored
            .machine()
            .expect("machine")
            .disk_interface()
            .is_some()
    );
}

#[test]
fn a_disk_that_cannot_go_in_says_why() {
    assert!(matches!(
        load(&mut runtime(false), &[], true),
        Err(MachineError::MissingFirmware { id }) if id == DISK_ROM_FIRMWARE_ID
    ));
    assert!(matches!(
        load(&mut runtime(true), &[0; 1000], true),
        Err(MachineError::InvalidMedia { reason, .. }) if reason.contains("1000 bytes")
    ));
    assert!(matches!(
        load(&mut runtime(true), &[], false),
        Err(MachineError::InvalidMedia { .. })
    ));
    let mut no_drive = MsxRuntime::new(Model::ToshibaHx10, vec![0; 0x8000]).expect("runtime");
    assert!(matches!(
        load(&mut no_drive, &blank_disk_image(false), true),
        Err(MachineError::UnknownMediaSlot { .. })
    ));
    assert!(no_drive.set_disk_rom(vec![0; 0x4000]).is_err());
    assert!(runtime(true).set_disk_rom(vec![0; 0x2000]).is_err());
}

#[test]
fn ejecting_empties_the_drive() {
    let mut runtime = runtime(true);
    load(&mut runtime, &blank_disk_image(false), false).expect("a disk");
    assert!(runtime.disk().expect("a disk").is_write_protected());
    runtime.eject_media("disk-1").expect("eject");
    assert!(runtime.disk().is_none());
    runtime.eject_media("disk-1").expect("an empty drive");
}

/// Type a line of up to 38 characters.
fn type_line(session: &mut HeadlessSession<MsxRuntime>, line: &str) {
    // Put it at the start of BASIC's keyboard buffer, KEYBUF, with GETPNT there
    // and PUTPNT after it. BASIC has read everything typed before.
    const KEYBUF: u16 = 0xFBF0;
    let machine = session.machine_mut().machine_mut().expect("machine");
    let command = format!("{line}\r");
    for (address, &byte) in (KEYBUF..).zip(command.as_bytes()) {
        machine.poke(address, byte);
    }
    let end = KEYBUF + u16::try_from(command.len()).expect("a short line");
    for (variable, address) in [(0xF3FA, KEYBUF), (0xF3F8, end)] {
        let [low, high] = address.to_le_bytes();
        machine.poke(variable, low);
        machine.poke(variable + 1, high);
    }
    session.run_frames(150).expect("run");
}

/// A model with its real ROMs and a disk in, waiting in Disk BASIC.
fn disk_basic(model: Model, image: &[u8]) -> HeadlessSession<MsxRuntime> {
    let (folder, chips) = if model == Model::SonyHbF1Xd {
        (
            "EMU198X_MSX_HBF1XD_ROM_DIR",
            ["f1xdbios.rom.ic27", "f1xdext.rom.ic27", "f1xddisk.rom.ic27"],
        )
    } else {
        (
            "EMU198X_MSX_VG8235_ROM_DIR",
            ["8235_00.u48", "8235_00.u49", "8235_00.u50"],
        )
    };
    let folder = std::path::PathBuf::from(std::env::var_os(folder).expect("the ROM folder"));
    let [bios, sub_rom, disk_rom] = chips.map(|chip| {
        let path = folder.join(chip);
        std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    });
    let set = firmware(&bios, &sub_rom, Some(&disk_rom));
    let mut runtime = MsxRuntime::from_firmware(model, &set).expect("runtime");
    load(&mut runtime, image, true).expect("a disk");
    let mut session = HeadlessSession::new(runtime, model.frame_ticks());
    session.run_frames(900).expect("run");
    session
}

fn formats_a_disk(model: Model, sectors: usize, answers: &[&str]) {
    const JUNK: [u8; 512] = [0x11; 512];
    let mut session = disk_basic(model, &JUNK.repeat(sectors));
    type_line(&mut session, "CALL FORMAT");
    for answer in answers {
        type_line(&mut session, answer);
    }
    session.run_frames(3800).expect("run");
    let image = session.machine().disk().expect("a disk").data();
    assert!(image.chunks(512).all(|sector| sector != JUNK));

    type_line(&mut session, "10 REM SAVED ON DISK");
    type_line(&mut session, "SAVE\"PROGRAM\",A");
    let image = session.machine().disk().expect("a disk").data();
    let disk = format198x_fat12::Disk::read(image).expect("a good disk");
    assert_eq!(disk.files.len(), 1);
    assert_eq!(disk.files[0].full_name(), "PROGRAM");
}

fn saves_and_loads(model: Model) {
    let mut session = disk_basic(model, &[]);
    type_line(&mut session, "10 REM SAVED ON DISK");
    type_line(&mut session, "SAVE\"PROGRAM\",A");
    for start in [0xC000_u16, 0xC100, 0xC200] {
        type_line(&mut session, &format!("FORI=0TO255:POKE{start}+I,I:NEXT"));
        session.run_frames(150).expect("run");
    }
    type_line(&mut session, "BSAVE\"BYTES\",&HC000,&HC2FF");

    let image = session.machine().disk().expect("a disk").data();
    let disk = format198x_fat12::Disk::read(image).expect("a good disk");
    let names: Vec<_> = disk.files.iter().map(|file| file.full_name()).collect();
    assert_eq!(names, ["PROGRAM", "BYTES"]);
    assert!(disk.files[0].data.starts_with(b"10 REM SAVED ON DISK\r\n"));
    let bytes: Vec<u8> = (0..3).flat_map(|_| 0..=255).collect();
    let header = [0xFE, 0x00, 0xC0, 0xFF, 0xC2, 0x00, 0xC0];
    assert_eq!(disk.files[1].data, [&header[..], &bytes].concat());

    // Clear the memory, then load the bytes back.
    let machine = session.machine_mut().machine_mut().expect("machine");
    (0xC000..0xC300).for_each(|address| machine.poke(address, 0));
    type_line(&mut session, "BLOAD\"BYTES\"");
    let machine = session.machine().machine().expect("machine");
    let loaded: Vec<u8> = (0xC000..0xC300).map(|a| machine.peek(a)).collect();
    assert_eq!(loaded, bytes);
}

#[test]
#[ignore = "FIXTURE: needs the VG-8235/00 ROMs in EMU198X_MSX_VG8235_ROM_DIR — run with --ignored"]
fn the_real_vg_8235_formats_a_disk() {
    formats_a_disk(Model::PhilipsVg8235, 720, &["A", " "]);
}

#[test]
#[ignore = "FIXTURE: needs the VG-8235/00 ROMs in EMU198X_MSX_VG8235_ROM_DIR — run with --ignored"]
fn the_real_vg_8235_saves_and_loads() {
    saves_and_loads(Model::PhilipsVg8235);
}

#[test]
#[ignore = "FIXTURE: needs the HB-F1XD ROMs in EMU198X_MSX_HBF1XD_ROM_DIR — run with --ignored"]
fn the_real_hb_f1xd_formats_both_sides_of_a_disk() {
    formats_a_disk(Model::SonyHbF1Xd, 1440, &["A", "2", " "]);
}

#[test]
#[ignore = "FIXTURE: needs the HB-F1XD ROMs in EMU198X_MSX_HBF1XD_ROM_DIR — run with --ignored"]
fn the_real_hb_f1xd_saves_and_loads() {
    saves_and_loads(Model::SonyHbF1Xd);
}
