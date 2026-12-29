# pincushion

Embedded Rust experiments. The first project is an offline CO₂, temperature
and humidity monitor with a 400 × 300 e-ink dashboard.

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
- Live playback: Space to pause, Right Arrow to step while paused, G to switch palette,
  F to toggle a sensor fault, N for older sessions, L for live, Escape to close.
  Linux requires X11.

## Persist history

Add `--store simulator-output/history.bin` to a simulation or live run.
Each run starts a new session; the latest 1,152 observations survive restarts.

## Restart demo

```sh
sh scripts/pre-hardware-demo.sh
```

Runs the same virtual day twice with a sensor fault and recovery. Prints the
paths to both dashboard PNGs and the shared history file.

## Workspace

- `crates/` — reusable simulation and display utilities.
- `projects/air-quality/core/` — allocation-free, `no_std` application logic.
- `projects/air-quality/sim/` — desktop simulation and scenarios.

[Contributor guidance](AGENTS.md) · [Hardware assumptions](docs/hardware.md)

## License

[The Unlicense](LICENSE).
