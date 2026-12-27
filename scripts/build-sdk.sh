#!/usr/bin/env bash
# Build the JavaScript and Python clients into deploy/site/sdk, where
# paralens.ai serves them. Run after changing integrations/js or
# integrations/python, and commit the result. Published files never change:
# bump the version instead (installers cache by URL and lockfiles pin hashes).
set -euo pipefail
cd "$(dirname "$0")/.."
out=$PWD/deploy/site/sdk
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$out"
(cd integrations/js && npm pack --silent --pack-destination "$tmp" >/dev/null)
cp -R integrations/python "$tmp/python"
python3 -m venv "$tmp/venv"
"$tmp/venv/bin/pip" -q --disable-pip-version-check install build
SOURCE_DATE_EPOCH=1767225600 "$tmp/venv/bin/python" -m build -q --wheel --outdir "$tmp" "$tmp/python" >/dev/null
for f in "$tmp"/*.tgz "$tmp"/*.whl; do
  name=$(basename "$f")
  if [[ -e $out/$name ]] && ! cmp -s "$f" "$out/$name" && [[ ${FORCE:-} != 1 ]]; then
    echo "$name is already published with other contents: bump the version (FORCE=1 before its first release)" >&2
    exit 1
  fi
  cp "$f" "$out/$name"
done
(cd "$out" && shasum -a 256 *.tgz *.whl >SHA256SUMS && cat SHA256SUMS)
