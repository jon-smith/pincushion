#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
manifest="$PWD/Cargo.toml"
toolchain=$(rustup show active-toolchain | cut -d ' ' -f 1)
mkdir -p simulator-output
demo_dir=$(mktemp -d simulator-output/demo.XXXXXX)

(
    cd "$demo_dir"
    rustup run "$toolchain" cargo run --manifest-path "$manifest" --locked -p air-quality-sim -- 1 --png --store history.bin
    rustup run "$toolchain" cargo run --manifest-path "$manifest" --locked -p air-quality-sim -- 1 --png --gray --store history.bin
)

printf 'History saved to %s/history.bin\nDashboards saved in %s/simulator-output/\n' "$demo_dir" "$demo_dir"
