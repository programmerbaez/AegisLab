#!/usr/bin/env bash
set -Eeuo pipefail
cd "$(dirname "$0")"
started=$SECONDS
host_arch=$(uname -m)
os=$(uname -s)
target=${1:-intel}
[[ $# -le 1 && "$target" =~ ^(intel|arm64|all)$ ]] || { echo "Usage: $0 [intel|arm64|all]" >&2; exit 2; }
version=$(node -p "JSON.parse(require('node:fs').readFileSync('package.json','utf8')).version")
log() { printf '[%s] %s\n' "$(date '+%Y-%m-%d %H:%M:%S %Z')" "$*"; }
active=intel
macos_version=unknown
fail() { rc=$?; log "ERROR status=$rc line=${BASH_LINENO[0]:-?} os=$os macOS=$macos_version target=$active expected_artifacts=release/macos/$active elapsed=${SECONDS-started}s"; exit "$rc"; }
trap fail ERR
[[ "$os" != Darwin ]] || macos_version=$(sw_vers -productVersion)
[[ "$os" == Darwin ]] || { log "ERROR macOS app/DMG/zip require a macOS host; current host=$os"; exit 2; }
command -v xcrun >/dev/null; command -v ditto >/dev/null; command -v shasum >/dev/null
xcode_version=$(xcodebuild -version | tr '\n' ' ')
macos_sdk=$(xcrun --sdk macosx --show-sdk-version)
log "AegisLab $version build start os=$os macOS=$macos_version host_arch=$host_arch requested=$target node=$(node --version) npm=$(npm --version) rustc=$(rustc --version) cargo=$(cargo --version) xcode='$xcode_version' sdk=$macos_sdk"
export MACOSX_DEPLOYMENT_TARGET=12.0
targets=()
case "$target" in
  intel) targets=(x86_64-apple-darwin) ;;
  arm64) targets=(aarch64-apple-darwin) ;;
  all) targets=(x86_64-apple-darwin aarch64-apple-darwin) ;;
esac
npm run typecheck
cargo test --locked -p aegis-core
for rust_target in "${targets[@]}"; do
  active=intel
  [[ "$rust_target" != aarch64-apple-darwin ]] || active=arm64
  if [[ "$host_arch" != arm64 && "$rust_target" == aarch64-apple-darwin ]]; then
    rustup target list --installed | grep -Fxq "$rust_target" || { log "ERROR $rust_target not installed; install with rustup target add $rust_target and ensure Apple SDK supports cross-compilation"; exit 2; }
  fi
  out="release/macos/$active"
  mkdir -p "$out"
  licenses="release/licenses"
  mkdir -p "$licenses"
  log "Stage 1/4 target=$rust_target building; success is not assumed"
  npm run tauri -- build --target "$rust_target" --bundles app
  source_app="target/$rust_target/release/bundle/macos/AegisLab.app"
  [[ -d "$source_app" ]] || { log "ERROR missing $source_app"; exit 1; }
  log "Stage 2/4 staging app at $out"
  staged_app="$out/AegisLab.app"
  if [[ -e "$staged_app" || -L "$staged_app" ]]; then
    [[ -d "$staged_app" && ! -L "$staged_app" && "$(dirname "$staged_app")" == "$out" ]] || { log "ERROR refusing unsafe existing app path $staged_app"; exit 2; }
    rm -rf -- "$staged_app"
  fi
  ditto "$source_app" "$out/AegisLab.app"
  notice="$licenses/THIRD-PARTY-NOTICES-macos-$active.txt"
  node scripts/collect-licenses.mjs --out "$notice"
  cp "$notice" "$out/THIRD-PARTY-NOTICES.txt"
  log "Stage 3/4 creating distributions with app and license notice"
  zip="$out/AegisLab-$version-macos-$active.zip"
  dmg="$out/AegisLab-$version-macos-$active.dmg"
  for artifact in "$zip" "$dmg"; do
    if [[ -e "$artifact" || -L "$artifact" ]]; then
      [[ -f "$artifact" && ! -L "$artifact" && "$(dirname "$artifact")" == "$out" ]] || { log "ERROR refusing unsafe generated artifact path $artifact"; exit 2; }
      rm -f -- "$artifact"
    fi
  done
  package_dir="$out/AegisLab-$version-macos-$active"
  if [[ -e "$package_dir" || -L "$package_dir" ]]; then
    [[ -d "$package_dir" && ! -L "$package_dir" && "$(dirname "$package_dir")" == "$out" ]] || { log "ERROR refusing unsafe packaging path $package_dir"; exit 2; }
    rm -rf -- "$package_dir"
  fi
  mkdir "$package_dir"
  ditto "$out/AegisLab.app" "$package_dir/AegisLab.app"
  cp "$out/THIRD-PARTY-NOTICES.txt" "$package_dir/THIRD-PARTY-NOTICES.txt"
  ditto -c -k --sequesterRsrc --keepParent "$package_dir" "$zip"
  hdiutil create -volname AegisLab -srcfolder "$package_dir" -format UDZO "$dmg"
  rm -rf -- "$package_dir"
  log "Stage 4/4 writing/verifying checksums"
  node scripts/verify-artifacts.mjs --write "$out"
  node scripts/verify-artifacts.mjs --verify "$out"
  ls -ldh "$out"/*
  log "SUCCESS status=0 os=$os macOS=$macos_version target=$active elapsed=${SECONDS-started}s artifact_paths=$out $licenses"
done
