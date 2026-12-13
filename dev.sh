#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
bash scripts/bootstrap.sh
if [[ "$(uname -s)" == Darwin ]]; then export MACOSX_DEPLOYMENT_TARGET=12.0; fi
npm run tauri -- dev
