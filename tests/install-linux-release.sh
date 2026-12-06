#!/usr/bin/env bash
set -euo pipefail

if [[ "$(uname -s)" != Linux || "$(uname -m)" != x86_64 ]]; then
    echo "This smoke test requires Linux x86_64." >&2
    exit 2
fi

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
release_version="${1:-latest}"
tmp_dir="$(mktemp -d "${TMPDIR:-/tmp}/ani-es-rs-release-smoke.XXXXXX")"
trap 'rm -rf -- "$tmp_dir"' EXIT
trap 'exit 1' HUP INT TERM

install_dir="$tmp_dir/bin"
mkdir -p "$install_dir"

HOME="$tmp_dir/home" NO_COLOR=1 bash "$repo_root/install.sh" \
    --version "$release_version" \
    --install-dir "$install_dir"

PATH="$install_dir:$PATH"
export PATH
installed_command="$(command -v ani-es-rs)"
if [[ "$installed_command" != "$install_dir/ani-es-rs" ]]; then
    echo "FAIL: ani-es-rs resolved to '$installed_command', expected '$install_dir/ani-es-rs'." >&2
    exit 1
fi

version_output="$(ani-es-rs --version)"
HOME="$tmp_dir/home" NO_COLOR=1 bash "$repo_root/install.sh" \
    --uninstall \
    --install-dir "$install_dir"
if [[ -e "$install_dir/ani-es-rs" ]]; then
    echo "FAIL: uninstall left the executable." >&2
    exit 1
fi

printf 'PASS: %s\n' "$version_output"
