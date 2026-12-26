# The command line

`barrette` starts Barrette, or opens its panel if it runs already. With a command, it talks
to the Barrette that runs, so scripts, other programs and the shortcuts of your desktop can
use it.

| Command | What it does |
| --- | --- |
| `barrette toggle` | Open the panel, or close it |
| `barrette show [PAGE]` | Open the panel, on a page such as `clipboard`, `stats` or `settings` |
| `barrette hide` | Take Barrette off the screen, or bring it back |
| `barrette quit` | End Barrette |
| `barrette play`, `pause`, `play-pause` | Go on with what plays, or stop it |
| `barrette next`, `previous` | Go to another track |
| `barrette add FILE...` | Put files on the shelf |
| `barrette timer TEXT` | Start a countdown, such as `barrette timer tea 4 min`, and say when it ends |
| `barrette translate [TEXT]` | Translate a text, or what was copied last |
| `barrette get [KEY]` | Say what a [setting](settings.md) is, or what all of them are |
| `barrette set KEY VALUE` | Change a setting |
| `barrette reset KEY` | Give a setting its default |
| `barrette theme NAME` | Put on a theme |
| `barrette path [NAME]` | Say where the settings, data, cache or notes are |
| `barrette help`, `version` | Say this, or which version it is |

`get`, `set`, `reset`, `theme` and `path` also work while Barrette does not run.

What cannot be done changes nothing. The command then says why on the error output, such as
`panel.open_delay is a whole number from 0 to 1500`, and ends with 1 instead of 0.

## Where it is

- **macOS:** the installer makes the command and says where it is: in a folder that your
  shell knows already, such as the one of Homebrew, or else in `~/.local/bin`. It never
  needs an administrator, and another program of that name stays. If you have dragged Barrette
  into *Applications* yourself, make a link once:

  ```bash
  mkdir -p ~/.local/bin
  ln -s /Applications/Barrette.app/Contents/MacOS/barrette ~/.local/bin/barrette
  ```

  The shell of a new Mac does not look into that folder. After this, every new terminal
  does:

  ```bash
  echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.zprofile
  ```

- **Linux:** `/usr/bin/barrette` from the package, `~/.local/bin/barrette` from the archive.
- **Windows:** in the folder `bin` next to `barrette.exe`. Add that folder to your *Path* once,
  which *Edit environment variables for your account* in the Start menu does.

## Examples

Put the newest screenshot on the shelf:

```bash
barrette add "$(ls -t ~/Desktop/*.png | head -1)"
```

Another look in the evening:

```bash
barrette theme Midnight
barrette set appearance.accent "#ff9f0a"
barrette set appearance.accent_from custom
```

Say when something long is done:

```bash
make && barrette timer "Done 1 s"
```

## When something goes wrong

`barrette --trace` starts Barrette and has it say what it hears and does. These lines help in a
bug report. They contain the titles of what plays, but not what you copy.
