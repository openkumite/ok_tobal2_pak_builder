#!/bin/sh
# Every check of this project.
set -e
cd "$(dirname "$0")"
cargo fmt --check -p ok_tobal2_pak_builder -p tobal2_pak
sh build_logic.sh
cargo clippy --workspace --all-targets --release -- -D warnings
cargo test --workspace --release
