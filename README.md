# pincushion

An embedded Rust playground for microcontrollers, sensors, and displays.

The first experiment is an offline CO₂ monitor with current readings and a
history chart on an e-ink display. Development starts on the desktop, before
connecting hardware.

## Status

Phase 3 adds a reusable virtual clock and scripted inputs in `pincushion-sim`.
The air-quality simulator runs the same `no_std` core intended for firmware.
Display rendering and persistence follow in later phases.

## Run the simulator

```sh
cargo run --locked -p air-quality-sim
cargo run --locked -p air-quality-sim -- 3
```

The optional day count defaults to one and accepts 1–255. Each simulated day
starts at 450 ppm. CO₂ rises from 08:00, a reading goes missing at noon, and a
communication fault lasts from 12:05 until recovery at 12:15. The runner prints
the final 24 hours of five-minute samples and their valid CO₂ mean. It runs
without sleeps, hardware or a window system.

## Development conventions

- Rust 2024 with the same pinned toolchain and strict lint policy as Firehawk.
- A multi-project workspace with reusable simulation and display test crates.
- An allocation-free `no_std` application core per project, shared by its desktop
  runner and firmware.
- Deterministic simulation with explicit clocks, readings, and failure scenarios.
- Hardware access and host dependencies kept at application boundaries.

`rust-toolchain.toml` selects Rust 1.101.0, Clippy, and rustfmt. As the workspace
is extended, each crate must inherit the workspace lint policy.

## Checks

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
rustup target add thumbv8m.main-none-eabihf
cargo check -p air-quality-core --lib --target thumbv8m.main-none-eabihf --locked
```

CI runs these checks in the required `check` job. The embedded check validates
library compatibility, not board boot or hardware behaviour. Commit `Cargo.lock`
for reproducible workspace checks.

The core accepts session-relative timestamps and sensor observations. It retains
a fixed number of events, including missing data and failures, and reports current
fresh/stale/error status. Its CO₂ aggregate is a sample-weighted integer mean of
retained valid CO₂ values. Each field independently records a valid, missing, or
invalid measurement, preserving usable values in partial readings. Sampling intervals and stale thresholds are supplied
by the caller; no hardware timing policy is hard-coded.

## Workspace direction

Reusable host tools live in `crates/`; experiments live in
`projects/<name>/`, each with its own core, simulator runner, and firmware packages.
The first experiment will establish deterministic clock/scenario utilities and
headless display preview/export that later projects can reuse. Shared tools stay
independent of project-specific sensor models, UI layouts, and storage formats.
This starts with application simulation; MCU instruction emulation is a separate
future choice.

## First experiment

The simulator models CO₂, temperature, and relative humidity, with
bounded history and missing-data handling. Monochrome rendering is planned.
RP2350 firmware and an SCD41 are provisional hardware choices. The exact board,
display dimensions/controller revision, storage budget, and sampling policy remain
to be confirmed. A 400 × 300 preview is an initial design assumption.

Networking and other sensors can be explored later without making them dependencies
of this experiment.

## License

[The Unlicense](LICENSE).
