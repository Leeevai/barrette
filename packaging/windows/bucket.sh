#!/bin/sh
# Has Scoop install a release: writes its version and checksums into bucket/barrette.json.
# It takes the SHA256SUMS of the release, such as:
#
#   gh release download v1.2.3 -p SHA256SUMS -O - | packaging/windows/bucket.sh
set -eu
cd "$(dirname "$0")/../.."

sums="$(cat)"
# The checksum of the archive for a kind of computer, and the version in its name.
of() { printf '%s\n' "$sums" | sed -n "s/^\([0-9a-f]\{64\}\) [ *]Barrette-\(.*\)-windows-$1\.zip$/\\$2/p"; }
version="$(of x64 2)"
if [ -z "$version" ] || [ "$(of arm64 2)" != "$version" ]; then
    echo "These are not the checksums of a release." >&2
    exit 1
fi

jq --indent 4 --arg version "$version" --arg x64 "$(of x64 1)" --arg arm64 "$(of arm64 1)" '
    def archive(kind; hash):
        "Barrette-\($version)-windows-\(kind)" as $name
        | .url = "\(.url | sub("/v[^/]*/[^/]*$"; ""))/v\($version)/\($name).zip"
        | .hash = hash
        | .extract_dir = $name;
    .version = $version
    | .architecture["64bit"] |= archive("x64"; $x64)
    | .architecture.arm64 |= archive("arm64"; $arm64)
' bucket/barrette.json > bucket/barrette.json.new
mv bucket/barrette.json.new bucket/barrette.json
echo "Scoop installs Barrette $version."
