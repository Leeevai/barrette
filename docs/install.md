# Install Barrette

- [macOS](#macos)
- [Linux](#linux)
- [Windows](#windows)
- [New versions](#new-versions)
- [Coming from Oriel](#coming-from-oriel)
- [Build it yourself](#build-it-yourself)
- [Checksums](#checksums)
- [Tried on](#tried-on)

Every file is on the page of the [latest
release](https://github.com/Leeevai/barrette/releases/latest).

## macOS

Barrette needs macOS 14 or newer, on Apple silicon or Intel.

### With one command

```bash
curl -fsSL https://raw.githubusercontent.com/Leeevai/barrette/main/packaging/install.sh | sh
```

[The script](../packaging/install.sh) downloads the latest release, compares its checksum,
copies `Barrette.app` into your applications and starts it. It also makes [the command
`barrette`](command-line.md#where-it-is) for the terminal, and says where that is. Run it again
to update.

Browsers put a mark on what they download, and macOS asks before it opens something with
that mark. This command does not leave one, so macOS does not ask. The checksum comes from
the same release as the file. It finds a download that is broken, but not a release that
somebody else has taken over. Read the script first if you want to know what it does.

Barrette is not in Homebrew, which leaves that mark as browsers do. After every update, macOS
would refuse to open Barrette until you allow the new version by hand.

### By hand

1. Open the `.dmg` file and drag Barrette into *Applications*.
2. Start Barrette. macOS refuses:

   > **“Barrette” Not Opened**<br>
   > Apple could not verify “Barrette” is free of malware that may harm your Mac or compromise
   > your privacy.

   Click *Done*. The blue button, *Move to Trash*, would delete it.
3. Open *System Settings* and *Privacy & Security*, and scroll down to *“Barrette” was blocked
   to protect your Mac*. Click *Open Anyway*.
4. The warning comes once more, with other buttons:

   > **Open “Barrette”?**<br>
   > Apple is not able to verify that it is free from malware that could harm your Mac or
   > compromise your privacy. Don’t open this unless you are certain it is from a
   > trustworthy source.

   Click *Open Anyway* if you trust it, and not the blue *Move to Trash*. macOS wants the
   password of an administrator for that.

This is [Apple's way](https://support.apple.com/en-us/102445) to open any application that
Apple has not looked at. Being looked at takes a paid account for developers, which Barrette
does not have. macOS asks only once for each version of Barrette. These are the words of macOS
15 and 26, and others may put it differently.

One command does the same. It takes away the mark that a browser left on the application:

```bash
xattr -dr com.apple.quarantine /Applications/Barrette.app
```

### After an update

macOS asks again whether Barrette may see your calendar and use the camera, as soon as you want
to. Without a signature from Apple, every version is another application to it. Everything
else stays as it was, also what you copied.

### Remove it

Switch *Open at login* off in the settings, click on *Quit* below, and move Barrette to the
trash. Your notes and settings are in `~/Library/Application Support/Barrette`. The command
`barrette` is a small file of its own, which `which barrette` finds. Delete it, too.

## Linux

Barrette needs a desktop with X11 or Wayland on a computer with an x86-64 or ARM64 processor,
and a system that is not older than Ubuntu 22.04 or Debian 12. [What to know about each
desktop](linux.md#desktops) is on its own page.

### Debian, Ubuntu and their relatives

The file with `amd64` in its name is for most computers, the one with `arm64` for those with
an ARM processor. In the folder with the download:

```bash
sudo apt install ./barrette_*.deb
```

To update, click on *Quit* below the general settings, or run `barrette quit`. Then install the
new file in the same way and start Barrette again. Otherwise, the old one goes on until you
quit it. To remove Barrette, switch *Open at login* off, quit it, and run `sudo apt remove
barrette`. Your settings and notes stay both times.

Keep to one way. The command below puts no second Barrette beside the package, but the package
does not know of one that is in your folder.

### Every other distribution

```bash
curl -fsSL https://raw.githubusercontent.com/Leeevai/barrette/main/packaging/install.sh | sh
```

[The script](../packaging/install.sh) downloads the latest release, compares its checksum
and puts Barrette below `~/.local`. The checksum comes from the same release, so it finds a
download that is broken, but not a release that somebody else has taken over. Run it again
to update. If Barrette runs, it ends, and the new one starts.

Or unpack the archive yourself and run `./install.sh` in it, or `sudo ./install.sh
/usr/local` for everybody. `./install.sh remove` ends Barrette and takes it away again, also
from what starts at login. Your settings and notes stay.

Barrette needs `libxkbcommon`, `libxkbcommon-x11` and `libxcb`, which desktops have already.

## Windows

Barrette needs Windows 11, or Windows 10 from version 1809 on.

### By hand

1. Download the right `.zip` file: `x64` is for most computers, and `arm64` for those with a
   Snapdragon or another ARM processor. *System type*, in the settings of Windows under
   *System* and *About*, says which one you have.
2. Right-click on the file and choose *Extract All…*. In the result is a folder with
   `barrette.exe`. Call it `Barrette`, and move it to where it can stay. A good place is
   `%LOCALAPPDATA%\Programs`: type that into the address bar of the Explorer, now and
   whenever you look for it.
3. Start `barrette.exe`. A blue window says *Windows protected your PC*. That is Microsoft
   Defender SmartScreen, which stops programs that few people have used yet. Click on *More
   info*, then on *Run anyway*.
4. Have it at hand tomorrow: switch on *Open at login* in the settings of Barrette, or
   right-click on `barrette.exe` and choose *Pin to Start*.

To update, click on *Quit* below the general settings. Unpack the new file, put what is in
it into the same folder in place of the old files, and start `barrette.exe`. The blue window
comes once more. Your settings and notes stay, since they are in folders of their own.

To remove it, switch *Open at login* off, click on *Quit*, and delete the folder.

### With Scoop

If you have [Scoop](https://scoop.sh), three lines do all of that in PowerShell:

```powershell
scoop bucket add barrette https://github.com/Leeevai/barrette
scoop install barrette/barrette
barrette
```

Barrette is in the Start menu then, and [the command `barrette`](command-line.md) works in every
terminal. This updates it:

```powershell
barrette quit; scoop update barrette; barrette
```

Scoop does not touch a program that runs, so Barrette ends before that and starts again after
it. `scoop uninstall barrette` ends Barrette and takes it away, also from what starts at login.
Your settings and notes stay. If you have unpacked Barrette by hand before, remove that one
first, or you have two.

What Scoop downloads has no mark, so the blue window does not come. Scoop compares the
checksum with the one [in this repository](../bucket/barrette.json). That finds a download that
is broken, but not a repository that somebody else has taken over.

## New versions

Barrette does not check for new versions by itself. There are two ways to hear of them:

- *Updates*, below the general settings, asks GitHub once.
- *Check for updates daily*, one of these settings, asks once a day. It is off at first.

When there is one, a dot is on the gear at the top of the panel, and the settings have a
link to what is new. Where one command updates Barrette, it is there to be copied. For
packages, and for what you have unpacked on Windows, get the new file from the link. [What
GitHub learns from this](../SECURITY.md#what-barrette-loads) is on the page about security.

## Coming from Oriel

Until version 0.3.1, Barrette was called Oriel. The first time that Barrette starts, it ends an
Oriel that still runs, and moves your settings, notes, shelf, timers, counters and clipboard
history to its own folders. If Oriel opened at login, Barrette does. Oriel itself goes like
this:

- **With the command for macOS or Linux:** the script removes it.
- **On a Mac, by hand:** start Barrette once, then move *Oriel* from *Applications* to the
  trash.
- **Debian and Ubuntu:** the new package takes the place of the old one.
- **Windows:** start Barrette once, then delete the folder with `oriel.exe`.

Oriel 0.3.1 and older do not find Barrette when they look for a new version. Commands in your
own scripts and shortcuts begin with `barrette` instead of `oriel` now.

## Build it yourself

You need Rust 1.95 or newer from [rustup](https://rustup.rs), which `rustup update stable`
brings up to date, and on a Mac the Command Line Tools from `xcode-select --install`.

| System | Command | What you get |
| --- | --- | --- |
| macOS | `packaging/macos/bundle.sh quick` | `target/Barrette.app` |
| Linux | `packaging/linux/package.sh` | An archive and a package in `target/dist` |
| Windows | `packaging\windows\package.ps1` | An archive in `target\dist` |

An application that you have built yourself starts without any question. Translations on a
Mac need the tools of Xcode 26 or newer. Older ones build everything else.

## Checksums

`SHA256SUMS` in every release has the checksum of every file. They show that a download is
complete and unchanged, but since they are in the same place, not who made it. Put the file
next to what you downloaded:

```bash
shasum -a 256 --ignore-missing -c SHA256SUMS
```

On Windows, compare it with what this says:

```powershell
Get-FileHash .\Barrette-*-windows-*.zip
```

## Tried on

| System | Tried | How |
| --- | --- | --- |
| macOS 27 | Yes | On an M4 Mac mini, and by one person on a MacBook Pro with a notch |
| macOS 26 | Yes | In virtual machines with Apple silicon |
| macOS 15 | Yes | In virtual machines with Apple silicon, and with an Intel processor |
| macOS 14 | No | |
| Windows 11 | Yes | In virtual machines with an ARM processor. For Intel and AMD, only its sister Windows Server 2025 |
| Windows 10 | No | |
| Ubuntu 22.04, Debian 12 | Yes | The package and the command, for x86-64 and ARM64 |
| Fedora, openSUSE Tumbleweed | Yes | The command, for x86-64 and ARM64 |
| Arch Linux | Yes | The command, for x86-64 |

The distributions of Linux were tried without a real desktop. [Which desktops were
tried](linux.md#desktops) is on their own page. If Barrette works or does not work on a system
where nobody has tried it, please [say so](https://github.com/Leeevai/barrette/issues).
