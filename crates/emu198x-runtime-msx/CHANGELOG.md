# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.56.3](https://github.com/emu198x/msx/compare/emu198x-runtime-msx-v0.56.2...emu198x-runtime-msx-v0.56.3) - 2026-12-30

### Performance

- run the MSX with 55% less processor time

## [0.56.2](https://github.com/emu198x/msx/compare/emu198x-runtime-msx-v0.56.1...emu198x-runtime-msx-v0.56.2) - 2026-12-29

### Performance

- run MSX1 machines with 28-41% less processor time

## [0.56.1](https://github.com/emu198x/msx/compare/emu198x-runtime-msx-v0.56.0...emu198x-runtime-msx-v0.56.1) - 2026-12-26

### Fixed

- type the right symbols on Japanese MSXs

## [0.56.0](https://github.com/emu198x/msx/compare/emu198x-runtime-msx-v0.55.0...emu198x-runtime-msx-v0.56.0) - 2026-12-26

### Added

- [**breaking**] add the Sony HB-F1XD, with its double-sided drive

## [0.55.0](https://github.com/emu198x/msx/compare/emu198x-runtime-msx-v0.54.4...emu198x-runtime-msx-v0.55.0) - 2026-12-26

### Dependencies

- [**breaking**] updated the following local packages: emu198x-common-msx, emu198x-machine-mitsubishi-ml-f80, emu198x-machine-mitsubishi-ml-fx1, emu198x-machine-panasonic-fs-a1, emu198x-machine-philips-vg-8235-00, emu198x-machine-sony-hb-10, emu198x-machine-sony-hb-10p, emu198x-machine-sony-hb-f1, emu198x-machine-toshiba-hx-10, emu198x-machine-yamaha-cx5m

## [0.54.4](https://github.com/emu198x/msx/compare/emu198x-runtime-msx-v0.54.3...emu198x-runtime-msx-v0.54.4) - 2026-12-26

### Fixed

- let CALL FORMAT format a disk on the VG-8235

## [0.54.3](https://github.com/emu198x/msx/compare/emu198x-runtime-msx-v0.54.2...emu198x-runtime-msx-v0.54.3) - 2026-12-26

### Added

- give the Philips VG-8235 its disk drive

## [0.54.2](https://github.com/emu198x/msx/compare/emu198x-runtime-msx-v0.54.1...emu198x-runtime-msx-v0.54.2) - 2026-12-26

### Added

- record what an MSX saves to a blank tape

## [0.54.1](https://github.com/emu198x/msx/compare/emu198x-runtime-msx-v0.54.0...emu198x-runtime-msx-v0.54.1) - 2026-12-26

### Added

- load .cas tapes from a cassette recorder

## [0.54.0](https://github.com/emu198x/msx/compare/emu198x-runtime-msx-v0.53.5...emu198x-runtime-msx-v0.54.0) - 2026-12-22

### Added

- [**breaking**] move the runtime to shell 0.45

## [0.53.5](https://github.com/emu198x/msx/compare/emu198x-runtime-msx-v0.53.4...emu198x-runtime-msx-v0.53.5) - 2026-12-22

### Added

- recognise the MSX machines' ROMs by checksum

## [0.53.4](https://github.com/emu198x/msx/compare/emu198x-runtime-msx-v0.53.3...emu198x-runtime-msx-v0.53.4) - 2026-12-12

### Added

- expose CPU bus activity for deterministic replay

### Changed

- First release under the `emu198x-runtime-msx` name. Until now the crate was
  `runtime-msx`, versioned with the Emu198x suite and unpublished.

### Added

- Six real MSX1 machines beside the two regional presets: Sony HB-10P, Toshiba HX-10, Mitsubishi ML-F80, Yamaha CX5M, Mitsubishi ML-FX1 and Sony HB-10. Each carries its slot layout, region and year from openMSX's machine configuration, and looks for its own BIOS dump before `msx.rom`.
- MSX2: two regional presets on C-BIOS's layout (`microsoft-msx2-ntsc`, `microsoft-msx2-pal`) and the Philips VG-8235, Sony HB-F1 and Panasonic FS-A1. An MSX2 takes a second firmware image, the 16 KB SUB-ROM (`msx2-sub-rom`, `msx2ext.rom`), and the main ROM falls back to `msx2.rom`. New queries: `vdp.screen_mode`, `mapper.registers` and `rtc`; `vdp` names its chip. The snapshot version is now 9.
- SCC, Sound Cartridge and FM-PAC cartridges are heard: the frame's audio mixes them with the PSG. An FM-PAC is detected by its signature on the media path. The snapshot version is now 10.

### Changed

- The MSX2 models now declare their own machine id, `microsoft-msx2`; the MSX1 models keep `microsoft-msx1`. Model ids, firmware and snapshots are unchanged.
- Advance live-machine snapshots to version 8: the machine now carries its slot layout and subslot registers.
- Advance live-machine snapshots to version 3 and rehydrate the Z80 walker sequence before resumed execution; version 2 cannot preserve accepted interrupt response identity

## [0.2.0](https://github.com/emu198x/emu198x/releases/tag/runtime-msx-v0.2.0) - 2026-06-04

### Added

- shared DebugTarget MCP debug tools + MSX/VIC-20 pilot
- *(msx)* operational parity — runtime crate, MCP server, shell-backed script

### Other

- *(release)* independent per-machine versioning, baseline 0.2.0
- *(debug)* make the debug-target macros storage-agnostic
- *(z80)* collapse per-machine stepping into a shared Z80Stepper trait
- rustfmt the workspace clean
- workspace clippy autofix sweep
