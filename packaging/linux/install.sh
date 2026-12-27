#!/bin/sh
# Installs Barrette from the archive that this file is in.
#
#   ./install.sh                     for you only, below ~/.local
#   sudo ./install.sh /usr/local     for everybody
#
# With "remove" in front of the folder, it takes everything away again. A Barrette that runs
# ends before that, and before an update, after which the new one starts. Packages set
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

# The programs with a name that run from the file that changes here, by their numbers. Only
# root can see those of others.
running() {
    program="$(readlink -f "$to/bin/$1" || true)"
    [ "$program" ] || return 0
    for number in $(pgrep -x "$1" || true); do
        case "$(readlink "/proc/$number/exe" || true)" in
        "$program" | "$program (deleted)") echo "$number" ;;
        esac
    done
}

# Root cannot reach the Barrette of somebody else, and without a screen, such as over SSH, a
# new one could not start.
ended=
if [ -z "${DESTDIR:-}" ] && [ "$(id -u)" != 0 ] && [ "$(running barrette)" ] &&
    [ "$remove${WAYLAND_DISPLAY:-}${DISPLAY:-}" ] && "$here/barrette" quit > /dev/null; then
    ended=yes
    # It writes what has changed before it is gone.
    for _ in 1 2 3 4 5 6 7 8; do
        [ "$(running barrette)" ] || break
        sleep 1
    done
fi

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
    if [ -z "$remove${DESTDIR:-}" ] && [ "$(id -u)" != 0 ] && [ "$(running oriel)" ] &&
        [ "${WAYLAND_DISPLAY:-}${DISPLAY:-}" ]; then
        # Barrette ends it when it starts, and takes over what it has.
        ended=yes
    fi
    rm -f "$to/bin/oriel" "$to/share/applications/$former.desktop" \
        "$to/share/icons/hicolor/256x256/apps/$former.png"
fi

if [ "$remove" ]; then
    # Otherwise, the desktop would look for it at every login.
    start="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/$id.desktop"
    if grep -qsF "Exec=\"$prefix/bin/barrette\"" "$start"; then
        rm -f "$start"
    fi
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
if [ "$ended" ]; then
    # It must not end with the terminal.
    nohup "$prefix/bin/barrette" > /dev/null 2>&1 &
    echo "Barrette is in $prefix/bin, and the new one runs."
    exit
fi
echo "Barrette is in $prefix/bin. Start it from your applications, or with: $prefix/bin/barrette"
if [ -z "${DESTDIR:-}" ] && [ "$(running barrette)" ]; then
    echo "The one that runs is still the old one, until you quit it and start Barrette again."
fi
