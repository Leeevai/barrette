#!/bin/sh
# Installs the latest release of Barrette on macOS or Linux, or brings it up to date.
#
#   curl -fsSL https://raw.githubusercontent.com/Leeevai/barrette/main/packaging/install.sh | sh
#
# On macOS it goes into /Applications, with a command `barrette` where the shell finds it, and
# on Linux below ~/.local. Nothing here needs root.
# BARRETTE_FROM names another place that has the files of a release.
#
# Everything is in functions, and the last line calls them. So half of this file, from a
# connection that broke off, does nothing.
set -eu

get() {
    curl --fail --silent --show-error --location --proto-redir =https --retry 3 \
        --output "$work/$1" "$from/$1"
}

fail() {
    echo "barrette: $1" >&2
    exit 1
}

# Stops if there is a Barrette for everybody. One more beside it would never be the one that
# the other way of installing brings up to date.
look_for_others() {
    if [ "$(uname -s)" = Darwin ]; then
        [ -w /Applications ] || [ ! -d /Applications/Barrette.app ] ||
            fail "there is one in /Applications, and only an administrator can change that"
        return
    fi
    [ ! -e "$HOME/.local/bin/barrette" ] || return 0
    for other in /usr/bin/barrette /usr/local/bin/barrette; do
        case "$("$other" version 2> /dev/null || true)" in
        "Barrette "*) ;;
        *) continue ;;
        esac
        if [ "$other" = /usr/bin/barrette ]; then
            how="Update the package with the new one from
https://github.com/Leeevai/barrette/releases/latest"
        else
            how="Update it with the archive that it came from"
        fi
        fail "$other is here already. $how, or remove it first"
    done
}

# Whether a file is a way to Barrette: a link to it, or what `add_command` writes.
leads_to_barrette() {
    case "$(readlink "$1" || true)" in
    */Barrette.app/Contents/MacOS/barrette) return 0 ;;
    esac
    grep -qs '/Barrette.app/Contents/MacOS/barrette" "\$@"$' "$1"
}

# Whether the shell looks for programs in a folder.
is_searched() {
    case ":$PATH:" in
    *":$1:"* | *":$1/:"*) return 0 ;;
    esac
    return 1
}

# Has terminals know `barrette`, the program in $1, and says where that is. Versions up to
# 0.2.2 do not find everything when a link leads to them, so this is a script.
add_command() {
    place="$(command -v barrette || true)"
    if [ -z "$place" ]; then
        place="$HOME/.local/bin/barrette"
        for folder in "$HOME/.local/bin" "$HOME/bin" /opt/homebrew/bin /usr/local/bin; do
            if is_searched "$folder" && [ -w "$folder" ]; then
                place="$folder/barrette"
                break
            fi
        done
    fi
    if [ -e "$place" ] || [ -L "$place" ]; then
        if ! leads_to_barrette "$place"; then
            echo "$place is something else, and stays. The command for Barrette is $1"
            return
        fi
    fi
    folder="${place%/*}"
    printf '#!/bin/sh\n# From the installer of Barrette.\nexec "%s" "$@"\n' "$1" > "$work/barrette"
    chmod 755 "$work/barrette"
    # Where only an administrator can write, a link that is there already does as well.
    if ! { mkdir -p "$folder" && mv -f "$work/barrette" "$place"; } 2> /dev/null &&
        [ ! -x "$place" ]; then
        echo "Nothing can be put into $folder. The command for Barrette is $1"
        return
    fi
    if is_searched "$folder"; then
        echo "In a terminal, the command is barrette. It is in $folder."
        return
    fi
    echo "The command for a terminal is $place."
    echo "To have it found as barrette in every new one, run this once:"
    case "${SHELL##*/}" in
    fish) echo "    fish_add_path $folder" ;;
    bash) echo "    echo 'export PATH=\"$folder:\$PATH\"' >> ~/.bash_profile" ;;
    *) echo "    echo 'export PATH=\"$folder:\$PATH\"' >> ~/.zprofile" ;;
    esac
}

# Takes the command `oriel` away, which leads to nothing by now.
remove_former_command() {
    place="$(command -v oriel || echo "$HOME/.local/bin/oriel")"
    case "$(readlink "$place" || true)" in
    */Oriel.app/Contents/MacOS/oriel) ;;
    *) grep -qs '^# From the installer of Oriel\.$' "$place" || return 0 ;;
    esac
    rm -f "$place" 2> /dev/null || true
}

# Ends the program $2 in the application $1, and notes whether it ran.
end() {
    # It writes what has changed before it is gone.
    if "$1/Contents/MacOS/$2" quit > /dev/null 2>&1; then
        ended=yes
    fi
    for _ in 1 2 3 4 5; do
        pgrep -qx "$2" || break
        sleep 1
    done
}

# Leaves nothing behind on a Mac. If something went wrong, the old Barrette is in its place
# after this, and runs again if it did before.
tidy() {
    if [ -d "$aside/old.app" ] && [ ! -d "$app" ] && ! mv "$aside/old.app" "$app"; then
        echo "barrette: the old one is in $aside, and could not be put back" >&2
        aside=
    elif [ "$ended" ] && [ -d "$aside/new.app" ]; then
        open "$app" || true
    fi
    hdiutil detach -quiet "$work/image" || true
    rm -rf "$work" ${aside:+"$aside"}
}

main() {
    from="${BARRETTE_FROM:-https://github.com/Leeevai/barrette/releases/latest/download}"
    work="$(mktemp -d)"
    trap 'rm -rf "$work"' EXIT

    case "$(uname -s)" in
    Darwin) kind='macos\.dmg' ;;
    Linux) kind="linux-$(uname -m)\.tar\.gz" ;;
    *) fail "this script is for macOS and Linux" ;;
    esac
    look_for_others

    # The list of checksums also says how the files of this release are called.
    get SHA256SUMS
    sum="$(grep "$kind\$" "$work/SHA256SUMS")" || fail "there is no release for this computer"
    file="${sum##* }"
    echo "Downloading $file"
    get "$file"
    cd "$work"
    if command -v sha256sum > /dev/null; then
        echo "$sum" | sha256sum -c - > /dev/null || fail "$file is not what it should be"
    else
        echo "$sum" | shasum -a 256 -c - > /dev/null || fail "$file is not what it should be"
    fi

    if [ "$(uname -s)" = Linux ]; then
        tar -xzf "$file"
        "./${file%.tar.gz}/install.sh"
        exit
    fi

    folder=/Applications
    if [ ! -w "$folder" ]; then
        folder="$HOME/Applications"
        mkdir -p "$folder"
    fi
    app="$folder/Barrette.app"
    # What it was called until version 0.3.1. Another application has that name, too.
    former="$folder/Oriel.app"
    id="$(plutil -extract CFBundleIdentifier raw "$former/Contents/Info.plist" 2> /dev/null || true)"
    if [ "$id" != io.github.leeevai.Oriel ]; then
        former=
    fi
    mkdir image
    hdiutil attach -quiet -nobrowse -readonly -mountpoint image "$file"
    # Copying can fail, such as on a full disk. Until all of it is there, the old one runs on.
    aside="$folder/.barrette-$$"
    ended=
    trap tidy EXIT
    mkdir "$aside"
    ditto image/Barrette.app "$aside/new.app"
    if [ -d "$app" ]; then
        end "$app" barrette
        mv "$app" "$aside/old.app"
    fi
    mv "$aside/new.app" "$app"
    if [ "$former" ]; then
        end "$former" oriel
        rm -rf "$former"
    fi
    open "$app"
    echo "Barrette is in $folder. Point at the top of your screen."
    if [ "$former" ]; then
        echo "It takes the place of Oriel, as it was called before, and has all of its settings."
        remove_former_command
    fi
    add_command "$app/Contents/MacOS/barrette"
}

main
