#!/bin/sh
set -eu
[ $# -eq 2 ] || { echo "usage: scripts/package.sh TARGET OUT_DIR" >&2; exit 1; }
target=$1
repo=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$2"
out=$(cd "$2" && pwd)
cd "$repo"
CARGO_PROFILE_RELEASE_STRIP=true cargo build --locked --release --target "$target"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml)
name="heads-up-$version-$target"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/$name"
cp "target/$target/release/heads-up" "$work/$name/"
cp -R adapters docs README.md LICENSE "$work/$name/"
mkdir "$work/$name/scripts"
cp scripts/install.sh scripts/common.sh "$work/$name/scripts/"
cargo metadata --locked --format-version 1 --filter-platform "$target" > "$work/metadata.json"
python3 - "$work/metadata.json" "$work/$name/licenses" <<'PY'
import json, os, shutil, sys

metadata, out = sys.argv[1:]
with open(metadata) as f:
    packages = json.load(f)["packages"]
for package in packages:
    if package["source"] is None:
        continue
    folder = os.path.dirname(package["manifest_path"])
    wanted = os.path.join(out, f"{package['name']}-{package['version']}")
    os.makedirs(wanted)
    with open(os.path.join(wanted, "LICENSE-ID"), "w") as f:
        f.write(f"{package['license']}\n")
    for name in os.listdir(folder):
        if name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")) and os.path.isfile(os.path.join(folder, name)):
            shutil.copy(os.path.join(folder, name), wanted)
PY
tar -C "$work" -czf "$out/$name.tar.gz" "$name"
(cd "$out" && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "$out/$name.tar.gz"
