//! Fixed Philips VG-8235/00 board preserving the currently implemented base hardware.
use emu198x_common_msx::{BuiltInDrive, MsxBoard, MsxCore};
pub use emu198x_common_msx::{
    DateTime, FM_PAC_SRAM_SIZE, IoEvent, MapperType, MemoryMapper, MsxHardware, MsxLayout,
    MsxRegion, RamRegion, Rp5c01, Scc, SlotAddress, V9938, V9938Mode, Ym2413, detect_mapper,
};
/// This board's fixed wiring and topology.
pub struct Board;
impl MsxBoard for Board {
    const HARDWARE: MsxHardware = MsxHardware::PhilipsVg8235;
    const REGION: MsxRegion = MsxRegion::Pal;
    const IS_MSX2: bool = true;
    // The service manual has MSX-DOS in slot 3-3, and gives the drive as 0.5 MB
    // unformatted, which is one side.
    const BUILT_IN_DRIVE: Option<BuiltInDrive> = Some(BuiltInDrive {
        slot: SlotAddress::expanded(3, 3),
        double_sided: false,
    });
    fn layout() -> MsxLayout {
        MsxLayout {
            sub_rom: Some(SlotAddress::expanded(3, 0)),
            ram: Vec::new(),
            mapper: Some(MemoryMapper {
                slot: SlotAddress::expanded(3, 2),
                size_kb: 128,
            }),
            expanded: [false, false, false, true],
            ..MsxLayout::default()
        }
    }
}
/// This fixed physical machine.
pub type Msx = MsxCore<Board>;
