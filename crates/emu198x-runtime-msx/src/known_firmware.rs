//! The published dumps of the MSX firmware, by chip, size and SHA-1.
//!
//! The names and checksums are those of MAME's ROM sets for each machine. `emu198x-shell` finds
//! a chip by them whatever its file is called, on its own or in a set's zip.

use emu198x_shell::{DumpPart, KnownFirmware};

use crate::profiles::{BIOS_FIRMWARE_ID, DISK_ROM_FIRMWARE_ID, Model, SUB_ROM_FIRMWARE_ID};

const HB10P: &[KnownFirmware] = &[KnownFirmware::new(
    BIOS_FIRMWARE_ID,
    &[DumpPart::whole(
        "10pbios.ic12",
        0x8000,
        "5e7c8eab238712d1e18b0219c0f4d4dae180420d",
    )],
)];
const HX10: &[KnownFirmware] = &[KnownFirmware::new(
    BIOS_FIRMWARE_ID,
    &[DumpPart::whole(
        "hx10bios.ic2",
        0x8000,
        "4dad9de7c28b452351cc12910849b51bd9a37ab3",
    )],
)];
const MLF80: &[KnownFirmware] = &[KnownFirmware::new(
    BIOS_FIRMWARE_ID,
    &[DumpPart::whole(
        "mlf80bios.ic2d",
        0x8000,
        "8963fc041975f31dc2ab1019cfdd4967999de53e",
    )],
)];
const MLFX1: &[KnownFirmware] = &[KnownFirmware::new(
    BIOS_FIRMWARE_ID,
    &[DumpPart::whole(
        "mlfx1bios.ic6c",
        0x8000,
        "0cbe0df4af45e8f531e9c761403ac9e71808f20c",
    )],
)];
const HB10: &[KnownFirmware] = &[KnownFirmware::new(
    BIOS_FIRMWARE_ID,
    &[DumpPart::whole(
        "hb10bios.ic12",
        0x8000,
        "302afb5d8be26c758309ca3df611ae69cced2821",
    )],
)];
const VG8235_00: &[KnownFirmware] = &[
    KnownFirmware::new(
        BIOS_FIRMWARE_ID,
        &[DumpPart::whole(
            "8235_00.u48",
            0x8000,
            "5e1a4bd6826b29302a1eb88c340477e7cbd0b50a",
        )],
    ),
    KnownFirmware::new(
        SUB_ROM_FIRMWARE_ID,
        &[DumpPart::whole(
            "8235_00.u49",
            0x4000,
            "c289dad246364e2dd716c457ca5eecf98e76c9ab",
        )],
    ),
    KnownFirmware::new(
        DISK_ROM_FIRMWARE_ID,
        &[DumpPart::whole(
            "8235_00.u50",
            0x4000,
            "7ce255ab63ba79f81d8b83d66f1108062d0b61f1",
        )],
    ),
];
const HBF1: &[KnownFirmware] = &[
    KnownFirmware::new(
        BIOS_FIRMWARE_ID,
        &[DumpPart::whole(
            "f1bios.rom",
            0x8000,
            "0081ea0d25bc5cd8d70b60ad8cfdc7307812c0fd",
        )],
    ),
    KnownFirmware::new(
        SUB_ROM_FIRMWARE_ID,
        &[DumpPart::whole(
            "f1ext.rom",
            0x4000,
            "b8e30d604d319d511cbfbc61e5d8c38fbb9c5a33",
        )],
    ),
];
const HBF1XD: &[KnownFirmware] = &[
    KnownFirmware::new(
        BIOS_FIRMWARE_ID,
        &[DumpPart::whole(
            "f1xdbios.rom.ic27",
            0x8000,
            "4ce41fcc1a603411ec4e99556409c442078f0ecf",
        )],
    ),
    KnownFirmware::new(
        SUB_ROM_FIRMWARE_ID,
        &[DumpPart::whole(
            "f1xdext.rom.ic27",
            0x4000,
            "0fbd45ef3dd7bb82d4c31f1947884f411f1ca344",
        )],
    ),
    KnownFirmware::new(
        DISK_ROM_FIRMWARE_ID,
        &[DumpPart::whole(
            "f1xddisk.rom.ic27",
            0x4000,
            "12f2cc79b3d09723840bae774be48c0d721ec1c6",
        )],
    ),
];
/// One 128 KiB chip: the BIOS, the sub-ROM, then the desk software. MAME's
/// `fsa1a` set has the same firmware as separate dumps.
const FSA1_IC3: DumpPart = DumpPart::whole(
    "fsa1.ic3",
    0x20000,
    "7bbe3f355d3129592268ae87f40ea7e3ced88f98",
);
const FSA1: &[KnownFirmware] = &[
    KnownFirmware::new(BIOS_FIRMWARE_ID, &[FSA1_IC3.slice(0, 0x8000)]),
    KnownFirmware::new(
        BIOS_FIRMWARE_ID,
        &[DumpPart::whole(
            "a1bios.rom",
            0x8000,
            "0081ea0d25bc5cd8d70b60ad8cfdc7307812c0fd",
        )],
    ),
    KnownFirmware::new(SUB_ROM_FIRMWARE_ID, &[FSA1_IC3.slice(0x8000, 0x4000)]),
    KnownFirmware::new(
        SUB_ROM_FIRMWARE_ID,
        &[DumpPart::whole(
            "a1ext.rom",
            0x4000,
            "0fbd45ef3dd7bb82d4c31f1947884f411f1ca344",
        )],
    ),
];

pub(crate) const fn known_firmware(model: Model) -> &'static [KnownFirmware] {
    match model {
        Model::SonyHb10p => HB10P,
        Model::ToshibaHx10 => HX10,
        Model::MitsubishiMlF80 => MLF80,
        Model::MitsubishiMlFx1 => MLFX1,
        Model::SonyHb10 => HB10,
        // MAME has no set for the European CX5M.
        Model::YamahaCx5m => &[],
        Model::PhilipsVg8235 => VG8235_00,
        Model::SonyHbF1 => HBF1,
        Model::PanasonicFsA1 => FSA1,
        Model::SonyHbF1Xd => HBF1XD,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_dump_is_for_an_image_its_model_takes() {
        for model in Model::ALL {
            let sources = model.firmware_sources();
            for entry in known_firmware(model) {
                assert!(
                    sources.iter().any(|source| source.id == entry.id),
                    "{model:?}: {}",
                    entry.id
                );
                assert_eq!(
                    entry.image_size(),
                    if entry.id == BIOS_FIRMWARE_ID {
                        0x8000
                    } else {
                        0x4000
                    },
                    "{model:?}: {}",
                    entry.id
                );
                for part in entry.parts {
                    assert!(part.offset + part.length <= part.size, "{}", part.chip);
                    assert_eq!(part.sha1.len(), 40, "{}", part.chip);
                }
            }
        }
    }
}
