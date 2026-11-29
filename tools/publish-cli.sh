#!/usr/bin/env bash
# Publishes the terminal app to https://cli.voxelport.in (Oracle server).
# Usage (Git Bash, from the repo root):  bash tools/publish-cli.sh <folder with the three builds>
set -euo pipefail

BUILDS="${1:?usage: publish-cli.sh <folder with the three builds>}"
HOST="${DEPLOY_HOST:-ubuntu@130.210.98.44}"
KEY="${DEPLOY_KEY:-$HOME/.ssh/oracle-voxelport.key}"
DIR=/srv/voxelport-cli
SITE="$(cd "$(dirname "$0")/cli-site" && pwd)"
FILES=(voxelport-tui.exe voxelport-tui-linux-x64 voxelport-tui-linux-arm64)

for f in "${FILES[@]}"; do [ -s "$BUILDS/$f" ] || { echo "missing build: $f" >&2; exit 1; }; done
(cd "$BUILDS" && sha256sum "${FILES[@]}" | sed 's/ \*/  /') > "$SITE/SHA256SUMS"
trap 'rm -f -- "$SITE/SHA256SUMS"' EXIT

# Uploaded under temporary names, then renamed, so nobody downloads half a file.
for f in "${FILES[@]}"; do scp -i "$KEY" -q "$BUILDS/$f" "$HOST:$DIR/$f.new"; done
for f in install.sh install.ps1 index.html SHA256SUMS; do
  tr -d '\r' < "$SITE/$f" | ssh -i "$KEY" "$HOST" "cat > $DIR/$f.new"
done
ssh -i "$KEY" "$HOST" "cd $DIR && for f in ${FILES[*]} install.sh install.ps1 index.html SHA256SUMS; do chmod 644 \$f.new && mv \$f.new \$f; done"

for f in "${FILES[@]}"; do
  want="$(sha256sum "$BUILDS/$f" | cut -d' ' -f1)"
  got="$(curl -fsSL "https://cli.voxelport.in/$f" | sha256sum | cut -d' ' -f1)"
  [ "$want" = "$got" ] || { echo "$f on the site does not match" >&2; exit 1; }
  echo "published $f ${want:0:12}"
done
