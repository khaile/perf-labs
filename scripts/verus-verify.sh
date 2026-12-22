#!/usr/bin/env bash
# Verify Lab 12's kernels with Verus.
#
# Verus is an external, optional tool: nothing in `cargo test` or in
# Labs 01-11 depends on it. This script downloads the pinned Verus
# binary release (prebuilt for Linux/macOS/Windows on the common
# architectures), makes sure rustup has the Rust toolchain that the
# release was built against, and checks
# labs/lab12-verus-verification/verus/kernels.rs.
#
# Environment knobs:
#   VERUS_VERSION       release to use (default: pinned below)
#   VERUS_HOME          existing unzipped Verus directory to reuse
#                       (must contain verus/ and version.json)
#   VERUS_NO_INSTALL=1  never run rustup; fail if the toolchain is missing
#   VERUS_CACHE         download cache (default: ~/.cache/perfbook-verus)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"

VERUS_VERSION="${VERUS_VERSION:-0.2026.12.20.7c69201}"

case "$(uname -s)-$(uname -m)" in
    Darwin-arm64)  ASSET=arm64-macos ;;
    Darwin-x86_64) ASSET=x86-macos ;;
    Linux-x86_64)  ASSET=x86-linux ;;
    Linux-aarch64|Linux-arm64) ASSET=arm64-linux ;;
    *)
        echo "error: no prebuilt Verus release for $(uname -s) $(uname -m)" >&2
        echo "build Verus from source (vargo) or run this on a supported host." >&2
        exit 2
        ;;
esac

CACHE="${VERUS_CACHE:-$HOME/.cache/perfbook-verus}"
VERUS_DIR="${VERUS_HOME:-$CACHE/$VERUS_VERSION/verus-$ASSET}"

# --- fetch the pinned release -----------------------------------------
if [ ! -x "$VERUS_DIR/verus" ]; then
    ZIP="$CACHE/$VERUS_VERSION/verus-$VERUS_VERSION-$ASSET.zip"
    if [ ! -f "$ZIP" ]; then
        mkdir -p "$(dirname "$ZIP")"
        URL="https://github.com/verus-lang/verus/releases/download/release/$VERUS_VERSION/verus-$VERUS_VERSION-$ASSET.zip"
        echo "downloading $URL" >&2
        curl -fL --retry 3 -o "$ZIP.part" "$URL"
        mv "$ZIP.part" "$ZIP"
    fi
    unzip -q -o "$ZIP" -d "$CACHE/$VERUS_VERSION"
fi
if [ ! -x "$VERUS_DIR/verus" ]; then
    echo "error: no verus binary at $VERUS_DIR/verus" >&2
    exit 2
fi

# --- macOS: clear the Gatekeeper quarantine on the binaries ------------
# (upstream ships macos_allow_gatekeeper.sh for exactly this; doing it
# quietly here keeps the output about verification, not xattr noise.)
if [ "$(uname -s)" = Darwin ]; then
    for f in "$VERUS_DIR"/verus "$VERUS_DIR"/rust_verify "$VERUS_DIR"/z3 \
             "$VERUS_DIR"/*.dylib "$VERUS_DIR"/*.rlib; do
        [ -e "$f" ] || continue
        if xattr "$f" 2>/dev/null | grep -Fxq com.apple.quarantine; then
            xattr -d com.apple.quarantine "$f"
        fi
    done
fi

# --- the Rust toolchain the release was built against ------------------
# version.json records it (e.g. "1.100.1-aarch64-apple-darwin (...)").
TOOLCHAIN="$(sed -n 's/.*"toolchain": "\([^ "]*\).*/\1/p' "$VERUS_DIR/version.json")"
if [ -z "$TOOLCHAIN" ]; then
    echo "error: could not read the toolchain from $VERUS_DIR/version.json" >&2
    exit 2
fi
if ! rustup run "$TOOLCHAIN" rustc --version >/dev/null 2>&1; then
    if [ "${VERUS_NO_INSTALL:-0}" = "1" ]; then
        echo "error: rust toolchain $TOOLCHAIN not installed (VERUS_NO_INSTALL=1)" >&2
        exit 2
    fi
    command -v rustup >/dev/null || { echo "error: rustup not found" >&2; exit 2; }
    rustup toolchain install "$TOOLCHAIN" --profile minimal
fi
export RUSTUP_TOOLCHAIN="$TOOLCHAIN"

# --- verify ------------------------------------------------------------
KERNELS="$ROOT/labs/lab12-verus-verification/verus/kernels.rs"
set +e
"$VERUS_DIR/verus" --crate-type=lib "$KERNELS"
code=$?
set -e
case $code in
    0) echo "verus: verified (exit 0)" ;;
    *) echo "verus: VERIFICATION FAILED (exit $code)" >&2 ;;
esac
exit $code
