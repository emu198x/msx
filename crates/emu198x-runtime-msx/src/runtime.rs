//! Runtime wrapper for the MSX1 and MSX2 machines.

use crate::machine::MsxMachine as Msx;
use emu198x_common_msx::disk::{DISK_ROM_SIZE, blank_disk_image, disk_from_image};
use emu198x_common_msx::{Disk, DiskInterface, MapperType, Recording, detect_mapper};
use emu198x_shell::{
    AudioPacket, CapabilitySet, ControlCommand, FirmwareSet, FramePacket, HostIo, MachineCore,
    MachineError, MachineProfile, MachineTime, MediaKind, MediaSet, MediaTransportAction,
    PixelFormat, ResetKind, RunResult, StopReason,
};
use emu198x_tape_playback::{TapePlayer, TapeSpan};

use crate::input::apply_input_event;
use crate::profiles::{
    BIOS_FIRMWARE_ID, DISK_ROM_FIRMWARE_ID, Model, SUB_ROM_FIRMWARE_ID, profile_for,
};
use crate::snapshot;
use emu198x_shell::display::Display;

const BIOS_SIZE: usize = 32 * 1024;
const SUB_ROM_SIZE: usize = 16 * 1024;
const AUDIO_SAMPLE_RATE: u32 = 48_000;
/// PSG buffer size — matches `emu198x-common-msx`'s internal allocation.
const AUDIO_SAMPLES_PER_FRAME: usize = 1024;

/// MSX runtime. The machine cannot construct without a 32 KB BIOS, and an
/// MSX2 without its 16 KB SUB-ROM too, so the runtime stays in `Option`
/// until firmware is provided (via `from_firmware`, a snapshot restore, or
/// programmatic `set_bios` and `set_sub_rom`).
/// This machine's keyboard for the shared `press_key` / `type_string` tools:
/// the standard layout, backed by this machine's own key-name resolver so a
/// character it cannot type is refused rather than silently dropped (#1196).
/// The character each keycap carries above its own, read off the machine:
/// hold SHIFT with every key in turn and let BASIC echo the result, then
/// confirm the whole set by printing it back (#1206).
const SHIFTED_LEGENDS: &[(char, &str)] = &[
    ('!', "1"),
    ('@', "2"),
    ('#', "3"),
    ('$', "4"),
    ('%', "5"),
    ('^', "6"),
    ('&', "7"),
    ('*', "8"),
    ('(', "9"),
    (')', "0"),
    ('"', "'"),
    ('<', ","),
    ('_', "-"),
    ('>', "."),
    ('?', "/"),
    (':', ";"),
    ('+', "="),
    ('{', "["),
    ('}', "]"),
    ('|', "\\"),
    ('~', "`"),
];

static KEYBOARD: emu198x_shell::StandardKeyboard = emu198x_shell::StandardKeyboard::with_legends(
    emu198x_shell::STANDARD_KEY_TIMING,
    crate::input::knows_key_name,
    "shift",
    SHIFTED_LEGENDS,
);

/// Where a BIOS says which keyboard it reads: the low four bits are 0 for
/// Japanese and 1 for international. *The MSX Technical Data Book* and the
/// *MSX2 Technical Handbook* both list it.
const KEYBOARD_TYPE: usize = 0x002C;

/// The Japanese keyboard's symbols. Keys go by their names on the
/// international keyboard, so `[` here is the key that prints `@`.
///
/// Read off the machine: press every key on a Sony HB-F1 and HB-F1XD, with and
/// without SHIFT, and look at what the BIOS puts in its keyboard buffer.
const JAPANESE_LEGENDS: &[(char, &str, bool)] = &[
    ('-', "-", false),
    ('^', "=", false),
    ('\\', "\\", false),
    ('@', "[", false),
    ('[', "]", false),
    (';', ";", false),
    (':', "'", false),
    (']', "`", false),
    (',', ",", false),
    ('.', ".", false),
    ('/', "/", false),
    ('!', "1", true),
    ('"', "2", true),
    ('#', "3", true),
    ('$', "4", true),
    ('%', "5", true),
    ('&', "6", true),
    ('\'', "7", true),
    ('(', "8", true),
    (')', "9", true),
    ('=', "-", true),
    ('~', "=", true),
    ('|', "\\", true),
    ('`', "[", true),
    ('{', "]", true),
    ('+', ";", true),
    ('*', "'", true),
    ('}', "`", true),
    ('<', ",", true),
    ('>', ".", true),
    ('?', "/", true),
    ('_', "dead", true),
];

/// The keyboard of an MSX whose BIOS reads the Japanese layout.
struct JapaneseKeyboard;

impl emu198x_shell::KeyboardTarget for JapaneseKeyboard {
    fn key_name_is_valid(&self, name: &str) -> bool {
        KEYBOARD.key_name_is_valid(name)
    }

    fn key_names_hint(&self) -> &'static str {
        KEYBOARD.key_names_hint()
    }

    fn keys_for_char(&self, ch: char) -> Option<Vec<String>> {
        if !ch.is_ascii_punctuation() {
            return KEYBOARD.keys_for_char(ch);
        }
        let (_, key, shifted) = JAPANESE_LEGENDS.iter().find(|(legend, ..)| *legend == ch)?;
        let mut keys = vec![(*key).to_owned()];
        if *shifted {
            keys.insert(0, "shift".to_owned());
        }
        Some(keys)
    }

    fn key_timing(&self) -> emu198x_shell::KeyTiming {
        KEYBOARD.key_timing()
    }
}

pub struct MsxRuntime {
    profile: MachineProfile,
    model: Model,
    machine: Option<Msx>,
    bios_bytes: Option<Vec<u8>>,
    /// The MSX2 SUB-ROM; unused on an MSX1.
    sub_rom_bytes: Option<Vec<u8>>,
    /// The ROM of a built-in disk drive, which the machine can do without.
    disk_rom_bytes: Option<Vec<u8>>,
    cart1_bytes: Option<Vec<u8>>,
    cart1_mapper: MapperType,
    cart2_bytes: Option<Vec<u8>>,
    cart2_mapper: MapperType,
    /// Kept here because a reset builds a new machine, and a tape may arrive
    /// before the firmware does.
    tape: Option<Vec<TapeSpan>>,
    /// A blank tape, only while there is no machine to hold it.
    recording: Option<Recording>,
    /// A disk, only while there is no drive to hold it.
    disk: Option<Disk>,
    time: MachineTime,
    rgba_framebuffer: Vec<u8>,
    rgba_width: u32,
    rgba_height: u32,
    audio_scratch: Vec<f32>,
    controller_cache: crate::input::ControllerCache,
}

impl MsxRuntime {
    /// Construct a runtime in the blank state (no BIOS, no cartridge).
    /// Use `load_media` with a firmware entry or programmatic
    /// `set_bios` to bootstrap before `run_until`.
    #[must_use]
    pub fn blank(model: Model) -> Self {
        Self {
            profile: profile_for(model),
            model,
            machine: None,
            bios_bytes: None,
            sub_rom_bytes: None,
            disk_rom_bytes: None,
            cart1_bytes: None,
            cart1_mapper: MapperType::Plain,
            cart2_bytes: None,
            cart2_mapper: MapperType::Plain,
            tape: None,
            recording: None,
            disk: None,
            time: MachineTime::default(),
            rgba_framebuffer: Vec::new(),
            rgba_width: 0,
            rgba_height: 0,
            audio_scratch: vec![0.0; AUDIO_SAMPLES_PER_FRAME],
            controller_cache: crate::input::ControllerCache::default(),
        }
    }

    /// Build a runtime around an explicit 32 KB BIOS image.
    ///
    /// # Errors
    ///
    /// Returns `MachineError::InvalidFirmware` if the BIOS is not
    /// exactly 32 KB.
    pub fn new(model: Model, bios: Vec<u8>) -> Result<Self, MachineError> {
        let mut runtime = Self::blank(model);
        runtime.set_bios(bios)?;
        Ok(runtime)
    }

    /// Build a runtime from a profile firmware set.
    ///
    /// # Errors
    ///
    /// Returns an error if the firmware set fails profile validation
    /// or omits the BIOS image, or an MSX2's SUB-ROM.
    pub fn from_firmware(model: Model, firmware: &FirmwareSet<'_>) -> Result<Self, MachineError> {
        let profile = profile_for(model);
        firmware.validate_for_profile(&profile)?;
        let image = |id: &str| {
            firmware
                .bytes(id)
                .map(<[u8]>::to_vec)
                .ok_or_else(|| MachineError::MissingFirmware { id: id.to_owned() })
        };
        let mut runtime = Self::blank(model);
        if model.is_msx2() {
            runtime.set_sub_rom(image(SUB_ROM_FIRMWARE_ID)?)?;
        }
        if let Some(rom) = firmware.bytes(DISK_ROM_FIRMWARE_ID) {
            runtime.set_disk_rom(rom.to_vec())?;
        }
        runtime.set_bios(image(BIOS_FIRMWARE_ID)?)?;
        Ok(runtime)
    }

    /// Fit the ROM of this model's disk drive and rebuild the wrapped machine.
    ///
    /// # Errors
    ///
    /// Returns `MachineError::InvalidFirmware` if the model has no drive, or
    /// the ROM is not exactly 16 KB.
    pub fn set_disk_rom(&mut self, rom: Vec<u8>) -> Result<(), MachineError> {
        let invalid = |reason| MachineError::InvalidFirmware {
            id: DISK_ROM_FIRMWARE_ID.to_owned(),
            reason,
        };
        if self.model.built_in_drive().is_none() {
            return Err(invalid(format!(
                "the {} has no disk drive",
                self.model.display_name()
            )));
        }
        if rom.len() != DISK_ROM_SIZE {
            return Err(invalid(format!(
                "disk ROM is {} bytes; expected {DISK_ROM_SIZE}",
                rom.len()
            )));
        }
        self.disk_rom_bytes = Some(rom);
        self.rebuild_machine();
        Ok(())
    }

    /// Replace the MSX2 SUB-ROM and rebuild the wrapped machine.
    ///
    /// # Errors
    ///
    /// Returns `MachineError::InvalidFirmware` if the SUB-ROM is not
    /// exactly 16 KB.
    pub fn set_sub_rom(&mut self, sub_rom: Vec<u8>) -> Result<(), MachineError> {
        if sub_rom.len() != SUB_ROM_SIZE {
            return Err(MachineError::InvalidFirmware {
                id: SUB_ROM_FIRMWARE_ID.to_owned(),
                reason: format!(
                    "SUB-ROM is {} bytes; expected {SUB_ROM_SIZE}",
                    sub_rom.len()
                ),
            });
        }
        self.sub_rom_bytes = Some(sub_rom);
        self.rebuild_machine();
        Ok(())
    }

    /// Replace the BIOS image and rebuild the wrapped machine.
    ///
    /// # Errors
    ///
    /// Returns `MachineError::InvalidFirmware` if the BIOS is not
    /// exactly 32 KB.
    pub fn set_bios(&mut self, bios: Vec<u8>) -> Result<(), MachineError> {
        if bios.len() != BIOS_SIZE {
            return Err(MachineError::InvalidFirmware {
                id: BIOS_FIRMWARE_ID.to_owned(),
                reason: format!("BIOS is {} bytes; expected {BIOS_SIZE}", bios.len()),
            });
        }
        self.bios_bytes = Some(bios);
        self.rebuild_machine();
        Ok(())
    }

    /// Insert a cartridge into slot 1 with the given mapper.
    pub fn insert_cartridge1(&mut self, rom: Vec<u8>, mapper: MapperType) {
        self.cart1_bytes = Some(rom.clone());
        self.cart1_mapper = mapper;
        if let Some(machine) = self.machine.as_mut() {
            machine.insert_cart1(rom, mapper);
        }
    }

    /// Insert a cartridge into slot 2 with the given mapper.
    pub fn insert_cartridge2(&mut self, rom: Vec<u8>, mapper: MapperType) {
        self.cart2_bytes = Some(rom.clone());
        self.cart2_mapper = mapper;
        if let Some(machine) = self.machine.as_mut() {
            machine.insert_cart2(rom, mapper);
        }
    }

    /// Put a tape in the cassette recorder, rewound.
    pub fn insert_tape(&mut self, spans: Vec<TapeSpan>) {
        if let Some(machine) = self.machine.as_mut() {
            machine.insert_tape(spans.clone());
        }
        self.tape = Some(spans);
        self.recording = None;
    }

    /// Put a blank tape in the cassette recorder, with RECORD pressed.
    pub fn insert_blank_tape(&mut self) {
        self.tape = None;
        if let Some(machine) = self.machine.as_mut() {
            machine.insert_blank_tape();
        } else {
            self.recording = Some(Recording::new(false));
        }
    }

    /// The blank tape in the recorder, with what has been saved on it.
    #[must_use]
    pub fn recording(&self) -> Option<&Recording> {
        self.machine
            .as_ref()
            .and_then(Msx::recording)
            .or(self.recording.as_ref())
    }

    /// What the MSX has saved on a blank tape, as a `.cas` image. `None` if the
    /// tape isn't blank, or nothing has been saved. The tape is left as it was.
    ///
    /// # Errors
    ///
    /// Returns why a `.cas` image can't hold the recording.
    pub fn flush_tape_image(&self) -> Result<Option<Vec<u8>>, String> {
        self.recording().map_or(Ok(None), Recording::to_cas)
    }

    /// Put a disk in the drive.
    ///
    /// # Errors
    ///
    /// Returns an error if the model has no drive, or its disk ROM is missing.
    pub fn insert_disk(&mut self, disk: Disk) -> Result<(), MachineError> {
        if self.model.built_in_drive().is_none() {
            return Err(MachineError::UnknownMediaSlot {
                slot: "disk-1".to_owned(),
            });
        }
        if let Some(machine) = self.machine.as_mut() {
            let drive = machine.disk_interface_mut().as_mut().ok_or_else(|| {
                MachineError::MissingFirmware {
                    id: DISK_ROM_FIRMWARE_ID.to_owned(),
                }
            })?;
            drive.insert_disk(disk);
            self.disk = None;
        } else {
            self.disk = Some(disk);
        }
        Ok(())
    }

    /// The disk in the drive, with everything written to it. After a change to
    /// a model with no drive, the last one's disk is still here.
    #[must_use]
    pub fn disk(&self) -> Option<&Disk> {
        self.machine
            .as_ref()
            .and_then(Msx::disk_interface)
            .and_then(DiskInterface::disk)
            .or(self.disk.as_ref())
    }

    /// The wrapped machine when BIOS has been loaded.
    #[must_use]
    pub fn machine(&self) -> Option<&Msx> {
        self.machine.as_ref()
    }

    /// The wrapped machine when BIOS has been loaded (mutable).
    pub fn machine_mut(&mut self) -> Option<&mut Msx> {
        self.machine.as_mut()
    }

    /// Currently configured model.
    #[must_use]
    pub fn model(&self) -> Model {
        self.model
    }

    /// Cartridge slot 1 ROM image (when present). Used by the session query
    /// surface (`cartridge.cart1.loaded`).
    #[must_use]
    pub fn cart1_bytes(&self) -> Option<&[u8]> {
        self.cart1_bytes.as_deref()
    }

    /// Cartridge slot 2 ROM image (when present). Used by the session query
    /// surface (`cartridge.cart2.loaded`).
    #[must_use]
    pub fn cart2_bytes(&self) -> Option<&[u8]> {
        self.cart2_bytes.as_deref()
    }

    pub(crate) fn set_time(&mut self, time: MachineTime) {
        self.time = time;
    }

    /// Install a machine restored from a snapshot, re-deriving the host RGBA
    /// framebuffer from its live state. Replaces the cold-boot rebuild on the
    /// restore path so the resumed machine keeps its CPU/VDP/PSG/PPI/RAM and
    /// slot/bank state. Sizes the RGBA buffer from the machine's framebuffer
    /// dimensions exactly as `rebuild_machine` does, so `blank()`'s empty
    /// buffer is grown before the first draw.
    pub(crate) fn set_machine(&mut self, machine: Option<Msx>) {
        self.recording = None;
        self.disk = None;
        // A snapshot from before the drive existed has no disk ROM. The one
        // already here is fitted at the next reset.
        if let Some(disk) = machine.as_ref().and_then(Msx::disk_interface) {
            self.disk_rom_bytes = Some(disk.rom().to_vec());
        }
        self.tape = machine
            .as_ref()
            .map(Msx::tape)
            .filter(|deck| deck.has_tape())
            .map(|deck| deck.spans().to_vec());
        if let Some(machine) = machine.as_ref() {
            let width = machine.framebuffer_width();
            let height = machine.framebuffer_height();
            self.rgba_width = width;
            self.rgba_height = height;
            self.rgba_framebuffer = vec![0; (width * height * 4) as usize];
        }
        // Reset and regional replacement must use the restored media, not the
        // firmware and cartridges from before the snapshot was loaded.
        self.bios_bytes = machine.as_ref().map(|m| m.bios_rom().to_vec());
        self.sub_rom_bytes = machine.as_ref().and_then(Msx::sub_rom).map(<[u8]>::to_vec);
        self.cart1_bytes = machine
            .as_ref()
            .and_then(|m| m.cartridge(1))
            .map(|(rom, _)| rom.to_vec());
        self.cart2_bytes = machine
            .as_ref()
            .and_then(|m| m.cartridge(2))
            .map(|(rom, _)| rom.to_vec());
        self.cart1_mapper = machine
            .as_ref()
            .and_then(|m| m.cartridge(1))
            .map_or(MapperType::Plain, |(_, mapper)| mapper);
        self.cart2_mapper = machine
            .as_ref()
            .and_then(|m| m.cartridge(2))
            .map_or(MapperType::Plain, |(_, mapper)| mapper);
        self.machine = machine;
        self.update_rgba_framebuffer();
    }

    /// Rebuild the wrapped Msx instance from the current BIOS, SUB-ROM and
    /// cartridge bytes. Called after firmware / region / reset changes. An
    /// MSX2 waits for both of its ROMs.
    fn rebuild_machine(&mut self) {
        if let Some(tape) = self.machine.as_mut().and_then(|m| m.recording_mut().take()) {
            self.recording = Some(tape);
        }
        if let Some(disk) = self
            .machine
            .as_mut()
            .and_then(|m| m.disk_interface_mut().as_mut())
            .and_then(DiskInterface::eject_disk)
        {
            self.disk = Some(disk);
        }
        let Some(bios) = self.bios_bytes.clone() else {
            self.machine = None;
            return;
        };
        let sub = if self.model.is_msx2() {
            let Some(sub) = self.sub_rom_bytes.clone() else {
                self.machine = None;
                return;
            };
            Some(sub)
        } else {
            None
        };
        let mut machine = Msx::try_new(self.model, bios, sub)
            .expect("named board and required SUB-ROM presence were checked");
        if let Some(rom) = self.cart1_bytes.clone() {
            machine.insert_cart1(rom, self.cart1_mapper);
        }
        if let Some(rom) = self.cart2_bytes.clone() {
            machine.insert_cart2(rom, self.cart2_mapper);
        }
        if let Some(spans) = self.tape.clone() {
            machine.insert_tape(spans);
        }
        *machine.recording_mut() = self.recording.take();
        if let Some(rom) = self.disk_rom_bytes.clone() {
            machine
                .install_disk_rom(rom)
                .expect("the model's drive and the ROM's size were checked");
        }
        if let Some(drive) = machine.disk_interface_mut()
            && let Some(disk) = self.disk.take()
        {
            drive.insert_disk(disk);
        }
        let width = machine.framebuffer_width();
        let height = machine.framebuffer_height();
        self.rgba_width = width;
        self.rgba_height = height;
        self.rgba_framebuffer = vec![0; (width * height * 4) as usize];
        self.machine = Some(machine);
        self.update_rgba_framebuffer();
    }

    fn update_rgba_framebuffer(&mut self) {
        let Some(machine) = self.machine.as_ref() else {
            self.rgba_framebuffer.fill(0);
            return;
        };
        for (index, &pixel) in machine.framebuffer().iter().enumerate() {
            let base = index * 4;
            self.rgba_framebuffer[base] = ((pixel >> 16) & 0xff) as u8;
            self.rgba_framebuffer[base + 1] = ((pixel >> 8) & 0xff) as u8;
            self.rgba_framebuffer[base + 2] = (pixel & 0xff) as u8;
            self.rgba_framebuffer[base + 3] = ((pixel >> 24) & 0xff) as u8;
        }
    }

    /// Drain the frame's audio, the PSG with the cartridges' SCC or FM and
    /// any MSX-MUSIC mixed in (48 kHz mono f32).
    fn take_audio_buffer(&mut self) -> Vec<f32> {
        let Some(machine) = self.machine.as_mut() else {
            return Vec::new();
        };
        let mut out = vec![0.0_f32; self.audio_scratch.len()];
        machine.end_audio_frame(&mut out);
        // A whole frame, silence included. This used to trim trailing
        // zeros "to avoid emitting silence past the actual frame", but a
        // zero sample and an absent one are not the same thing to a
        // consumer that concatenates: a quiet frame contributed nothing,
        // so a capture of a silent machine wrote an empty WAV, and any
        // leading quiet shifted later audio earlier than the video it
        // belongs to (#934).
        out
    }
}

impl emu198x_shell::FamilyRuntime for MsxRuntime {
    type Model = Model;
    fn variant_ids() -> &'static [&'static str] {
        &Model::VARIANT_IDS
    }
    fn model_from_id(id: &str) -> Option<Model> {
        Model::from_variant_id(id)
    }
    fn variant_id(model: Model) -> &'static str {
        model.variant_id()
    }
    fn profile_for(model: Model) -> MachineProfile {
        profile_for(model)
    }
    fn known_firmware(model: Model) -> &'static [emu198x_shell::KnownFirmware] {
        crate::known_firmware::known_firmware(model)
    }

    fn rom_convention() -> emu198x_shell::RomConvention {
        emu198x_shell::RomConvention {
            env_var: Some("EMU198X_MSX_ROM_DIR"),
            dirs: &["microsoft-msx"],
        }
    }
    fn firmware_sources(model: Model) -> Vec<emu198x_shell::FirmwareSource> {
        model.firmware_sources()
    }
    fn from_firmware(
        model: Model,
        firmware: &emu198x_shell::FirmwareSet<'_>,
    ) -> Result<Self, MachineError> {
        Self::from_firmware(model, firmware)
    }
    fn replacement(
        &self,
        model: Model,
        firmware: &emu198x_shell::FirmwareSet<'_>,
    ) -> Result<Self, MachineError> {
        let mut replacement = Self::from_firmware(model, firmware)?;
        if let Some(cart) = &self.cart1_bytes {
            replacement.insert_cartridge1(cart.clone(), self.cart1_mapper);
        }
        if let Some(cart) = &self.cart2_bytes {
            replacement.insert_cartridge2(cart.clone(), self.cart2_mapper);
        }
        if let Some(spans) = &self.tape {
            replacement.insert_tape(spans.clone());
        }
        if let Some(machine) = &mut replacement.machine {
            *machine.recording_mut() = self.recording().cloned();
        }
        if let Some(disk) = self.disk()
            && replacement.insert_disk(disk.clone()).is_err()
        {
            replacement.disk = Some(disk.clone());
        }
        Ok(replacement)
    }
    fn native_frame_ticks(&self) -> u64 {
        self.model.frame_ticks()
    }
}

impl MsxRuntime {
    fn run_window(
        &mut self,
        target: MachineTime,
        one_frame: bool,
        host: &mut HostIo<'_>,
    ) -> Result<RunResult, MachineError> {
        if self.machine.is_none() {
            return Ok(RunResult::new(self.time, StopReason::WaitingForInput));
        }

        for event in host.input_events {
            if let Some(machine) = self.machine.as_mut() {
                apply_input_event(machine, &mut self.controller_cache, event);
            }
        }

        while self.time < target {
            let (ticks, completed) = if one_frame {
                self.machine
                    .as_mut()
                    .expect("machine checked above")
                    .run_native_frame()
            } else {
                (
                    self.machine
                        .as_mut()
                        .expect("machine checked above")
                        .run_frame(),
                    true,
                )
            };
            self.time = self.time.saturating_add(ticks);
            self.update_rgba_framebuffer();

            if !one_frame || completed {
                host.frame_sink.push_frame(FramePacket {
                    signal: None,
                    timestamp: self.time,
                    format: PixelFormat::Rgba8888,
                    width: self.rgba_width,
                    height: self.rgba_height,
                    palette: None,
                    pixels: &self.rgba_framebuffer,
                })?;
            }

            let audio = self.take_audio_buffer();
            host.audio_sink.push_audio(AudioPacket {
                timestamp: self.time,
                sample_rate: AUDIO_SAMPLE_RATE,
                channels: 1,
                samples: &audio,
            })?;
            if one_frame {
                return Ok(RunResult::new(
                    self.time,
                    if completed {
                        StopReason::ReachedTarget
                    } else {
                        StopReason::NoFrame
                    },
                ));
            }
        }

        Ok(RunResult::new(self.time, StopReason::ReachedTarget))
    }
}

impl MachineCore for MsxRuntime {
    fn set_machine<Q: emu198x_shell::SessionQueryProvider<Self>>(
        session: &mut emu198x_shell::HeadlessSession<Self, Q>,
        machine: &str,
    ) -> Result<emu198x_shell::VariantSwitched, emu198x_shell::LoaderError> {
        emu198x_shell::swap_variant(session, machine)
    }

    fn profile(&self) -> &MachineProfile {
        &self.profile
    }

    fn time(&self) -> MachineTime {
        self.time
    }

    fn reset(&mut self, _kind: ResetKind) {
        self.rebuild_machine();
        self.time = MachineTime::default();
    }

    fn load_media(&mut self, media: &MediaSet<'_>) -> Result<(), MachineError> {
        for image in &media.images {
            match (image.slot.as_ref(), image.kind) {
                ("cartridge-1", MediaKind::Cartridge) => {
                    self.insert_cartridge1(image.bytes.to_vec(), detect_mapper(image.bytes));
                }
                ("cartridge-2", MediaKind::Cartridge) => {
                    self.insert_cartridge2(image.bytes.to_vec(), detect_mapper(image.bytes));
                }
                // A writable tape with nothing on it is one to save on.
                ("tape-1", MediaKind::Tape) if image.writable && image.bytes.is_empty() => {
                    self.insert_blank_tape();
                }
                ("tape-1", MediaKind::Tape) => {
                    let spans =
                        emu198x_common_msx::cas::cas_to_stream(image.bytes).map_err(|reason| {
                            MachineError::InvalidMedia {
                                slot: "tape-1".to_owned(),
                                reason,
                            }
                        })?;
                    self.insert_tape(spans);
                }
                ("disk-1", MediaKind::Disk) if self.model.built_in_drive().is_some() => {
                    // A writable disk with nothing on it is a new one.
                    let blank = self
                        .model
                        .built_in_drive()
                        .filter(|_| image.writable && image.bytes.is_empty())
                        .map(|drive| blank_disk_image(drive.double_sided));
                    let bytes = blank.as_deref().unwrap_or(image.bytes);
                    let disk = disk_from_image(bytes, image.writable).map_err(|reason| {
                        MachineError::InvalidMedia {
                            slot: "disk-1".to_owned(),
                            reason,
                        }
                    })?;
                    self.insert_disk(disk)?;
                }
                (slot, kind) => {
                    if matches!(
                        kind,
                        MediaKind::Cartridge | MediaKind::Tape | MediaKind::Disk
                    ) {
                        return Err(MachineError::UnknownMediaSlot {
                            slot: slot.to_owned(),
                        });
                    }
                    return Err(MachineError::UnsupportedMediaKind { kind });
                }
            }
        }
        Ok(())
    }

    fn run_frame(&mut self, host: &mut HostIo<'_>) -> Result<RunResult, MachineError> {
        self.run_window(MachineTime::new(u64::MAX), true, host)
    }

    fn run_until(
        &mut self,
        target: MachineTime,
        host: &mut HostIo<'_>,
    ) -> Result<RunResult, MachineError> {
        self.run_window(target, false, host)
    }

    fn snapshot(&self) -> Result<Vec<u8>, MachineError> {
        snapshot::encode(self)
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), MachineError> {
        snapshot::decode(self, bytes)
    }

    fn eject_media(&mut self, slot: &str) -> Result<(), MachineError> {
        match slot {
            "tape-1" => {
                self.tape = None;
                self.recording = None;
                if let Some(machine) = self.machine.as_mut() {
                    *machine.recording_mut() = None;
                    *machine.tape_mut() = TapePlayer::new();
                }
                Ok(())
            }
            "disk-1" if self.model.built_in_drive().is_some() => {
                self.disk = None;
                if let Some(drive) = self
                    .machine
                    .as_mut()
                    .and_then(|m| m.disk_interface_mut().as_mut())
                {
                    drive.eject_disk();
                }
                Ok(())
            }
            "cartridge-1" | "cartridge-2" => Err(MachineError::UnsupportedOperation {
                operation: "eject_media",
            }),
            _ => Err(MachineError::UnknownMediaSlot {
                slot: slot.to_owned(),
            }),
        }
    }

    /// The recorder's PLAY and STOP keys. PLAY is down when a tape goes in, and
    /// the tape moves when the MSX also runs the motor. With a blank tape, Start
    /// presses RECORD too.
    fn command(&mut self, command: &ControlCommand) -> Result<(), MachineError> {
        if let ControlCommand::MediaTransport(command) = command {
            if command.slot != "tape-1" {
                return Err(MachineError::UnknownMediaSlot {
                    slot: command.slot.as_ref().to_owned(),
                });
            }
            let machine = self
                .machine
                .as_mut()
                .ok_or_else(|| MachineError::MissingFirmware {
                    id: BIOS_FIRMWARE_ID.to_owned(),
                })?;
            let start = match command.action {
                MediaTransportAction::Start => true,
                MediaTransportAction::Stop => false,
                _ => {
                    return Err(MachineError::UnsupportedOperation {
                        operation: "media-transport",
                    });
                }
            };
            if let Some(tape) = machine.recording_mut() {
                tape.set_recording(start);
            } else if start {
                machine.tape_mut().play();
            } else {
                machine.tape_mut().stop();
            }
            return Ok(());
        }
        Err(MachineError::UnsupportedOperation {
            operation: command.operation_name(),
        })
    }

    /// The TMS9918 family drove a television through a colour-subcarrier
    /// crystal, so its dots are not square: 8:7 on the NTSC parts, about
    /// 1.382 on the PAL TMS9929A. Presenting the 288x240 framebuffer unstretched
    /// claimed otherwise. The V9938 keeps the dot clock but its framebuffer
    /// has two columns a dot, for the 512-wide modes, so its pixels come at
    /// twice the rate and are half as wide.
    fn display(&self) -> Option<Display> {
        let columns_per_dot = if self.model.is_msx2() { 2.0 } else { 1.0 };
        Display::television_for_region(
            self.profile().region,
            emu198x_ti_tms9918::PAL_DOT_CLOCK_HZ * columns_per_dot,
            emu198x_ti_tms9918::NTSC_DOT_CLOCK_HZ * columns_per_dot,
        )
    }

    fn capabilities(&self) -> CapabilitySet {
        self.profile.capabilities.clone()
    }
    emu198x_shell::debug_target_hooks!();

    fn keyboard_target(&self) -> Option<&dyn emu198x_shell::KeyboardTarget> {
        let bios = self.machine.as_ref()?.bios_rom();
        let japanese = bios.get(KEYBOARD_TYPE).is_some_and(|id| id & 0x0F == 0);
        Some(if japanese {
            &JapaneseKeyboard
        } else {
            &KEYBOARD
        })
    }

    fn watch_target(&self) -> Option<&dyn emu198x_shell::WatchTarget> {
        self.machine
            .is_some()
            .then_some(self as &dyn emu198x_shell::WatchTarget)
    }
    fn watch_target_mut(&mut self) -> Option<&mut dyn emu198x_shell::WatchTarget> {
        if self.machine.is_some() {
            Some(self as &mut dyn emu198x_shell::WatchTarget)
        } else {
            None
        }
    }
}

// Z80 debug target via the shared macro (lazy `machine: Option<Msx>`). The
// previous hand-rolled impl differed only by an extra `tstates` field in
// cpu_state, which is available via the `msx.cpu.tstates` query.
emu198x_shell::impl_z80_debug_primitives!(MsxRuntime);

// AY register-write watch. The MSX has no memory-write watch, so only the AY
// surface is implemented; the shared `watch_ay_*` tools drive it.
impl emu198x_shell::WatchTarget for MsxRuntime {
    fn supports_ay_watch(&self) -> bool {
        true
    }

    fn start_ay_watch(&mut self) -> Result<u32, emu198x_shell::WatchError> {
        match self.machine.as_mut() {
            Some(m) => Ok(m.start_ay_write_watch()),
            None => Err(emu198x_shell::WatchError::Unsupported),
        }
    }

    fn clear_ay_watch(&mut self) -> (bool, u32) {
        let Some(m) = self.machine.as_mut() else {
            return (false, 0);
        };
        let captured = m.ay_write_watch_records().map_or(0, |r| r.len() as u32);
        let had_watch = m.ay_write_watch_records().is_some();
        m.stop_ay_write_watch();
        (had_watch, captured)
    }

    fn ay_watch_records(&self) -> Option<Vec<emu198x_shell::WatchAyRecord>> {
        self.machine
            .as_ref()?
            .ay_write_watch_records()
            .map(|records| {
                records
                    .iter()
                    .map(|r| emu198x_shell::WatchAyRecord {
                        pc: u32::from(r.pc),
                        register: r.register,
                        value: r.value,
                    })
                    .collect()
            })
    }
}
