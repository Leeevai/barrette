#!/bin/sh
# Installs Barrette from the archive that this file is in.
#
#   ./install.sh                     for you only, below ~/.local
#   sudo ./install.sh /usr/local     for everybody
#
# With "remove" in front of the folder, it takes everything away again. Packages set
# DESTDIR to the folder that stands for the root of the system.
set -eu

here="$(dirname "$0")"
remove=
if [ "${1:-}" = remove ]; then
    remove=yes
    shift
fi
prefix="${1:-$HOME/.local}"
case "$prefix" in
/*) ;;
*) prefix="$PWD/$prefix" ;;
esac
to="${DESTDIR:-}$prefix"
id=io.github.leeevai.Barrette

place() {
    if [ "$remove" ]; then
        rm -f "$to/$3"
    else
        install -D -m "$1" "$here/$2" "$to/$3"
    fi
}
place 755 barrette bin/barrette
place 644 $id.desktop share/applications/$id.desktop
place 644 barrette.png share/icons/hicolor/256x256/apps/$id.png

# What it was called until version 0.3.1. Other programs have that name, too, but not this ID.
former=io.github.leeevai.Oriel
if [ -f "$to/share/applications/$former.desktop" ]; then
    rm -f "$to/bin/oriel" "$to/share/applications/$former.desktop" \
        "$to/share/icons/hicolor/256x256/apps/$former.png"
fi

if [ "$remove" ]; then
    echo "Barrette is gone from $prefix."
    exit
fi
# Menus do not look for programs in every folder.
case "$prefix" in
/usr | /usr/local) program=barrette ;;
*[!A-Za-z0-9/._-]*) program="\"$prefix/bin/barrette\"" ;;
*) program="$prefix/bin/barrette" ;;
esac
escaped="$(printf '%s' "$program" | sed 's/[&|\\]/\\&/g')"
sed "s|^Exec=barrette|Exec=$escaped|" "$here/$id.desktop" > "$to/share/applications/$id.desktop"
echo "Barrette is in $prefix/bin. Start it from your applications, or with: $prefix/bin/barrette"
