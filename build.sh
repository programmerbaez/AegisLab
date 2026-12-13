#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
start=$SECONDS
trap 'echo "Compilación interrumpida (código $?). Revisa el error anterior." >&2' ERR
printf '\nAegisLab 0.1.0 | %s | %s\n' "$(date)" "$(uname -m)"
[[ "$(uname -s)" == Darwin ]] || { echo 'Este script empaqueta macOS; para Windows usa build.ps1.'; exit 1; }
export MACOSX_DEPLOYMENT_TARGET=12.0
printf '[10%%] Verificando entorno y dependencias\n'
bash scripts/bootstrap.sh
printf '[35%%] Verificando tipos y núcleo\n'
npm run typecheck
cargo test --locked -p aegis-core
printf '[60%%] Compilando y empaquetando\n'
npm run tauri -- build --bundles app
arch=$(uname -m)
mkdir -p "release/macos/$arch"
app=target/release/bundle/macos/AegisLab.app
[[ -d "$app" ]] || { echo "No se encontró $app"; exit 1; }
ditto "$app" "release/macos/$arch/AegisLab.app"
printf '[100%%] Aplicación: release/macos/%s/AegisLab.app | %ss\n' "$arch" "$((SECONDS-start))"
