# The command line

`barrette` starts Barrette, or opens its panel if it runs already. With a command, it talks
to the Barrette that runs, so scripts, other programs and the shortcuts of your desktop can
use it.

| Command | What it does |
| --- | --- |
| `barrette toggle` | Open the panel, or close it |
| `barrette show [PAGE]` | Open the panel, on a page such as `clipboard`, `stats` or `settings` |
| `barrette hide` | Hide Barrette, or show it again |
| `barrette quit` | Quit Barrette, and wait until it is gone |
| `barrette play`, `pause`, `play-pause` | Resume what plays, pause it, or switch between the two |
| `barrette next`, `previous` | Go to another track |
| `barrette say TEXT` | [Show a message](#messages), or how far something is |
| `barrette add FILE...` | Put files on the shelf |
| `barrette timer TEXT` | Start a countdown, such as `barrette timer tea 4 min`, and say when it ends |
| `barrette translate [TEXT]` | Translate a text, or what was copied last |
| `barrette get [KEY]` | Show the value of a [setting](settings.md), or of all of them |
| `barrette set KEY VALUE` | Change a setting |
| `barrette reset KEY` | Reset a setting to its default |
| `barrette theme NAME` | Use a theme |
| `barrette path [NAME]` | Show where the settings, data, cache or notes are |
| `barrette help`, `version` | Show the help, or the version |

`get`, `set`, `reset`, `theme` and `path` also work while Barrette is not running.

What cannot be done changes nothing. The command then says why on the error output, such as
`panel.open_delay is a whole number from 0 to 1500`, and ends with 1 instead of 0.

## Messages

`barrette say` shows a message below the closed shape:

| Command | What it does |
| --- | --- |
| `barrette say "Tests passed"` | Show this for five seconds |
| `barrette say --name build --progress 40 "Building"` | Show it with a bar, for as long as it goes on |
| `barrette say --name build --progress 45` | Move the bar, and leave the text as it is |
| `barrette say --name build "Built in 2 min"` | Say how it ended: this takes the place of the bar for five seconds |
| `barrette say --name build` | Take the bar away without a word |
| `barrette say --open https://example.org "The review is ready"` | Go there with a click. A file or a folder works as well |

- **The name** tells what belongs together. What is said next with the same name takes the
  place of what was there. Without a name, a message only takes the place of others without
  one. If several bars go on at once, you see the one that began last, and `+1` says how
  many others there are. Messages without a bar come first, one after the other.
- **The number** goes from 0 to 100. At 100 it is over, as with a last message. You can say
  it as often as you like: Barrette shows it ten times a second at most. If a program says
  nothing for ten minutes, it has probably died, and its bar goes.
- **The text** is one line of at most 200 characters. What does not fit ends with “…”.
- **A click** takes a message away, and goes to the link or file if it has one. If it was a
  bar, only its last message comes back. Links have to begin with `https://` or `http://`,
  files have to exist, and nothing opens without a click.
- **Messages wait** while the panel is open, an app fills the screen, Barrette is hidden or the
  computer is locked. Give those a name that somebody has to see: without one, only the last
  is there afterwards, and with names the last 20. Other notices, such as a low battery, go
  before them.

Words that begin with `--` are options. Put `--` before a text that you do not know, as in
`barrette say -- "$title"`. While Barrette does not run, the command ends with 1. A script that
stops at errors goes on with `barrette say "Built" || true`.

*Messages from programs* in the settings of the panel turns all of this off. The command
then does nothing, and says nothing about it. Only programs that run as you can say
something: nobody else on the computer can reach your Barrette, nor can anybody through the
network.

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
- **Windows:** Scoop makes the command. Otherwise, it is in the folder `bin` next to
  `barrette.exe`. Add that folder to your *Path* once, which *Edit environment variables for
  your account* in the Start menu does.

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

Say when something long is done. There is more like this in the
[guide](guide.md#messages-from-other-programs):

```bash
make && barrette say "Built"
```

## When something goes wrong

`barrette --trace` starts Barrette and has it say what it hears and does. These lines help in a
bug report. They contain the titles of what plays, but not what you copy.
