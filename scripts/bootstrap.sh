#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
for cmd in cargo rustc node npm; do command -v "$cmd" >/dev/null || { echo "Falta $cmd. Consulta docs/BUILD.md" >&2; exit 1; }; done
rustc --version; cargo --version; node --version; npm --version
if [[ "$(uname -s)" == Darwin ]]; then xcode-select -p; xcrun --sdk macosx --show-sdk-version; export MACOSX_DEPLOYMENT_TARGET=12.0; fi
if [[ -f package-lock.json ]]; then npm ci; else npm install; fi
if [[ ! -f Cargo.lock ]]; then cargo generate-lockfile; fi
