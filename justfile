# frame — run inside the devenv shell (`devenv shell`, or direnv): it provides
# the fleet toolchain, the GUI libraries and the Vulkan loader the renders need.

default:
    @just --list

# Every crate and target, the configuration CI checks.
check:
    cargo check --workspace --all-targets

# The workspace's tests.
test:
    cargo test --workspace

fmt:
    cargo fmt --all

# The theme runtime on a DAW's job (crates/frame/benches/pack): the table in
# docs/perf/baseline.md, and its allocation bounds (`just bench --check`).
bench *ARGS:
    cargo run --release --example theme_bench -- {{ARGS}}

# Studio's theme packs (FTS, and the Ableton and Pro Tools packs at Studio's
# pins) load and draw on this commit. FRAME_COMPAT_OUT=<dir> also writes each
# page's recording digest, to compare two commits.
compat STUDIO:
    scripts/compat.sh {{STUDIO}}

# `frame` (core) depends on no architect, vox, Dioxus or figcraft crate.
boundary:
    scripts/check-core-boundary.sh

# The README's consumer snippet (examples/consumer), built against this commit.
consumer:
    scripts/check-consumer.sh

# The plugin faces (examples/plugin-faces), generated, not kept in git.
#   just faces            # all of them
#   just faces comp_fet   # one set
faces *ONLY:
    cargo run -q --release -p plugin-faces -- examples/plugin-faces/generated {{ if ONLY != "" { "--only " + ONLY } else { "" } }}

# The face library: every plugin face rendered with the GPU effects stage
# to OUT/<set>/<face>.webp, indexed by kind in OUT/index.json. Run
# `just faces` first; needs ImageMagick.
#   just faces-gallery /tmp/gallery --only saturate
faces-gallery OUT *ARGS:
    cargo build --release -p frame-cli --features anyrender --bin render_surface
    python3 scripts/face_gallery.py {{OUT}} {{ARGS}}

# This checkout against another commit, worked at random: same answers, same
# pictures. For changes that should only be faster.
against COMMIT *ARGS:
    scripts/check-against.sh {{COMMIT}} {{ARGS}}

# Figma parity: import → render → pixel + SVG diff against Figma's own
# output (crates/frame/render/tests/parity, xtask/scripts).
parity *ARGS="--all":
    cargo xtask parity_test {{ARGS}}

# Replay Studio commits that touched Frame after the cut (until Studio
# depends on Frame by tag). See scripts/frame-catch-up.sh.
catch-up STUDIO *ARGS:
    scripts/frame-catch-up.sh {{STUDIO}} {{ARGS}}
