//! The Sony HB-F1XD: a Japanese MSX2 with a double-sided disk drive.
//!
//! Source: *HB-F1XD Service Guide* (Sony, 1987). Its memory map puts the
//! SUB-ROM and Disk BASIC in slot 3-0 and 64 KB of RAM in slot 3-3, and its
//! specification gives the drive as 720 KB, on two sides.
use emu198x_common_msx::{BuiltInDrive, MsxBoard, MsxCore};
pub use emu198x_common_msx::{
    DateTime, FM_PAC_SRAM_SIZE, IoEvent, MapperType, MemoryMapper, MsxHardware, MsxLayout,
    MsxRegion, RamRegion, Rp5c01, Scc, SlotAddress, V9938, V9938Mode, Ym2413, detect_mapper,
};
/// This board's fixed wiring and topology.
pub struct Board;
impl MsxBoard for Board {
    const HARDWARE: MsxHardware = MsxHardware::SonyHbF1Xd;
    const REGION: MsxRegion = MsxRegion::Ntsc;
    const IS_MSX2: bool = true;
    const BUILT_IN_DRIVE: Option<BuiltInDrive> = Some(BuiltInDrive {
        slot: SlotAddress::expanded(3, 0),
        double_sided: true,
    });
    fn layout() -> MsxLayout {
        MsxLayout {
            sub_rom: Some(SlotAddress::expanded(3, 0)),
            ram: vec![RamRegion {
                slot: SlotAddress::expanded(3, 3),
                start: 0,
                end: 0xFFFF,
            }],
            expanded: [false, false, false, true],
            ..MsxLayout::default()
        }
    }
}
/// This fixed physical machine.
pub type Msx = MsxCore<Board>;
