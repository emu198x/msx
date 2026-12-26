//! Family-owned query surface for the MSX1 runtime.

use crate::machine::MsxMachine as Msx;
use emu198x_common_msx::{Disk, DiskInterface, Recording};
use emu198x_shell::{QueryError, QueryResult, SessionQueryProvider};
use serde_json::json;

use crate::runtime::MsxRuntime;

/// Paths the MSX1 runtime answers via `query()`.
///
/// Chip state is exposed as fine-grained leaves (`vdp.scanline`, …) plus a
/// grouped object path per chip (`vdp`, `ay`, `ppi`) that returns the whole
/// snapshot in one call — the ergonomics the old bespoke `query_vdp` /
/// `query_psg` / `query_ppi` tools gave, now on the generic `query` surface.
/// The AY-3-8910 (MSX calls it the PSG) uses the canonical `ay.*` namespace
/// shared with the Spectrum.
pub(crate) const MSX_QUERY_PATHS: &[&str] = &[
    "ay",
    "ay.registers",
    "ay.selected_register",
    "bios.loaded",
    "cartridge.cart1.loaded",
    "cartridge.cart2.loaded",
    "cpu.pc",
    "cpu.sp",
    "cpu.tstates",
    "disk.loaded",
    "disk.motor_on",
    "disk.track",
    "disk.written",
    "machine.frame_count",
    "machine.region",
    "mapper.registers",
    "ppi",
    "ppi.keyboard_row",
    "ppi.port_a",
    "ppi.port_c",
    "ppi.caps_led_on",
    "ppi.cassette_motor_on",
    "ppi.cassette_output",
    "ppi.key_click_output",
    "rtc",
    "tape.loaded",
    "tape.motor_on",
    "tape.playing",
    "tape.progress",
    "tape.recorded_half_waves",
    "tape.recording",
    "tape.span_count",
    "tape.span_countdown",
    "tape.span_index",
    "vdp",
    "vdp.framebuffer_height",
    "vdp.framebuffer_width",
    "vdp.scanline",
    "vdp.screen_mode",
];

/// MSX1-family query provider layered above the shared shell surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MsxSessionQueryProvider;

impl SessionQueryProvider<MsxRuntime> for MsxSessionQueryProvider {
    fn query_paths(&self, _machine: &MsxRuntime, prefix: Option<&str>) -> Vec<String> {
        let mut paths: Vec<String> = MSX_QUERY_PATHS
            .iter()
            .copied()
            .filter(|path| prefix.is_none_or(|prefix| path.starts_with(prefix)))
            .map(str::to_owned)
            .collect();
        paths.sort_unstable();
        paths
    }

    fn query(&self, machine: &MsxRuntime, path: &str) -> Result<Option<QueryResult>, QueryError> {
        let value = match path {
            "bios.loaded" => json!(machine.machine().is_some()),
            "cartridge.cart1.loaded" => json!(machine.cart1_bytes().is_some()),
            "cartridge.cart2.loaded" => json!(machine.cart2_bytes().is_some()),
            "machine.region" => json!(format!("{:?}", machine.model().region())),
            "machine.frame_count" => {
                json!(machine.machine().map_or(0, Msx::frame_count))
            }
            "cpu.pc" => json!(loaded_machine(machine, path)?.cpu().regs.pc),
            "cpu.sp" => json!(loaded_machine(machine, path)?.cpu().regs.sp),
            "cpu.tstates" => json!(loaded_machine(machine, path)?.cpu_tstates()),

            // VDP (TMS9918 or V9938) — grouped snapshot + leaves.
            "vdp" => {
                let msx = loaded_machine(machine, path)?;
                json!({
                    "chip": if msx.is_msx2() { "V9938" } else { "TMS9918" },
                    "scanline": msx.vdp_scanline(),
                    "framebuffer_width": msx.framebuffer_width(),
                    "framebuffer_height": msx.framebuffer_height(),
                })
            }
            "vdp.scanline" => json!(loaded_machine(machine, path)?.vdp_scanline()),
            "vdp.framebuffer_width" => {
                json!(loaded_machine(machine, path)?.framebuffer_width())
            }
            "vdp.framebuffer_height" => {
                json!(loaded_machine(machine, path)?.framebuffer_height())
            }
            "vdp.screen_mode" => {
                let msx = loaded_machine(machine, path)?;
                json!(msx.v9938().map(|vdp| format!("{:?}", vdp.mode())))
            }

            // MSX2 memory mapper and clock.
            "mapper.registers" => {
                json!(loaded_machine(machine, path)?.mapper_registers())
            }
            "rtc" => {
                let msx = loaded_machine(machine, path)?;
                json!(msx.rtc().map(|rtc| {
                    let now = rtc.date_time();
                    format!(
                        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                        now.year, now.month, now.day, now.hour, now.minute, now.second
                    )
                }))
            }

            // AY-3-8910 PSG — grouped snapshot + leaves.
            "ay" => {
                let psg = loaded_machine(machine, path)?.psg();
                json!({
                    "selected_register": psg.selected_register(),
                    "registers": hex_bytes(psg.registers()),
                })
            }
            "ay.selected_register" => {
                json!(loaded_machine(machine, path)?.psg().selected_register())
            }
            "ay.registers" => json!(hex_bytes(loaded_machine(machine, path)?.psg().registers())),

            // Intel 8255 PPI — grouped snapshot + leaves.
            "ppi" => {
                let msx = loaded_machine(machine, path)?;
                let ppi = msx.ppi();
                json!({
                    "port_a": format!("${:02X}", ppi.port_a()),
                    "port_c": format!("${:02X}", ppi.port_c()),
                    "keyboard_row": ppi.port_c() & 0x0F,
                    "caps_led_on": msx.caps_led_on(),
                    "cassette_motor_on": msx.cassette_motor_on(),
                    "cassette_output": msx.cassette_output(),
                    "key_click_output": msx.key_click_output(),
                })
            }
            "ppi.port_a" => {
                json!(format!(
                    "${:02X}",
                    loaded_machine(machine, path)?.ppi().port_a()
                ))
            }
            "ppi.keyboard_row" => json!(loaded_machine(machine, path)?.ppi().port_c() & 0x0F),
            "ppi.port_c" => json!(format!(
                "${:02X}",
                loaded_machine(machine, path)?.ppi().port_c()
            )),
            "ppi.caps_led_on" => json!(loaded_machine(machine, path)?.caps_led_on()),
            "ppi.cassette_motor_on" => json!(loaded_machine(machine, path)?.cassette_motor_on()),
            "ppi.cassette_output" => json!(loaded_machine(machine, path)?.cassette_output()),
            "ppi.key_click_output" => json!(loaded_machine(machine, path)?.key_click_output()),

            // The disk drive.
            "disk.loaded" => json!(machine.disk().is_some()),
            "disk.motor_on" => {
                let drive = loaded_machine(machine, path)?.disk_interface();
                json!(drive.is_some_and(DiskInterface::motor_on))
            }
            "disk.track" => {
                let drive = loaded_machine(machine, path)?.disk_interface();
                json!(drive.map(DiskInterface::head_track))
            }
            "disk.written" => json!(machine.disk().is_some_and(Disk::is_dirty)),

            // The cassette recorder, under the names other machines use.
            "tape.loaded" => json!(loaded_machine(machine, path)?.tape().has_tape()),
            "tape.motor_on" => json!(loaded_machine(machine, path)?.cassette_motor_on()),
            "tape.playing" => json!(loaded_machine(machine, path)?.tape().is_playing()),
            "tape.progress" => json!(loaded_machine(machine, path)?.tape().progress()),
            "tape.recorded_half_waves" => {
                let tape = loaded_machine(machine, path)?.recording();
                json!(tape.map_or(0, Recording::half_waves))
            }
            "tape.recording" => {
                let tape = loaded_machine(machine, path)?.recording();
                json!(tape.is_some_and(Recording::is_recording))
            }
            "tape.span_count" => json!(loaded_machine(machine, path)?.tape().span_count()),
            "tape.span_countdown" => {
                json!(loaded_machine(machine, path)?.tape().span_countdown())
            }
            "tape.span_index" => json!(loaded_machine(machine, path)?.tape().span_index()),

            _ => return Ok(None),
        };

        Ok(Some(QueryResult {
            path: path.to_owned(),
            value,
        }))
    }
}

/// Format a register file as `$XX` hex strings, matching the shape the old
/// `query_psg` tool returned.
fn hex_bytes(bytes: &[u8]) -> Vec<String> {
    bytes.iter().map(|b| format!("${b:02X}")).collect()
}

fn loaded_machine<'a>(runtime: &'a MsxRuntime, path: &str) -> Result<&'a Msx, QueryError> {
    runtime
        .machine()
        .ok_or_else(|| QueryError::UnavailablePath {
            path: path.to_owned(),
            reason: "BIOS not loaded — load firmware first",
        })
}
