#!/usr/bin/env python3
"""Build synthetic, fully-free firmware images that prove a machine boots.

Most machines here need their manufacturer's ROM to reach a prompt, and that
ROM cannot be copied to a public CI runner. So the claim that matters most —
"does this machine start at all" — is the one public CI can least often
check.

A synthetic firmware image answers a weaker but real version of it. Every
machine crate takes its ROM as bytes, so the ROM socket can hold code this
project wrote. That proves the reset vector is fetched, the ROM is readable
where the memory map says it is, the CPU executes, the video chip takes its
programming, and a frame reaches the framebuffer.

**It does not prove the manufacturer's firmware boots.** That is a different
and stronger claim, available only where the real ROM may be distributed —
the Sinclair and Amstrad line, which boots its own firmware in CI. The two
should be worded differently wherever they are reported.

## The MSX image

The MSX drives a TMS9918. The program points the backdrop at a colour the
power-on state does not hold, enables the display, and spins. The TMS9918's
palette is fixed in silicon, so no colour memory needs loading.

Entry 15 is white; entry 0, the power-on value, is transparent. A machine
that never ran the firmware cannot show white.

`--check` rebuilds the images and compares them with the committed files
instead of writing, for CI.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

HERE = Path(__file__).parent

BACKDROP_INDEX = 0x0F  # TMS9918 palette entry 15 — white.

def vdp_register(control_port: int, index: int, value: int) -> bytes:
    """Write `value` to TMS9918 register `index`.

    The control port takes the data byte, then `$80 | index`.
    """
    return bytes(
        [
            0x3E, value,               # ld a, value
            0xD3, control_port,        # out (port), a
            0x3E, 0x80 | index,        # ld a, $80|index
            0xD3, control_port,        # out (port), a
        ]
    )


def program(control_port: int) -> bytes:
    return b"".join(
        [
            bytes([0xF3]),                                   # di
            vdp_register(control_port, 7, BACKDROP_INDEX),   # backdrop
            vdp_register(control_port, 1, 0x40),             # display on
            vdp_register(control_port, 0, 0x00),             # graphics I
            bytes([0x18, 0xFE]),                             # jr $
        ]
    )


def build(size: int, control_port: int) -> bytes:
    rom = bytearray(b"\xFF" * size)
    code = program(control_port)
    rom[: len(code)] = code
    return bytes(rom)


# name -> builder.
IMAGES = {
    # name -> (ROM size, VDP control port). Only the control port is needed:
    # registers are written there, and the fixed palette means nothing goes
    # to the data port.
    "msx.rom": lambda: build(0x8000, 0x99),
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out-dir", type=Path, default=HERE)
    parser.add_argument(
        "--check",
        action="store_true",
        help="rebuild and compare with the committed images instead of writing",
    )
    args = parser.parse_args()

    drifted = []
    for name, builder in sorted(IMAGES.items()):
        path = args.out_dir / name
        image = builder()
        if args.check:
            current = path.read_bytes() if path.exists() else b""
            if current != image:
                drifted.append(name)
        else:
            path.write_bytes(image)
            print(f"wrote {path} ({len(image)} bytes)")

    if drifted:
        print(f"synthetic firmware images have drifted: {', '.join(drifted)}", file=sys.stderr)
        print(
            "Run `python3 test-data/synthetic-firmware/build-synthetic-firmware.py` and commit.",
            file=sys.stderr,
        )
        return 1
    if args.check:
        print(f"synthetic firmware images are current ({len(IMAGES)})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
