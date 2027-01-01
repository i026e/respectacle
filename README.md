# Respectacle

Screenshots and annotations for Windows, modelled on
[KDE Spectacle](https://apps.kde.org/spectacle/).

- Freezes the screen, then lets you select an area, a whole monitor or the active window.
- Draws on the screenshot before you save it: freehand, highlighter, line, arrow, rectangle, ellipse,
  text.
- Has an editor window with zoom, using the same keys for saving and copying.
- Needs no installation and sends nothing anywhere.

## Install

1. Download the zip from [Releases](https://github.com/i026e/respectacle/releases).
2. Extract the whole folder. The programs and the DLL must stay together.
3. Start `respectacle.exe`. It appears as an icon in the tray.

The programs are not signed, so Windows may warn about an unknown publisher at the first start.

## Hotkeys

All of them can be changed under **Settings** in the tray menu.

| Keys | Action |
|---|---|
| `PrintScreen` | Select an area |
| `Alt+PrintScreen` | Full screen: the monitor under the mouse |
| `Ctrl+PrintScreen` | Active window |
| `Ctrl+S` | Save |
| `Ctrl+Shift+S` | Save as |
| `Ctrl+C` | Copy |
| `Ctrl+E` | Open in the editor |
| `Ctrl+O` | Open with another program |
| `Ctrl+Z` / `Ctrl+Shift+Z` | Undo / redo |
| `Esc` | Cancel |

While selecting, hold `Shift` for a magnifier. Arrow keys move the selection, and `Alt` with arrow
keys resizes it.

If `PrintScreen` opens Snipping Tool, turn that off in Windows Settings > Accessibility > Keyboard.

## Settings and portable mode

The download is portable: `config.toml` is next to the programs, so all settings stay in that folder.

To keep the settings in `%APPDATA%\Respectacle` instead, move `config.toml` there, together with
`tools.toml` if it exists. **Start with Windows** is only offered in this mode.

When updating a portable copy, keep your own `config.toml` and `tools.toml`.

## Known problem

If a VMware window becomes active after copying, VMware can replace the copied screenshot with
text from the virtual machine.

## Build

On Linux, with Rust and MinGW-w64:

```sh
rustup target add x86_64-pc-windows-gnu
cargo test
cargo build-windows --release
```

`scripts/package.sh` also makes the zip; it needs `cargo-about` and `zip`.

To publish a release, set the version in `Cargo.toml`, commit it and push a tag such as `v0.1.1`.

Capturing does not work on Linux yet.

## Licence

[GPL-3.0](LICENSE). The download lists the licences of the libraries it contains in
`THIRD-PARTY-LICENSES.txt`.

The selection follows KDE Spectacle's `SelectionEditor.cpp`, © 2022 Noah Davis, LGPL-2.0-or-later.
