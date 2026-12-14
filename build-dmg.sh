#!/usr/bin/env bash
set -Eeuo pipefail
cd "$(dirname "$0")"
[[ $# -ge 1 && $# -le 2 ]] || { echo "Usage: $0 path/to/AegisLab.app [output.dmg]" >&2; exit 2; }
app=$(cd "$(dirname "$1")" && pwd -P)/$(basename "$1")
[[ -d "$app" && "$app" == *.app ]] || { echo "A real .app bundle is required: $app" >&2; exit 2; }
out=${2:-"$(dirname "$app)/$(basename "$app" .app).dmg"}
[[ "$(uname -s)" == Darwin ]] || { echo "DMG creation requires macOS." >&2; exit 2; }
outdir=$(cd "$(dirname "$out")" && pwd -P)
out="$outdir/$(basename "$out")"
[[ "$out" == *.dmg ]] || { echo "Output must end in .dmg" >&2; exit 2; }
[[ "$out" != "$app"* ]] || { echo "Unsafe output path inside app bundle." >&2; exit 2; }
arch_dir=$(basename "$outdir")
platform_dir=$(basename "$(dirname "$outdir")")
[[ "$platform_dir" == macos && "$arch_dir" =~ ^(intel|arm64)$ ]] || {
  echo "Output must be under release/macos/intel or release/macos/arm64 to use central checksums." >&2
  exit 2
}
started=$SECONDS
stage_dir=
cleanup() { [[ -z "$stage_dir" || ! -d "$stage_dir" ]] || rm -rf -- "$stage_dir"; }
trap cleanup EXIT
trap 'rc=$?; echo "ERROR status=$rc elapsed=$((SECONDS-started))s final=$out" >&2' ERR
echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] DMG start os=$(uname -s) arch=$(uname -m) macOS=$(sw_vers -productVersion)"
command -v hdiutil >/dev/null
if [[ -e "$out" || -L "$out" ]]; then echo "Refusing to overwrite existing output (remove it explicitly first): $out" >&2; exit 2; fi
stage_dir=$(mktemp -d "$outdir/.aegislab-dmg.XXXXXX")
ditto "$app" "$stage_dir/AegisLab.app"
notice="release/licenses/THIRD-PARTY-NOTICES-macos-$arch_dir.txt"
if [[ -f "$notice" && ! -L "$notice" ]]; then
  cp "$notice" "$stage_dir/THIRD-PARTY-NOTICES.txt"
elif [[ -f "$outdir/THIRD-PARTY-NOTICES.txt" && ! -L "$outdir/THIRD-PARTY-NOTICES.txt" ]]; then
  cp "$outdir/THIRD-PARTY-NOTICES.txt" "$stage_dir/THIRD-PARTY-NOTICES.txt"
else
  echo "No license notice found; creating DMG with app only." >&2
fi
hdiutil create -volname AegisLab -srcfolder "$stage_dir" -format UDZO "$out"
cleanup
stage_dir=
node scripts/verify-artifacts.mjs --write "$outdir"
node scripts/verify-artifacts.mjs --verify "$outdir"
ls -lh "$out"
echo "SUCCESS elapsed=$((SECONDS-started))s final=$out"
