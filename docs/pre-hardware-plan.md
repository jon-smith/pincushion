# Pre-hardware plan

Build an offline CO₂ monitor on the desktop before connecting hardware. Keep the
repository broad enough for future microcontroller experiments.

## Architecture

Agreed direction: a multi-project Rust workspace with reusable host simulation
and test crates. Each experiment owns an allocation-free `no_std` application
core that is shared by its desktop runner and firmware. Hardware drivers, host
files, and runtime choices belong at the boundaries. Sensor and display choices
for the first experiment remain provisional; see [hardware assumptions](hardware.md).

Proposed layout, to be created as each stage lands:

```text
crates/
  pincushion-sim/          # host clock, scenario execution, scripted inputs/faults
  pincushion-display/      # host framebuffer preview/export; optional window backend
projects/
  air-quality/
    core/                 # measurements, history, sampling, UI and storage format
    sim/                  # thin runner plus air-quality scenarios and assertions
    firmware/
      rp2350/             # board-specific binary, added after board confirmation
```

All packages live in one root Cargo workspace, with shared toolchain, lint policy,
and dependency versions. Future experiments add `projects/<name>/` packages and
reuse the same host tools without depending on the air-quality project.

Reusable crates must not depend on project crates or contain CO₂ models, sensor
thresholds, chart layouts, or project storage formats. The simulation crate owns
virtual time, deterministic stepping, scripted input/failure delivery, and reusable
scenario utilities. The display crate owns host preview/export plumbing; each
project's core owns its device-independent drawing code. Project runners compose
these facilities with their own application state and scenarios. Native window
support is optional so headless tests need no window system.

Keep interfaces small and driven by implemented scenarios. Introduce reusable
utilities with the first experiment, then verify the boundary with a minimal
second test client, such as a button/LED state machine, using the same clock and
scenario machinery. This client is a framework integration fixture, not another
full product. Avoid a universal device model or plugin system before it is needed.
Only introduce a shared `no_std` interface crate if a concrete cross-project need
emerges; application cores must never depend on host simulation crates.

Here, simulation means exercising application logic through substituted inputs,
time, storage, and display backends. Instruction-level MCU emulation is outside
the initial scope; adding it later should be a separate backend decision.

Candidate libraries include `embedded-graphics` for shared rendering and a desktop
simulator backend. Select and verify versions when implementing; Embassy and
hardware drivers are deferred until the board and display are confirmed.

## Branch sequence

Merge each stage before starting the next branch.

1. **`chore/repo-foundation`**: README, agent guidance, ignore/editor rules, pinned
   toolchain, formatter/Clippy configuration, and this plan. No application crates.
2. **`feat/air-quality-core`**: multi-project Cargo workspace, inherited lints,
   project-local application core, typed measurements,
   explicit time, bounded history, aggregation, sampling decisions, and
   missing/stale/error states. Test rollover, time gaps, arithmetic boundaries, and
   recovery. Add host CI and a cross-target library check at this stage.
3. **`feat/simulation-framework`**: reusable `pincushion-sim` host crate and thin
   air-quality runner. Add deterministic normal/rising readings, failures, recovery,
   and accelerated multi-day scenarios. Verify clock/scenario reuse with a second
   minimal test client. Headless execution needs no native window dependencies.
4. **`feat/air-quality-display`**: shared current-value and chart rendering, a
   provisional monochrome layout, and reusable `pincushion-display` host preview
   and image export. Verify
   empty/flat history, spikes, stale readings, and chart gaps for missing samples.
5. **`feat/air-quality-persistence`**: project-owned versioned history format and host file adapter.
   Reuse generic fault-injection utilities without sharing domain-specific schemas.
   Verify restart recovery, truncated data, unsupported versions, and bounded
   retention. Defer flash implementation to hardware integration.
6. **`chore/pre-hardware-checks`**: complete scenario/rendering CI and document the
   repeatable demo. Add a firmware compile scaffold once the exact board is
   confirmed; keep it independent of normal host commands.

## Rust policy

Carry over Firehawk's Rust 2024 toolchain and workspace lint policy when adding
the Cargo workspace. Each crate uses `[lints] workspace = true`.

```toml
[workspace.lints.rust]
unsafe_code = "forbid"
warnings = "deny"

[workspace.lints.clippy]
all = { level = "deny", priority = -1 }
pedantic = { level = "deny", priority = -1 }
nursery = { level = "deny", priority = -1 }
missing_errors_doc = "allow"
dbg_macro = "deny"
expect_used = "deny"
indexing_slicing = "deny"
panic = "deny"
todo = "deny"
unimplemented = "deny"
unwrap_used = "deny"
```

`clippy.toml` permits `expect` in tests. A hardware crate needing narrowly scoped
unsafe code must explicitly override the inherited `forbid` to `deny` in that
crate before allowing an audited boundary. Application crates retain `forbid`.

Commit `Cargo.lock` when applications enter the workspace. Avoid a global embedded
build target and broad `--all-features` checks that combine incompatible hardware
or host backends. Add explicit feature/target checks for supported configurations.

## Validation as code arrives

Phase 2 implements the workspace, inherited lints, application core, and required
`check` CI job. The current validation commands are:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo clippy --workspace --all-targets --features air-quality-sim/window --locked -- -D warnings
cargo test --workspace --features air-quality-sim/window --locked
rustup target add thumbv8m.main-none-eabihf
cargo check -p air-quality-core --lib --target thumbv8m.main-none-eabihf --locked
```

Host checks currently cover every workspace member. As firmware packages arrive,
select supported host packages explicitly and add separate firmware target checks.
Shared crates and every project must retain explicit CI coverage.

Install the embedded target before running the cross-target check. The core must
compile without host-only features; a successful host test alone does not establish
`no_std` compatibility. Firmware builds get their own checks and target
configuration.

The workspace tests exercise daily scenarios, headless rendering and PNG export,
restart recovery, bounded retention and damaged snapshots. Run the [pre-hardware
demo](../README.md#pre-hardware-demo) to inspect the exported dashboards and
retain a two-session snapshot.

For a new project, add its core and simulator packages to the root workspace and
opt into workspace lints in each package. Workspace tests and Clippy pick up
the host packages. Add an explicit CI library check for each embedded core on its
supported bare-metal target, and list any supported optional backends in the
validation commands above.

## Phase 2 behaviour

`air-quality-core` requires no heap allocation, runtime, or host clock.
Measurements use nonzero integer CO₂ ppm, signed centidegrees Celsius, and bounded
humidity centipercent. Temperature rejects values below absolute zero and supports
−273.15°C through 327.67°C. These bounds do not describe a particular sensor's
accuracy or operating range. Temperature has an explicit unit type. Each reading field is independently valid, missing, or invalid; acquisition
faults remain separate. Fresh/stale status describes acquisition age, not field
validity. Unavailable fields do not fall back to older values.

A const-generic monitor retains the latest N observations in chronological order,
including gaps and faults. Capacity zero and duplicate/backwards event timestamps
are rejected. Insertion is O(N); storage is N optional sample slots plus fixed
metadata. A new missing/fault event replaces the current status while preserving
older history. A reading becomes stale exactly at the caller's supplied threshold.
The integer CO₂ mean includes only valid CO₂ fields, regardless of temperature or
humidity validity. It excludes gaps/faults and rounds down, without interpolation.

The sampling schedule starts at a supplied instant. Every acquisition attempt,
including failures, advances the next deadline from the supplied attempt completion
time to avoid catch-up bursts. Checked timestamp overflow leaves the schedule unchanged.
Time is session-relative; see Phase 5 for restart semantics.

## Phase 3 simulation

Run `cargo run --locked -p air-quality-sim -- 3` for three virtual days.
The runner checks the core schedule every simulated minute and retains 288
five-minute observations. These are scenario settings, independent of hardware.

To reuse the framework, add a host package under `projects/<name>/sim` to the
workspace and inherit `pincushion-sim` from workspace dependencies. Pass a step,
exclusive end time, initial input and strictly ordered changes to `scenario`.
Feed each timestamp and active input into the project core. Model faults as
project inputs. The [button example](../crates/pincushion-sim/tests/button_led.rs)
shows how to use the same runner without air-quality types. Workspace tests
and Clippy cover new host members automatically.

## Phase 4 display

The shared renderer draws the latest values and a rolling 24-hour CO₂ chart.
The vertical scale starts at 400–1,000 ppm and expands to include all visible
values. Missing or invalid CO₂, acquisition faults and intervals longer than the
stale threshold break the trace. The header reports acquisition freshness.
Fields show `--` when missing and `ERR` when invalid.

The host allocates one grayscale byte per pixel (120,000 bytes at 400 × 300).
Firmware can supply a `BinaryColor` or four-level `Gray2` drawing target.
The simulator defaults to monochrome. Add `--gray` for four levels. Actual
panel support and refresh modes still need hardware verification. Run
`cargo run --locked -p air-quality-sim -- --png` for a headless image or
replace `--png` with `--preview` to open it in the desktop viewer. Enable
the optional window backend with
`cargo run --locked -p air-quality-sim --features window -- --live` for
interactive playback of the same deterministic daily scenario.

## Phase 5 persistence

Each sampled boot/run receives an increasing nonzero 32-bit session ID.
Elapsed seconds restart at zero; downtime is unknown and never interpolated.
Boots without saved observations do not consume an ID. IDs cannot wrap.
The host retains 1,152 observations across all sessions (four days at the
five-minute interval), evicting the oldest observation first. The display
shows up to 288 observations from one session; archived charts end at that
session's last retained sample. N cycles through older sessions and L returns
to live; sampling continues. A fully evicted selection returns to live.
Physical short/long button presses are deferred to hardware integration.

The allocation-free archive requires `N * size_of::<StoredSample>()` bytes
plus ring metadata; the renderer additionally uses its existing monitor.
Capacity and write budgets on hardware remain provisional.

Version 1 snapshots use little-endian integers: a nine-byte header (PAQH,
version byte, u32 record count), followed by 26-byte records. Each record
contains u32 session ID, u64 elapsed seconds, one observation tag, three
three-byte measurement fields (state byte and two-byte value), and CRC-32
over those 22 payload bytes. Observation tags 0–3 mean missing, reading,
communication fault and invalid-data fault, respectively. Field states 0–2
mean missing, valid and invalid. Unused bytes are zero; temperature is signed
and other values are unsigned in their existing units. Maximum host snapshot
size is 29,961 bytes.
The loader rejects bad checksums, invalid measurements/order, truncation,
trailing data, unsupported versions and counts above its configured capacity.

Storage is opt-in via `--store PATH`. The headless runner saves the completed
batch, and live playback saves each sample; the host writes a sibling temporary
file, syncs it and replaces the previous snapshot. One writer per path is
required. This is not a flash format or power-loss durability guarantee.
Invalid/unreadable existing files stop startup without overwriting them.
Live save failures are shown in the title; sampling continues and retries
on the next observation. Hardware flash, RTC and USB export remain deferred.

## Completion criteria

One documented command runs a repeatable simulated day, renders current readings
and charts, survives sensor failures, and restores saved history after restart.
Checks cover bounded retention, time gaps, missing data, and damaged persistence.
The same shared core passes the embedded-target check. No hardware is needed for
this milestone; physical validation remains a separate stage.

The reusable simulation crate also runs the second minimal test client without
air-quality dependencies. Headless display utilities accept project-independent
framebuffers. A future project can reuse the clock, scenario runner, fault
utilities, and preview/export backend without copying the first project’s runner
internals. Document how to add a project and include it in the validation matrix.
