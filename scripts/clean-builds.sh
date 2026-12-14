#!/usr/bin/env bash
set -Eeuo pipefail
cd "$(dirname "$0")/.."
[[ "${1:-}" == "--confirm" && $# -eq 1 ]] || {
  echo "Usage: $0 --confirm (removes only target/ and release/ under repository)" >&2
  exit 2
}
root=$(pwd -P)
for target in "$root/target" "$root/release"; do
  [[ "$target" == "$root/"* && "$(dirname "$target")" == "$root" ]] || { echo "Unsafe cleanup path: $target" >&2; exit 2; }
done
echo "[$(date '+%Y-%m-%d %H:%M:%S %Z')] Cleanup os=$(uname -s) arch=$(uname -m)"
for target in "$root/target" "$root/release"; do
  if [[ -e "$target" ]]; then printf 'Would remove %s\n' "$target"; else printf 'Absent %s\n' "$target"; fi
done
if [[ "${AEGISLAB_CLEAN_CONFIRM:-}" != "$root" ]]; then
  echo "Review paths; set AEGISLAB_CLEAN_CONFIRM to the exact repository path to proceed." >&2
  exit 2
fi
for target in "$root/target" "$root/release"; do
  [[ ! -e "$target" ]] || rm -rf -- "$target"
done
echo "Cleanup complete: $root/target and $root/release"
