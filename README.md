# pincushion

An embedded Rust playground for microcontrollers, sensors and displays.

The first project is an offline CO₂ monitor with temperature, humidity and a
400 × 300 e-ink dashboard, developed on the desktop before hardware arrives.

## Air quality simulator

Run from the workspace root:

```sh
cargo run --locked -p air-quality-sim -- 3          # Simulate three days
cargo run --locked -p air-quality-sim -- --png     # Export dashboard
cargo run --locked -p air-quality-sim -- --preview # Open dashboard
cargo run --locked -p air-quality-sim --features window -- --live
```

- Day count: 1–255 (default: 1).
- Add `--gray` for four grey levels. PNGs are saved in `simulator-output/`.
- Live playback: Space to pause, Right Arrow to step, G to switch palette,
  F to toggle a sensor fault, N for older sessions, L for live, Escape to close.
  Linux requires X11.

## Persist history

Add `--store simulator-output/history.bin` to a simulation or live run.
Each run starts a new session; the latest 1,152 observations survive restarts.

## Pre-hardware demo

Run from the workspace root.

```sh
sh scripts/pre-hardware-demo.sh
```

The demo runs the same virtual day twice, including a missing reading, a
communication fault and recovery. The second run reloads the first day's
history and appends a new session. Each demo prints the paths to its own
history file and to the directory containing the monochrome and grayscale
400 × 300 PNGs.

## Workspace

- `crates/` — reusable simulation and display utilities.
- `projects/air-quality/core/` — allocation-free, `no_std` application logic.
- `projects/air-quality/sim/` — desktop simulation and scenarios.

Rust 2024, with a pinned toolchain, strict workspace lints and deterministic
simulation. Hardware and host dependencies stay outside application cores.

## Development

See the [project plan](docs/pre-hardware-plan.md) for architecture, milestones
and validation commands. Hardware choices remain provisional; see
[hardware assumptions](docs/hardware.md).

## License

[The Unlicense](LICENSE).
