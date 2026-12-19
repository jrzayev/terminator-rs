<h1 align="center">
  <img src="docs/banner.png" alt="Terminator RS: Terminator, rebuilt in Rust" width="100%">
</h1>

<p align="center">
  <a href="#install"><b>Install</b></a>
  &nbsp;·&nbsp;
  <a href="#benchmark">Benchmark</a>
  &nbsp;·&nbsp;
  <a href="#why-rust">Why Rust</a>
  &nbsp;·&nbsp;
  <a href="#features">Features</a>
  &nbsp;·&nbsp;
  <a href="#moving-from-terminator">Moving from Terminator</a>
  &nbsp;·&nbsp;
  <a href="#build">Build</a>
</p>

<p align="center">
  Split a window into many terminals, group them and type into all of them at once.<br>
  The <a href="https://gnome-terminator.org">Terminator</a> you know, as one small native program for Linux and macOS.
</p>

<p align="center">
  <a href="https://github.com/jrzayev/terminator-rs/actions/workflows/ci.yml"><img src="https://github.com/jrzayev/terminator-rs/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/jrzayev/terminator-rs/releases/latest"><img src="https://img.shields.io/github/v/release/jrzayev/terminator-rs" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT license"></a>
  <a href="#built-by-claude"><img src="https://img.shields.io/badge/written%20by-Claude%20AI-d97757" alt="Written by Claude AI"></a>
</p>

![Terminator RS with three tabs, running vim, btop and cargo test side by side](docs/screenshot.png)

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/jrzayev/terminator-rs/main/install.sh | sh
```

**Update:** run the same command again. Your settings are kept.

**Older version:** put `VERSION=v0.1.1` before `sh` in the same command. The installer asks before it replaces a newer version.

The [installer](install.sh) picks the right build for your system and checks its SHA-256 sum.

| System | What it does |
|---|---|
| Ubuntu 22.04+, Debian 12+ and relatives | Installs the `.deb` package with `apt` |
| Other Linux (glibc 2.35+) | Puts the program in `~/.local/bin` and adds a menu entry |
| macOS 11+ (Apple silicon and Intel) | Puts Terminator RS in Applications and the command in `~/.local/bin` |

Start it from the app menu or Applications, or with `terminator-rs`.

<details>
<summary>Other ways to install, and how to remove it</summary>

**Download it yourself:** packages for x86-64 and ARM64 are on the [release page](https://github.com/jrzayev/terminator-rs/releases/latest). On Debian and Ubuntu, `sudo apt install ./terminator-rs_amd64.deb` also updates an older version. On macOS, unpack the archive, move the app to Applications and allow it once with `xattr -dr com.apple.quarantine "/Applications/Terminator RS.app"`, because it is not signed with an Apple certificate.

**With Rust 1.88 or newer:**

```sh
git clone https://github.com/jrzayev/terminator-rs
cargo install --locked --path terminator-rs
```

**Remove it:** `sudo apt remove terminator-rs` on Debian and Ubuntu. Elsewhere delete `~/.local/bin/terminator-rs`, and also `/Applications/Terminator RS.app` on macOS or `~/.local/share/applications/terminator-rs.desktop` on Linux. Settings are in `~/.config/terminator-rs`.

</details>

## Benchmark

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/benchmark-dark.svg">
  <img src="docs/benchmark.svg" alt="Benchmark, Terminator RS against Terminator 2.1.6: start 143 ms against 421 ms, printing 50 MB of text 0.39 s against 0.99 s, CPU time for that 0.54 s against 1.30 s, memory 59 MB against 69 MB" width="100%">
</picture>

| | Terminator RS | Terminator 2.1.6 | |
|---|---:|---:|---|
| Start until ready | 143 ms | 421 ms | **2.9× faster** |
| Window on screen | 148 ms | 402 ms | **2.7× faster** |
| Print plain text | 127 MB/s | 50 MB/s | **2.5× faster** |
| Print colored text | 122 MB/s | 37 MB/s | **3.3× faster** |
| Print Unicode text | 115 MB/s | 40 MB/s | **2.8× faster** |
| CPU time to print 50 MB | 0.54 s | 1.30 s | **2.4× less** |
| Answer a query, median | 0.23 ms | 16.48 ms | **70× faster** |
| Answer a query, 99th percentile | 0.55 ms | 22.73 ms | **42× faster** |
| Memory, 1 terminal | 59 MB | 69 MB | **14% less** |
| Memory, 8 terminals | 66 MB | 72 MB | **8% less** |

<details>
<summary>How this was measured</summary>

Apple M4 Pro with 24 GB, macOS 27.2, December 2026. Terminator 2.1.6 from Homebrew with its Python, GTK 3 and VTE, Terminator RS 0.1.0. Both use their default settings and the same 140×45 terminal in a 1000×650 window. All values are medians.

- **Start:** from launching the program until the window is on screen, and until a program in the terminal gets its first answer. 15 runs each, alternating.
- **Output:** a program writes 50 MB of plain, 30 MB of colored or 30 MB of Unicode text and waits until the terminal has processed all of it. 5 runs each.
- **CPU time:** what the terminal's process used for this, from its start.
- **Query:** 400 cursor position requests, 20 ms apart. 5 runs each. Full-screen programs wait for such answers.
- **Memory:** what Activity Monitor shows, a few seconds after the start. 3 runs each.

Where Terminator is better: it compresses its scrollback and keeps it on disk. With 100,000 lines of history it needs 72 MB, Terminator RS 451 MB. With the default 500 lines there is no such difference.

</details>

## Why Rust

Terminator is a Python program on top of GTK 3 and the VTE terminal library. That made it easy to extend, but every start loads a Python interpreter and the GTK bindings, and text is drawn by the CPU.

This rewrite keeps the way Terminator works and replaces everything underneath:

- **It starts fast.** There is no interpreter and nothing to import. It is one compiled program.
- **Output does not block the window.** Each terminal has its own thread that reads and parses output with the [Alacritty](https://github.com/alacritty/alacritty) engine, and the GPU draws the result.
- **It uses less of your machine.** Printing the same text takes 42% of the CPU time, and an open window needs 10 MB less memory.
- **It is easy to install.** The download is 4 to 10 MB, and neither Python nor GTK is needed. Homebrew installs 64 other packages to run Terminator.
- **It is hard to crash.** Rust rules out whole classes of memory and threading bugs when the program is compiled.

## Features

![The same command typed into four servers at once, the focused terminal is red and the receiving ones are blue](docs/broadcast.png)

- **Splits:** nested in any combination. Drag the dividers, resize from the keyboard, rotate, zoom or maximise one terminal.
- **Type everywhere at once:** send your keys to all terminals or to a group. Title bars show who is typing (red) and who is listening (blue).
- **Drag and drop:** move a terminal by its title bar to any side of another one.
- **Tabs, profiles and layouts:** save a whole workspace and open it again with `terminator-rs -l name`.
- **Looks like Terminator:** same title bars, menus, search bar and shortcuts. It follows your GTK theme and system fonts.
- **Preferences window:** colors, fonts, transparency, shortcuts, layouts and custom commands, without editing a file.
- **Everyday tools:** search, clickable links, mouse support, input methods, Wayland and X11, notifications for activity or silence, saving the scrollback.

**Not included:** Terminator's Python plugins (custom commands are built in), color emoji, and reordering of right-to-left text.

## Moving from Terminator

```sh
terminator-rs --import-terminator
```

This reads `~/.config/terminator/config` and takes over your profiles, colors, shortcuts, layouts and custom commands. Your Terminator config is not changed, so both can be used side by side.

<details>
<summary>What is imported</summary>

| Terminator | Imported as |
|---|---|
| `[global_config]` | window state and size, borderless, always on top, tab position, handle size, focus mode, unfocused dimming, title bar colors and font size, close confirmation, search case, link click |
| `[profiles]` | every profile: foreground, background and cursor colors, 16-color palette, transparency, font and size, bold is bright, cursor shape and blink, scrollback, scrollbar, title bar, custom command, login shell, exit action, copy on selection, word characters, bells |
| `[keybindings]` | all shortcuts with the same action names (`None` disables one) |
| `[layouts]` | all layouts with tabs, splits, ratios, commands, directories, profiles, titles and groups. A `default` layout with more than one terminal is opened at the start, as in Terminator |
| `[plugins]` → CustomCommandsMenu | custom commands |

- Another file: `terminator-rs --import-terminator /path/to/config`. Add `-g FILE` to write the result somewhere else.
- The result is `~/.config/terminator-rs/config.toml`. An existing file is first copied to `config.toml.bak` (then `.bak2`, `.bak3`, ...).
- On Linux, `fc-match` finds the font file for the font name. Point sizes are converted to pixels (×4/3). Profiles with `use_system_font = True` use the system monospace font, on macOS the built-in one.
- Things without an equivalent (plugin shortcuts, tabs on the left or right, layouts with several windows) are skipped with a warning. Window positions, the active tab and `allow_bold` are not imported.
- Infinite scrollback keeps the last 100,000 lines.

</details>

## Using it

<details>
<summary>Keyboard shortcuts</summary>

| Action | Keys |
|---|---|
| Split horizontally / vertically | Ctrl+Shift+O / Ctrl+Shift+E |
| Split automatically | Ctrl+Shift+A |
| Close terminal / window | Ctrl+Shift+W / Ctrl+Shift+Q |
| New tab / window | Ctrl+Shift+T / Ctrl+Shift+I |
| Next / previous tab | Ctrl+PageDown / Ctrl+PageUp |
| Focus terminal in direction | Alt+Arrows |
| Next / previous terminal | Ctrl+Shift+N / Ctrl+Shift+P |
| Resize terminal | Ctrl+Shift+Arrows |
| Maximise / zoom terminal | Ctrl+Shift+X / Ctrl+Shift+Z |
| Rotate layout | Super+R / Super+Shift+R |
| Copy / paste | Ctrl+Shift+C / Ctrl+Shift+V |
| Search | Ctrl+Shift+F |
| Font size | Ctrl+Plus / Ctrl+Minus / Ctrl+0 |
| Group all / ungroup all | Super+G / Super+Shift+G |
| Group tab / ungroup tab | Super+T / Super+Shift+T |
| Insert terminal number | Super+1 |
| Edit window / tab / terminal title | Ctrl+Alt+W / Ctrl+Alt+A / Ctrl+Alt+X |
| Layout launcher | Alt+L |
| Reset / reset and clear | Ctrl+Shift+R / Ctrl+Shift+G |
| Fullscreen | F11 |
| Shortcut preferences / help | Ctrl+Shift+K / F1 |

On macOS, Super is the Cmd key, Cmd+C and Cmd+V also copy and paste, and the layout launcher is Cmd+L. All shortcuts can be changed in Preferences → Keybindings. Typing into all terminals is in the group menu at the left end of each title bar.

</details>

<details>
<summary>Command line</summary>

| Option | Description |
|---|---|
| `-e, --command CMD` | Run a command inside the terminal |
| `-x, --execute ARGS...` | Run the rest of the command line inside the terminal |
| `-p, --profile NAME` | Use a different profile |
| `-l, --layout NAME` | Start with a saved layout |
| `-s, --select-layout` | Open the layout launcher on start |
| `-g, --config FILE` | Use a different config file |
| `--working-directory DIR` | Set the working directory |
| `-m, --maximise` / `-f, --fullscreen` / `-b, --borderless` / `-H, --hidden` | Window state |
| `-T, --title TITLE` | Window title |
| `--geometry WxH[+X+Y]` | Window size and position |
| `--print-default-config` | Print the default config and exit |
| `--import-terminator [PATH]` | Import a Terminator config and exit |

</details>

<details>
<summary>Config file</summary>

The config file is `~/.config/terminator-rs/config.toml`; if `XDG_CONFIG_HOME` is set, it is `$XDG_CONFIG_HOME/terminator-rs/config.toml`.
It is created when you save from the Preferences window. To start from the defaults, run:

```sh
mkdir -p ~/.config/terminator-rs
terminator-rs --print-default-config > ~/.config/terminator-rs/config.toml
```

- Every value is checked when the file loads. If the config is invalid, the errors are logged and the defaults are used.
- Saving from the Preferences window keeps a copy (`config.toml.bak`, `.bak2`, ...) of a file that was edited by hand.
- Characters that your font lacks are drawn with a matching system font. A font that cannot be loaded is replaced by the built-in monospace font.
- `theme = "light"`, `"dark"` or `"auto"` under `[global]` sets the window theme.

</details>

## Build

Needs Rust 1.88 or newer.

```sh
git clone https://github.com/jrzayev/terminator-rs
cd terminator-rs
cargo run --release
```

`cargo test` runs the tests. `./scripts/build-app.sh` makes the macOS app from the compiled program. `./scripts/build-deb.sh` builds a `.deb` package on Linux, or on a Mac with Docker. [CI](.github/workflows/ci.yml) runs the tests and lints on Linux and macOS for every change, and a version tag [builds and publishes a release](.github/workflows/release.yml).

## Built by Claude

All work in this repository was done by [Claude](https://claude.com/claude-code), Anthropic's AI model: the code, the tests, the benchmarks, the documentation and the CI. [@jrzayev](https://github.com/jrzayev) had the idea and directed it.

Claude also checked the result against the original Terminator 2.1.6:

- Fixes were tested in the running program on X11, Wayland and macOS, next to Terminator.
- The config import was compared with Terminator's own parser on 5,479 generated files, without a difference.
- 8,000 random clicks, key presses and resizes ran without a crash.

## License

[MIT](LICENSE). This is an independent project, not affiliated with the Terminator project or Anthropic.

Thanks to Chris Jones and everyone who built [Terminator](https://github.com/gnome-terminator/terminator), and to the [Alacritty](https://github.com/alacritty/alacritty), [egui](https://github.com/emilk/egui) and [wgpu](https://github.com/gfx-rs/wgpu) projects.
