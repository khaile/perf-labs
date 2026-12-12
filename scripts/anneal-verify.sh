#!/usr/bin/env bash
# Verify Lab 11's scalar kernels with Google Anneal (components mode).
#
# Anneal is alpha software and its typed MIR capture requires a Linux
# host ("typed MIR capture requires Linux to authenticate the loaded
# rustc driver"). This script works on Linux (including CI and Linux
# containers). On macOS it explains the limitation and exits 2 without
# pretending anything was verified. See
# labs/lab11-anneal-verification/README.md for the full story.
#
# Components mode (the same pieces Anneal's own e2e tests assemble):
#   * cargo-anneal CLI + anneal-rustc-capture, built from google/anneal
#     at $ANNEAL_REV with the pinned nightly-2026-05-31 toolchain
#   * Lean v4.35.0 via elan (the version pinned in anneal's
#     trusted/lean/lean-toolchain)
#   * the pinned nightly sysroot (x86_64-unknown-linux-gnu target)
#
# Environment knobs:
#   ANNEAL_REV                  anneal commit to build (default: pinned)
#   ANNEAL_SRC                  existing anneal checkout to reuse
#   ANNEAL_NO_INSTALL=1         skip rustup/elan installs (CI pre-provisions)
#   ANNEAL_ALLOW_UNSANDBOXED=1  pass --allow-unsandboxed-elaboration
#                               (needed in containers without bwrap;
#                               receipts are then TAINTED – see README)
#   ANNEAL_ARTIFACTS            artifact dir (must not already exist)
#   ANNEAL_RECEIPT              receipt JSON path
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# elan/rustup shims live here; non-interactive CI shells often lack them on PATH.
export PATH="$HOME/.elan/bin:$HOME/.cargo/bin:$PATH"
ANNEAL_REV="${ANNEAL_REV:-48eb5a8d1339f1aa21564011583327b66639f601}"
NIGHTLY="${ANNEAL_NIGHTLY:-nightly-2026-05-31}"
LEAN_VERSION="${ANNEAL_LEAN:-v4.35.0}"
REQUEST="$ROOT/labs/lab11-anneal-verification/anneal/request.json"

if [ "$(uname -s)" != "Linux" ]; then
    echo "error: Anneal capture requires a Linux host (typed MIR capture" >&2
    echo "authenticates the loaded rustc driver on Linux only)." >&2
    echo "Run this on Linux, in CI, or in a Linux container. See" >&2
    echo "labs/lab11-anneal-verification/README.md." >&2
    exit 2
fi

# --- anneal sources ---------------------------------------------------
ANNEAL_SRC="${ANNEAL_SRC:-$HOME/.cache/perfbook-anneal/$ANNEAL_REV}"
if [ ! -d "$ANNEAL_SRC/.git" ]; then
    mkdir -p "$(dirname "$ANNEAL_SRC")"
    git clone --filter=blob:none https://github.com/google/anneal "$ANNEAL_SRC"
    git -C "$ANNEAL_SRC" checkout "$ANNEAL_REV"
fi

# --- pinned toolchains -------------------------------------------------
if [ "${ANNEAL_NO_INSTALL:-0}" != "1" ]; then
    command -v rustup >/dev/null || { echo "error: rustup not found" >&2; exit 2; }
    rustup toolchain install "$NIGHTLY" --profile minimal \
        --target x86_64-unknown-linux-gnu
    # llvm-tools-preview: capture links libLLVM-*-rust-… from it.
    rustup component add rustc-dev llvm-tools-preview --toolchain "$NIGHTLY"
    if command -v elan >/dev/null; then
        elan toolchain install "leanprover/lean4:$LEAN_VERSION"
    fi
fi

SYSROOT="$(rustup run "$NIGHTLY" rustc --print sysroot)"
# elan installs toolchains lazily and names directories differently per
# OS, so resolve the real lean binary instead of guessing a path.
LEAN_BIN=""
for cand in "$HOME"/.elan/toolchains/*"$LEAN_VERSION"*/bin/lean; do
    if [ -x "$cand" ]; then LEAN_BIN="$cand"; break; fi
done
if [ -z "$LEAN_BIN" ] && command -v elan >/dev/null; then
    # elan installs lazily; materialize the toolchain, then re-glob for the
    # real binary (the elan proxy at ~/.elan/bin/lean fails Anneal's
    # binary-hash audit, so `elan run … which lean` is only a last resort).
    elan toolchain install "leanprover/lean4:$LEAN_VERSION"
    for cand in "$HOME"/.elan/toolchains/*"$LEAN_VERSION"*/bin/lean; do
        if [ -x "$cand" ]; then LEAN_BIN="$cand"; break; fi
    done
fi
if [ -z "$LEAN_BIN" ] && command -v elan >/dev/null; then
    LEAN_BIN="$(elan run "leanprover/lean4:$LEAN_VERSION" which lean)"
fi
if [ -z "$LEAN_BIN" ] || [ ! -x "$LEAN_BIN" ]; then
    echo "error: could not locate lean $LEAN_VERSION via elan" >&2
    exit 2
fi

# --- build cargo-anneal + capture with the pinned nightly --------------
cargo +"$NIGHTLY" build --locked --manifest-path "$ANNEAL_SRC/Cargo.toml" \
    -p cargo-anneal -p anneal-rustc-capture
CLI="$ANNEAL_SRC/target/debug/cargo-anneal"
CAPTURE="$ANNEAL_SRC/target/debug/anneal-rustc-capture"

# --- verify -------------------------------------------------------------
ARTIFACTS="${ANNEAL_ARTIFACTS:-$ROOT/target/anneal-artifacts/lab11}"
if [ -e "$ARTIFACTS" ]; then
    ARTIFACTS="$ARTIFACTS-$(date +%s)"
fi
RECEIPT="${ANNEAL_RECEIPT:-$ROOT/target/anneal-receipts/lab11-receipt.json}"
mkdir -p "$(dirname "$RECEIPT")" "$(dirname "$ARTIFACTS")"

EXTRA=()
if [ "${ANNEAL_ALLOW_UNSANDBOXED:-0}" = "1" ]; then
    EXTRA+=(--allow-unsandboxed-elaboration)
    echo "note: --allow-unsandboxed-elaboration set; receipt will be TAINTED" >&2
fi

set +e
"$CLI" verify \
    --request "$REQUEST" \
    --capture "$CAPTURE" \
    --lean "$LEAN_BIN" \
    --sysroot "$SYSROOT" \
    "${EXTRA[@]}" \
    --artifacts "$ARTIFACTS" \
    --receipt-out "$RECEIPT"
code=$?
set -e
case $code in
    0) echo "anneal: verified (exit 0). Receipt: $RECEIPT" ;;
    1) echo "anneal: VERIFICATION FAILED (exit 1). Receipt: $RECEIPT" >&2 ;;
    2) echo "anneal: operational/argument error (exit 2). Receipt: $RECEIPT" >&2 ;;
    3) echo "anneal: fast-check only, no kernel replay (exit 3)" >&2 ;;
    *) echo "anneal: unexpected exit $code" >&2 ;;
esac
exit $code
