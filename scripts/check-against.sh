#!/usr/bin/env bash
# Work the same faces at random on this checkout and on another commit: the
# answers and the pictures are the same (crates/frame/tests/random/against.rs).
# For a change that should alter nothing but how fast it goes. Needs the other
# commit in this clone, and builds a second Frame, so it is not in `just test`.
#   scripts/check-against.sh <commit>          # SEEDS=1..2000 for more
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
rev=$(git -C "$root" rev-parse --verify "${1:?which commit}^{commit}")
shift
work="$root/target/against"
rm -rf "$work" && mkdir -p "$work/old" "$work/both/src"
git -C "$root" archive "$rev" crates/frame Cargo.toml | tar -x -C "$work/old"
# Only `frame` of it: its workspace's other members were not taken along. And
# under a version of its own: a lock file tells two paths apart by nothing else.
python3 - "$work/old/Cargo.toml" <<'PY'
import re, sys
path = sys.argv[1]
text = open(path).read()
for key in ("members", "default-members"):
    text = re.sub(rf"(?m)^{key} = \[.*?\]", f'{key} = ["crates/frame"]', text, count=1, flags=re.S)
open(path, "w").write(text)
PY
sed -i -E '0,/^version(\.workspace)? *= .*/s//version = "0.0.0-old"/' "$work/old/crates/frame/Cargo.toml"
tests="$root/crates/frame/tests"
cp "$tests/random/against.rs" "$work/both/src/lib.rs"
cp "$tests/random/mod.rs" "$work/both/src/random.rs"
cp "$tests/interactions/common.rs" "$work/both/src/common.rs"
cp "$tests/support/big_face.rs" "$work/both/src/big_face.rs"
features='features = ["design", "io", "render", "runtime"]'
{
  cat <<TOML
[package]
name = "against"
version = "0.0.0"
edition = "2024"
publish = false

[dependencies]
frame = { path = "$root/crates/frame", $features }
frame_old = { package = "frame", path = "$work/old/crates/frame", $features }
serde_json = "1"
uuid = "1"

[workspace]

[profile.dev]
debug = "line-tables-only"

[profile.dev.package."*"]
opt-level = 2

TOML
  sed -n '/^\[patch\.crates-io\]/,/^$/p' "$root/Cargo.toml"
} > "$work/both/Cargo.toml"
cp "$root/Cargo.lock" "$work/both/Cargo.lock"
cargo test --manifest-path "$work/both/Cargo.toml" --target-dir "${CARGO_TARGET_DIR:-$root/target}" "$@"
