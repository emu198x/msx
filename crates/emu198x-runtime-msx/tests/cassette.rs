//! The cassette recorder: its slot, its keys, and what a reset and a snapshot
//! keep. The last test has a real MSX ROM load a tape:
//!
//! ```text
//! cargo test --release -p emu198x-runtime-msx --test cassette -- --ignored
//! ```
//!
//! It needs an MSX1 BIOS with BASIC at `EMU198X_MSX_BIOS`, or
//! `~/.emu198x/roms/microsoft-msx/msx.rom`. C-BIOS has no cassette routines.

use emu198x_runtime_msx::{Model, MsxRuntime, MsxSessionQueryProvider};
use emu198x_shell::{
    ControlCommand, HeadlessSession, MachineCore, MachineError, MediaImage, MediaKind, MediaSet,
    MediaTransportAction, MediaTransportCommand, ResetKind, SessionQueryProvider,
};
use format198x_microsoft_msx_cassette::{CassetteFile, Contents, write_cas};

/// Start the motor (port C bit 4 low), then wait.
const MOTOR_ON: [u8; 7] = [0xF3, 0x3E, 0x80, 0xD3, 0xAB, 0x18, 0xFE];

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
    let path = std::env::var_os("EMU198X_MSX_BIOS").map_or_else(
        || {
            std::path::PathBuf::from(std::env::var_os("HOME").expect("HOME"))
                .join(".emu198x/roms/microsoft-msx/msx.rom")
        },
        Into::into,
    );
    let bios = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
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

    // Put the command in BASIC's keyboard buffer, KEYBUF, and move PUTPNT on.
    let machine = session.machine_mut().machine_mut().expect("machine");
    let command = b"RUN\"CAS:\"\r";
    let pointer = u16::from_le_bytes([machine.peek(0xF3F8), machine.peek(0xF3F9)]);
    for (address, &byte) in (pointer..).zip(command) {
        machine.poke(address, byte);
    }
    let end = (pointer + command.len() as u16).to_le_bytes();
    machine.poke(0xF3F8, end[0]);
    machine.poke(0xF3F9, end[1]);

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
