#!/usr/bin/env bash
# Existing theme packs load unchanged (crates/frame/tests/theme_features/compat.rs):
# Studio's FTS pack from a Studio checkout, and the packs Studio's
# scripts/themes.sh fetches at its pins, layered over it as Studio does.
#   scripts/compat.sh ../studio            # check
#   FRAME_COMPAT_OUT=/tmp/a scripts/compat.sh ../studio   # also write each page's digest
set -euo pipefail
studio="${1:?a Studio checkout}"
packs="$(pwd)/target/compat-packs"
bash "$studio/scripts/themes.sh" "$packs" >/dev/null
export FRAME_COMPAT_PACKS="$studio/features/ui/themes/fts/themes/console:$packs/ableton:$packs/protools"
cargo test -p frame --features theme --test theme_features compat -- --nocapture
