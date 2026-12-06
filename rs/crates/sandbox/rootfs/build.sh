#!/usr/bin/env bash
# Export the image into a new directory. Drop device nodes: runsc supplies the guest devices.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
dest=${1:?usage: build.sh NEW_ROOTFS_DIRECTORY}
image=loamz-agents-sandbox-rootfs
docker build --quiet -t "$image" "$here" >/dev/null
mkdir -- "$dest"
id=$(docker create "$image")
trap 'docker rm "$id" >/dev/null' EXIT
docker export "$id" | tar -xC "$dest" --exclude='dev/*' --no-same-owner
test -x "$dest/usr/local/bin/python3"
echo "Python root filesystem ready in $dest"
