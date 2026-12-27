#!/bin/sh
# Prints what the page of a release says, such as: packaging/notes.sh 1.2.3
# First comes which file is for whom, and then what the changelog says about the version.
#
# Release pages break lines where the text does, so every paragraph comes in one line. Links
# to files of the project need all of their address there.
# If the changelog says nothing about it, this fails.
set -eu
cd "$(dirname "$0")/.."

files="https://github.com/Leeevai/barrette/blob/v$1"
page="$files/docs/install.md"
cat << FILES
- **[Mac]($page#macos):** \`Barrette-$1-macos.dmg\`, or [one command]($page#with-one-command)
- **[Windows]($page#windows):** \`Barrette-$1-windows-x64.zip\` for most computers, \`arm64\` for those with a Snapdragon
- **[Linux]($page#linux):** \`barrette_$1_amd64.deb\` for Debian and Ubuntu, \`barrette-$1-linux-x86_64.tar.gz\` for all others, \`arm64\` and \`aarch64\` for ARM processors

FILES

awk -v version="$1" -v files="$files" '
    function flush() {
        gsub(/\]\(docs\//, "](" files "/docs/", line)
        if (line != "") print line
        line = ""
    }
    /^## / { on = index($0, "[" version "]"); next }
    !on || /^\[[^]]*\]: / { next }
    /^$/ { flush(); if (some) print ""; next }
    /^(#|- )/ { flush() }
    { some = 1; sub(/^ +/, ""); line = line == "" ? $0 : line " " $0 }
    END { flush(); exit !some }
' CHANGELOG.md
