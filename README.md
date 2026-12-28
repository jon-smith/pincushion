# pincushion

An embedded Rust playground for microcontrollers, sensors, and displays.

The first experiment is an offline CO₂ monitor with current readings and a
history chart on an e-ink display. Development starts on the desktop, before
connecting hardware.

## Status

Repository foundations only. There are no Rust crates or runnable commands yet.
See the [pre-hardware plan](docs/pre-hardware-plan.md) for the implementation
sequence and completion criteria.

## Development conventions

- Rust 2024 with the same pinned toolchain and strict lint policy as Firehawk.
- A multi-project workspace with reusable simulation and display test crates.
- An allocation-free `no_std` application core per project, shared by its desktop
  runner and firmware.
- Deterministic simulation with explicit clocks, readings, and failure scenarios.
- Hardware access and host dependencies kept at application boundaries.

`rust-toolchain.toml` selects Rust 1.101.0, Clippy, and rustfmt. Once the workspace
exists, each crate will inherit the workspace lint policy. Build and test commands
will be added with the crates they validate.

## Workspace direction

Reusable host tools will live in `crates/`; experiments will live in
`projects/<name>/`, each with its own core, simulator runner, and firmware packages.
The first experiment will establish deterministic clock/scenario utilities and
headless display preview/export that later projects can reuse. Shared tools stay
independent of project-specific sensor models, UI layouts, and storage formats.
This starts with application simulation; MCU instruction emulation is a separate
future choice.

## First experiment

The initial simulator will model CO₂, temperature, and relative humidity, with
bounded history, missing-data handling, and monochrome display rendering.
RP2350 firmware and an SCD41 are provisional hardware choices. The exact board,
display dimensions/controller revision, storage budget, and sampling policy remain
to be confirmed. A 400 × 300 preview is an initial design assumption.

Networking and other sensors can be explored later without making them dependencies
of this experiment.

## License

[The Unlicense](LICENSE).
