//! Typing a character presses the keys that print it on the machine's own
//! keyboard. The Japanese and international layouts put most symbols on
//! different keys.

use emu198x_runtime_msx::{Model, MsxRuntime};
use emu198x_shell::{HeadlessSession, InputEvent, MachineCore};

/// A BIOS that loops at `RST $08` and names its keyboard at `$002C`.
fn bios(keyboard: u8) -> Vec<u8> {
    let mut rom = vec![0; 0x8000];
    rom[0x0008..0x000A].copy_from_slice(&[0x18, 0xFE]);
    rom[0x002C] = keyboard;
    rom
}

fn keys(keyboard: u8, character: char) -> Vec<String> {
    MsxRuntime::new(Model::SonyHb10, bios(keyboard))
        .expect("a runtime")
        .keyboard_target()
        .expect("a keyboard")
        .keys_for_char(character)
        .unwrap_or_else(|| panic!("no keys for {character:?}"))
}

#[test]
fn the_bios_chooses_the_keyboard() {
    assert_eq!(keys(0x00, '"'), ["shift", "2"]);
    assert_eq!(keys(0x11, '"'), ["shift", "'"]);
    assert_eq!(keys(0x00, '='), ["shift", "-"]);
    assert_eq!(keys(0x11, '='), ["="]);
    // The high half is the BASIC version, not the keyboard.
    assert_eq!(keys(0x10, '"'), ["shift", "2"]);
}

#[test]
fn both_keyboards_agree_on_letters_and_digits() {
    for character in ('a'..='z')
        .chain('A'..='Z')
        .chain('0'..='9')
        .chain([' ', '\n'])
    {
        assert_eq!(
            keys(0x00, character),
            keys(0x11, character),
            "{character:?}"
        );
    }
}

#[test]
fn both_keyboards_type_every_symbol() {
    for character in (b'!'..=b'~').map(char::from) {
        assert!(!keys(0x00, character).is_empty(), "Japanese {character:?}");
        assert!(
            !keys(0x11, character).is_empty(),
            "international {character:?}"
        );
    }
}

/// Type every symbol and digit, and read back what the BIOS put in its buffer.
fn types_every_symbol(model: Model, bios: Vec<u8>, sub_rom: Vec<u8>) {
    let mut runtime = MsxRuntime::new(model, bios).expect("a runtime");
    runtime.set_sub_rom(sub_rom).expect("a SUB-ROM");
    let mut session = HeadlessSession::new(runtime, model.frame_ticks());
    session.run_frames(900).expect("the machine boots");
    // PUTPNT: where the BIOS puts the next character typed.
    let next = |session: &HeadlessSession<MsxRuntime>| {
        let machine = session.machine().machine().expect("a machine");
        u16::from_le_bytes([machine.peek(0xF3F8), machine.peek(0xF3F9)])
    };
    let mut wrong = Vec::new();
    for character in (b'!'..=b'~').map(char::from) {
        if character.is_ascii_alphabetic() {
            continue;
        }
        let keys = session
            .machine()
            .keyboard_target()
            .and_then(|keyboard| keyboard.keys_for_char(character));
        let Some(keys) = keys else {
            wrong.push(format!("{character} has no keys"));
            continue;
        };
        let at = next(&session);
        for pressed in [true, false] {
            for key in &keys {
                session.queue_input(InputEvent::Key {
                    name: key.clone().into(),
                    pressed,
                });
            }
            session.run_frames(4).expect("the machine runs");
        }
        let machine = session.machine().machine().expect("a machine");
        let typed = char::from(machine.peek(at));
        if next(&session) == at || typed != character {
            wrong.push(format!("{character} typed {typed:?}"));
        }
    }
    assert!(wrong.is_empty(), "{model:?}: {wrong:?}");
}

fn roms(variable: &str, bios: &str, sub_rom: &str) -> (Vec<u8>, Vec<u8>) {
    let folder = std::env::var(variable).unwrap_or_else(|_| panic!("set {variable}"));
    let read = |name: &str| {
        std::fs::read(format!("{folder}/{name}")).unwrap_or_else(|error| panic!("{name}: {error}"))
    };
    (read(bios), read(sub_rom))
}

#[test]
#[ignore = "FIXTURE: needs the HB-F1XD ROMs in EMU198X_MSX_HBF1XD_ROM_DIR — run with --ignored"]
fn the_real_hb_f1xd_prints_what_was_typed() {
    let (bios, sub_rom) = roms(
        "EMU198X_MSX_HBF1XD_ROM_DIR",
        "f1xdbios.rom.ic27",
        "f1xdext.rom.ic27",
    );
    types_every_symbol(Model::SonyHbF1Xd, bios, sub_rom);
}

#[test]
#[ignore = "FIXTURE: needs the VG-8235/00 ROMs in EMU198X_MSX_VG8235_ROM_DIR — run with --ignored"]
fn the_real_vg_8235_prints_what_was_typed() {
    let (bios, sub_rom) = roms("EMU198X_MSX_VG8235_ROM_DIR", "8235_00.u48", "8235_00.u49");
    types_every_symbol(Model::PhilipsVg8235, bios, sub_rom);
}
