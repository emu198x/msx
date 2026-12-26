//! The cassette recorder: its slot, its keys, and what a reset and a snapshot
//! keep. The last two tests have a real MSX ROM load a tape, and save three:
//!
//! ```text
//! cargo test --release -p emu198x-runtime-msx --test cassette -- --ignored
//! ```
//!
//! It needs an MSX1 BIOS with BASIC at `EMU198X_MSX_BIOS`, or
//! `~/.emu198x/roms/microsoft-msx/msx.rom`. C-BIOS has no cassette routines.

use emu198x_runtime_msx::{BIOS_FIRMWARE_ID, Model, MsxRuntime, MsxSessionQueryProvider};
use emu198x_shell::{
    ControlCommand, FamilyRuntime, FirmwareImage, FirmwareSet, HeadlessSession, MachineCore,
    MachineError, MediaImage, MediaKind, MediaSet, MediaTransportAction, MediaTransportCommand,
    ResetKind, SessionQueryProvider,
};
use format198x_microsoft_msx_cassette::{CassetteFile, Contents, read_cas, write_cas};

/// Start the motor (port C bit 4 low), then wait.
const MOTOR_ON: [u8; 7] = [0xF3, 0x3E, 0x80, 0xD3, 0xAB, 0x18, 0xFE];

/// The same, but write a square wave on port C bit 5 for ever.
const SQUARE_WAVE: [u8; 13] = [
    0xF3, 0x3E, 0x80, 0xD3, 0xAB, 0xAF, 0xD3, 0xAA, 0xEE, 0x20, 0x18, 0xFA, 0x00,
];

fn square_wave() -> MsxRuntime {
    let mut bios = SQUARE_WAVE.to_vec();
    bios.resize(32768, 0);
    MsxRuntime::new(Model::ToshibaHx10, bios).expect("runtime")
}

fn real_bios() -> Vec<u8> {
    let path = std::env::var_os("EMU198X_MSX_BIOS").map_or_else(
        || {
            std::path::PathBuf::from(std::env::var_os("HOME").expect("HOME"))
                .join(".emu198x/roms/microsoft-msx/msx.rom")
        },
        Into::into,
    );
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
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
    session.run_frames(30).expect("run");
}

fn blank_bios() -> Vec<u8> {
    let mut bios = MOTOR_ON.to_vec();
    bios.resize(32768, 0);
    bios
}

fn tape(files: &[(&str, Contents)]) -> Vec<u8> {
    let records: Vec<_> = files
        .iter()
        .flat_map(|(name, contents)| {
            CassetteFile {
                name: name.as_bytes().to_vec(),
                contents: contents.clone(),
            }
            .to_records()
            .expect("records")
        })
        .collect();
    write_cas(&records).expect("image")
}

fn load(runtime: &mut MsxRuntime, slot: &'static str, bytes: &[u8]) -> Result<(), MachineError> {
    let mut media = MediaSet::new();
    media.push(MediaImage::new(slot, MediaKind::Tape, bytes));
    runtime.load_media(&media)
}

fn insert_blank(runtime: &mut MsxRuntime) {
    let mut media = MediaSet::new();
    media.push(MediaImage::new("tape-1", MediaKind::Tape, &[]).writable(true));
    runtime.load_media(&media).expect("blank tape");
}

fn recorded(session: &HeadlessSession<MsxRuntime>) -> Option<usize> {
    let tape = session.machine().recording();
    tape.map(emu198x_common_msx::Recording::half_waves)
}

fn press(runtime: &mut MsxRuntime, action: MediaTransportAction) {
    let command = MediaTransportCommand::new("tape-1", action);
    runtime
        .command(&ControlCommand::MediaTransport(command))
        .expect("the recorder has this key");
}

fn position(session: &HeadlessSession<MsxRuntime>) -> usize {
    let machine = session.machine().machine().expect("machine");
    machine.tape().span_index()
}

fn text_tape() -> Vec<u8> {
    tape(&[("HELLO", Contents::Text(b"10 PRINT\r\n".to_vec()))])
}

#[test]
fn every_board_plays_a_tape_from_its_slot() {
    for model in Model::ALL {
        let mut runtime = MsxRuntime::blank(model);
        // The tape can go in before the firmware.
        load(&mut runtime, "tape-1", &text_tape()).expect("tape");
        if model.is_msx2() {
            runtime.set_sub_rom(vec![0; 16384]).expect("SUB-ROM");
        }
        runtime.set_bios(blank_bios()).expect("BIOS");
        let mut session = HeadlessSession::new(runtime, 1);
        session.run_frames(80).expect("run");
        let moved = position(&session);
        assert!(moved > 10, "{model:?} reached {moved}");

        press(session.machine_mut(), MediaTransportAction::Stop);
        session.run_frames(5).expect("run");
        assert_eq!(position(&session), moved, "{model:?} after STOP");
        press(session.machine_mut(), MediaTransportAction::Start);
        session.run_frames(5).expect("run");
        assert!(position(&session) > moved, "{model:?} after PLAY");
    }
}

#[test]
fn a_reset_rewinds_the_tape_and_an_eject_removes_it() {
    let mut runtime = MsxRuntime::new(Model::ToshibaHx10, blank_bios()).expect("runtime");
    load(&mut runtime, "tape-1", &text_tape()).expect("tape");
    let mut session = HeadlessSession::new(runtime, 1);
    session.run_frames(80).expect("run");
    assert!(position(&session) > 0);
    session.machine_mut().reset(ResetKind::Hard);
    assert_eq!(position(&session), 0);
    session.run_frames(80).expect("run");
    assert!(position(&session) > 0, "PLAY is still down");

    let loaded = |session: &HeadlessSession<MsxRuntime>| {
        MsxSessionQueryProvider
            .query(session.machine(), "tape.loaded")
            .expect("query")
            .expect("known path")
            .value
    };
    assert_eq!(loaded(&session), true);
    session.machine_mut().eject_media("tape-1").expect("eject");
    assert_eq!(loaded(&session), false);
    session.machine_mut().reset(ResetKind::Hard);
    assert_eq!(loaded(&session), false);
}

#[test]
fn a_snapshot_keeps_the_tape_where_it_was() {
    let runtime = MsxRuntime::new(Model::ToshibaHx10, blank_bios()).expect("runtime");
    let mut session = HeadlessSession::new(runtime, 1);
    session.run_frames(80).expect("run");
    let without = session.machine().snapshot().expect("snapshot");

    load(session.machine_mut(), "tape-1", &text_tape()).expect("tape");
    let rewound = session.machine().snapshot().expect("snapshot");
    assert!(
        rewound.starts_with(&without),
        "the tape only adds to the end"
    );
    session.run_frames(80).expect("run");
    let saved = session.machine().snapshot().expect("snapshot");

    let mut restored = MsxRuntime::blank(Model::ToshibaHx10);
    restored.restore(&saved).expect("restore");
    assert_eq!(restored.snapshot().expect("snapshot"), saved);
    let mut restored = HeadlessSession::new(restored, 1);
    session.run_frames(20).expect("run");
    restored.run_frames(20).expect("run");
    assert_eq!(
        restored.machine().snapshot().expect("snapshot"),
        session.machine().snapshot().expect("snapshot")
    );

    // One with no tape empties the recorder.
    restored.machine_mut().restore(&without).expect("restore");
    let machine = restored.machine().machine().expect("machine");
    assert!(!machine.tape().has_tape());
    assert!(
        restored
            .machine_mut()
            .restore(&saved[..saved.len() - 1])
            .is_err()
    );
}

#[test]
fn a_blank_tape_records_while_record_is_down() {
    let mut runtime = square_wave();
    insert_blank(&mut runtime);
    let mut session = HeadlessSession::new(runtime, 1);
    session.run_frames(5).expect("run");
    let first = recorded(&session).expect("a blank tape");
    assert!(first > 1_000, "{first}");
    press(session.machine_mut(), MediaTransportAction::Stop);
    session.run_frames(5).expect("run");
    assert_eq!(recorded(&session), Some(first), "STOP");
    press(session.machine_mut(), MediaTransportAction::Start);
    session.run_frames(5).expect("run");
    let second = recorded(&session).expect("a blank tape");
    assert!(second > first, "RECORD");
    // A tone holds no bytes.
    assert_eq!(session.machine().flush_tape_image(), Ok(None));

    session.machine_mut().reset(ResetKind::Hard);
    assert_eq!(recorded(&session), Some(second), "a reset keeps it");
    session.machine_mut().eject_media("tape-1").expect("eject");
    assert_eq!(recorded(&session), None);
}

#[test]
fn a_blank_tape_moves_to_another_model_and_goes_when_a_tape_replaces_it() {
    let mut runtime = MsxRuntime::blank(Model::ToshibaHx10);
    insert_blank(&mut runtime);
    runtime.set_bios(blank_bios()).expect("BIOS");
    assert!(runtime.recording().is_some(), "put in before the firmware");

    let bios = blank_bios();
    let mut firmware = FirmwareSet::new();
    firmware.push(FirmwareImage::new(BIOS_FIRMWARE_ID, &bios));
    let moved = runtime
        .replacement(Model::SonyHb10, &firmware)
        .expect("another board");
    assert_eq!(moved.recording(), runtime.recording());

    load(&mut runtime, "tape-1", &text_tape()).expect("tape");
    assert!(runtime.recording().is_none());
    insert_blank(&mut runtime);
    assert!(!runtime.machine().expect("machine").tape().has_tape());
}

#[test]
fn a_snapshot_keeps_a_recording() {
    let mut runtime = square_wave();
    insert_blank(&mut runtime);
    let mut session = HeadlessSession::new(runtime, 1);
    session.run_frames(5).expect("run");
    let saved = session.machine().snapshot().expect("snapshot");
    let mut restored = MsxRuntime::blank(Model::ToshibaHx10);
    restored.restore(&saved).expect("restore");
    let mut restored = HeadlessSession::new(restored, 1);
    session.run_frames(5).expect("run");
    restored.run_frames(5).expect("run");
    assert_eq!(
        restored.machine().recording(),
        session.machine().recording()
    );
}

#[test]
fn a_bad_tape_or_slot_is_refused() {
    let mut runtime = MsxRuntime::new(Model::ToshibaHx10, blank_bios()).expect("runtime");
    assert!(matches!(
        load(&mut runtime, "tape-1", b"not a tape"),
        Err(MachineError::InvalidMedia { .. })
    ));
    assert!(matches!(
        load(&mut runtime, "tape-2", &text_tape()),
        Err(MachineError::UnknownMediaSlot { .. })
    ));
}

#[test]
#[ignore = "FIXTURE: needs a real MSX1 BIOS with BASIC — run with --ignored"]
fn a_real_rom_loads_and_starts_a_program() {
    let bios = real_bios();
    let start = 0xC000_u16;
    // DI; JR to itself; then bytes that use every bit pattern.
    let mut program = vec![0xF3, 0x18, 0xFE];
    program.extend((0..1024_u32).map(|n| ((n * 73) >> 2) as u8));
    let image = tape(&[
        ("LOADER", Contents::Text(b"10 BLOAD\"CAS:\",R\r\n".to_vec())),
        (
            "GAME",
            Contents::Binary {
                load_address: start,
                entry_address: start,
                data: program.clone(),
            },
        ),
    ]);
    let mut runtime = MsxRuntime::new(Model::ToshibaHx10, bios).expect("runtime");
    load(&mut runtime, "tape-1", &image).expect("tape");
    let mut session = HeadlessSession::new(runtime, 1);
    session.run_frames(400).expect("boot");
    assert_eq!(position(&session), 0, "the tape waits for the ROM");

    type_line(&mut session, "RUN\"CAS:\"");

    let running = |session: &HeadlessSession<MsxRuntime>| {
        let pc = session.machine().machine().expect("machine").cpu().regs.pc;
        (start..start + 4).contains(&pc)
    };
    for _ in 0..60 {
        session.run_frames(60).expect("load");
        if running(&session) {
            break;
        }
    }
    assert!(running(&session), "the program should have started");
    let machine = session.machine().machine().expect("machine");
    let loaded: Vec<u8> = (start..)
        .take(program.len())
        .map(|a| machine.peek(a))
        .collect();
    assert!(loaded == program, "every byte should have arrived");
}

#[test]
#[ignore = "FIXTURE: needs a real MSX1 BIOS with BASIC — run with --ignored"]
fn a_real_rom_saves_every_kind_of_file() {
    let mut runtime = MsxRuntime::new(Model::ToshibaHx10, real_bios()).expect("runtime");
    insert_blank(&mut runtime);
    let mut session = HeadlessSession::new(runtime, 1);
    session.run_frames(400).expect("boot");
    assert_eq!(session.machine().flush_tape_image(), Ok(None));

    type_line(&mut session, "10 PRINT \"HELLO\"");
    let motor = |session: &HeadlessSession<MsxRuntime>| {
        let machine = session.machine().machine().expect("machine");
        machine.cassette_motor_on()
    };
    let saves = [
        "SAVE\"CAS:TEXT\"",
        "CSAVE\"PROG\"",
        "CSAVE\"FAST\",2",
        "BSAVE\"CAS:ROM\",&H0,&H3FF,&H10",
    ];
    for save in saves {
        type_line(&mut session, save);
        // The motor stops between records too.
        let mut idle = 0;
        for _ in 0..2_000 {
            session.run_frames(1).expect("run");
            idle = if motor(&session) { 0 } else { idle + 1 };
            if idle > 60 {
                break;
            }
        }
        assert!(idle > 60, "{save}");
    }

    let image = session
        .machine()
        .flush_tape_image()
        .expect("the MSX's own format")
        .expect("a recording");
    let files: Vec<_> = CassetteFile::read_all(&read_cas(&image).expect("image"))
        .into_iter()
        .collect::<Result<_, _>>()
        .expect("whole files");
    let names: Vec<_> = files.iter().map(|file| file.name.as_slice()).collect();
    assert_eq!(names, [&b"TEXT"[..], b"PROG", b"FAST", b"ROM"]);
    let text = b"10 PRINT \"HELLO\"\r\n".to_vec();
    assert_eq!(files[0].contents, Contents::Text(text));
    assert!(
        matches!(&files[1].contents, Contents::Program(p) if p.windows(5).any(|w| w == b"HELLO"))
    );
    assert_eq!(files[1].contents, files[2].contents, "at 2400 baud");
    let machine = session.machine().machine().expect("machine");
    let rom: Vec<u8> = (0..=0x3FF).map(|a| machine.peek(a)).collect();
    let binary = Contents::Binary {
        load_address: 0,
        entry_address: 0x10,
        data: rom,
    };
    assert_eq!(files[3].contents, binary);
}
