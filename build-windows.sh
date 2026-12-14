#!/usr/bin/env bash
set -Eeuo pipefail
cd "$(dirname "$0")"
echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] Windows build request os=$(uname -s) arch=$(uname -m)"
if [[ "$(uname -s)" == Darwin || "$(uname -s)" == Linux ]]; then
  echo "ERROR: Windows cross-build deliberately unsupported, even if cargo-xwin/LLVM/NSIS tools exist: Tauri/NSIS integration is not validated here. Native NSIS/MSI builds use build.ps1. MSI is native-Windows only." >&2
  exit 2
fi
echo "ERROR: Windows cross-build unavailable: requires cargo-xwin, LLVM resource compiler (llvm-rc), and NSIS makensis; no automatic global installs. Native NSIS/MSI builds use build.ps1. MSI is native-Windows only." >&2
exit 2
