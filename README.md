# msx

The MSX family: shared MSX wiring, the ten manufacturer boards, and the headless runtime.

| Crate | Registry |
|---|---|
| [`emu198x-common-msx`](crates/emu198x-common-msx) | [crates.io](https://crates.io/crates/emu198x-common-msx) |
| [`emu198x-machine-mitsubishi-ml-f80`](crates/emu198x-machine-mitsubishi-ml-f80) | [crates.io](https://crates.io/crates/emu198x-machine-mitsubishi-ml-f80) |
| [`emu198x-machine-mitsubishi-ml-fx1`](crates/emu198x-machine-mitsubishi-ml-fx1) | [crates.io](https://crates.io/crates/emu198x-machine-mitsubishi-ml-fx1) |
| [`emu198x-machine-panasonic-fs-a1`](crates/emu198x-machine-panasonic-fs-a1) | [crates.io](https://crates.io/crates/emu198x-machine-panasonic-fs-a1) |
| [`emu198x-machine-philips-vg-8235-00`](crates/emu198x-machine-philips-vg-8235-00) | [crates.io](https://crates.io/crates/emu198x-machine-philips-vg-8235-00) |
| [`emu198x-machine-sony-hb-10`](crates/emu198x-machine-sony-hb-10) | [crates.io](https://crates.io/crates/emu198x-machine-sony-hb-10) |
| [`emu198x-machine-sony-hb-10p`](crates/emu198x-machine-sony-hb-10p) | [crates.io](https://crates.io/crates/emu198x-machine-sony-hb-10p) |
| [`emu198x-machine-sony-hb-f1`](crates/emu198x-machine-sony-hb-f1) | [crates.io](https://crates.io/crates/emu198x-machine-sony-hb-f1) |
| [`emu198x-machine-sony-hb-f1xd`](crates/emu198x-machine-sony-hb-f1xd) | [crates.io](https://crates.io/crates/emu198x-machine-sony-hb-f1xd) |
| [`emu198x-machine-toshiba-hx-10`](crates/emu198x-machine-toshiba-hx-10) | [crates.io](https://crates.io/crates/emu198x-machine-toshiba-hx-10) |
| [`emu198x-machine-yamaha-cx5m`](crates/emu198x-machine-yamaha-cx5m) | [crates.io](https://crates.io/crates/emu198x-machine-yamaha-cx5m) |
| [`emu198x-runtime-msx`](crates/emu198x-runtime-msx) | [crates.io](https://crates.io/crates/emu198x-runtime-msx) |

Part of [Emu198x](https://github.com/emu198x/emu198x), a family of
cycle-accurate retro-computing emulators. Used by the Emu198x MSX binary and the browser fleet.

Each crate is versioned on its own and bumps only when it changes. Releases go
through release-plz: merging its release pull request tags the crate and
publishes it.

Licensed GPL-2.0-or-later.
