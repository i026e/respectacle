# Respectacle: implementation plan

A Rust application for taking and annotating screenshots, modelled on KDE Spectacle.
Windows comes first. Linux follows once the Windows version is complete.

## 1. Confirmed decisions

| Topic | Decision |
|---|---|
| UI toolkit | Slint with its software renderer (see Phase 0 results) |
| Platforms | Windows first, then Linux |
| Licence | GPL-3.0; Spectacle and Greenshot code may be ported |
| `PrintScreen` | Freeze the screen, then select an area |
| `Alt+PrintScreen` | Full screen: the monitor under the cursor, following it until the first click or arrow key |
| `Ctrl+PrintScreen` | Active window |
| After full-screen or window capture | Same overlay, with the area preselected |
| Annotation | In the overlay, and in a separate editor window (`Ctrl+E`) |
| After save, save as, copy, open with | Overlay closes; editor stays open |
| Editor title and file name | The name is fixed when the editor opens and shown in the title, with `*` while unsaved; further saves add `-2`, `-3` |
| Closing the editor | Asks "Save, Discard or Cancel" unless the picture was saved or copied as it is now, even if nothing was drawn |
| `Ctrl+S` | Saves a timestamped PNG to `Pictures/Screenshots`; folder, name and format (PNG or JPEG) are configurable |
| Action with nothing selected | Uses all monitors, like Spectacle |
| Configuration | Settings window (tray menu) backed by a TOML file; changes apply on OK, comments in the file are kept |
| Start with Windows | Off by default; hidden in portable mode |
| Settings folder | The program's own folder if `config.toml` is there (portable mode), otherwise `%APPDATA%\Respectacle` |
| Packaging | Two programs in one folder, capture and editor, sharing one library (from phase 4) |
| Release | A zip on GitHub Releases, built when a version tag is pushed; portable by default, as it contains `config.toml` |
| Icon | `ui/icon.svg`: selection corners with a white dot |
| Drawing in the overlay | Anywhere on the screen, like Spectacle; clicking the active tool again returns to adjusting the selection |
| Tool options in the overlay | Line width, line colour and fill colour; shadows follow in phase 4 |
| Colours | A palette of ten and "More...", which opens the Windows colour dialog |
| Tool settings | Kept per tool in `tools.toml`, next to `config.toml` |

**Out of scope:** video recording, OCR, QR scanning, uploads and sharing, plugins, printing,
scrolling capture, macOS.

## 2. User flow

```text
tray app (idle)
   | global hotkey
   v
capture all monitors -> overlay on every monitor (frozen image)
                          |  select, adjust, annotate
                          +- Ctrl+S        save       -> close
                          +- Ctrl+Shift+S  save as    -> close (stays open if the dialog is cancelled)
                          +- Ctrl+C        copy       -> close
                          +- Open with     app picker -> close
                          +- Esc           cancel     -> close
                          +- Ctrl+E        editor window (annotations stay editable)
                                              same save, save as, copy and open-with keys
```

### Overlay

- The area outside the selection is darkened: 50% with a selection, 25% without (Spectacle's values).
- Eight resize handles, a pixel-size label and a magnifier while `Shift` is held.
- The toolbar sits next to the selection and always stays on screen.
- Mouse: drag outside for a new selection, drag inside to move it, right-click to clear it.
- Arrow keys move the selection; `Alt` resizes; `Shift` uses 1-pixel steps.
- While an annotation tool is active, dragging anywhere draws instead of changing the selection.

### Editor (same tools as Spectacle)

| Tool | Options |
|---|---|
| Crop | geometry, aspect ratio |
| Select | move, resize, restyle or delete an existing annotation |
| Freehand, Line, Arrow | stroke, shadow; `Shift` snaps |
| Highlighter | stroke; `Shift` snaps |
| Rectangle, Ellipse | stroke, fill, shadow; `Shift` constrains, `Ctrl` draws from the centre |
| Pixelate, Blur | strength |
| Text | size, colour, font, bold, italic; shadow later |
| Number | number, fill, font, shadow; increments automatically |

It also has undo/redo and zoom. Each tool remembers its last settings.

Zoom starts at 100% and uses Spectacle's steps up to 800%: `Ctrl`+wheel, `Ctrl`+`+` and `Ctrl`+`-`,
or the buttons. Without an active tool, dragging moves the picture. `Esc` does not close the editor.

## 3. Hotkeys

All of these are configurable.

| Scope | Action | Default |
|---|---|---|
| Global | Select area | `PrintScreen` |
| Global | Full screen | `Alt+PrintScreen` |
| Global | Active window | `Ctrl+PrintScreen` |
| Overlay and editor | Save | `Ctrl+S` |
| Overlay and editor | Save as | `Ctrl+Shift+S` |
| Overlay and editor | Copy image | `Ctrl+C` |
| Overlay and editor | Open with | `Ctrl+O` |
| Editor | Open a picture (phase 6a) | `Ctrl+Shift+O` |
| Overlay | Open editor | `Ctrl+E` |
| Overlay | Cancel | `Esc` |
| Overlay and editor | Undo / redo | `Ctrl+Z` / `Ctrl+Shift+Z` |

The overlay and the editor share **one action dispatcher and one key map**. This is what
guarantees that save and copy behave the same in both, which is the gap in Greenshot.

The settings window records key presses, rejects duplicates and reports a global hotkey
that another program already owns.

## 4. Architecture

One crate. Platform code is isolated in one module per system, chosen at compile time.

It builds two small programs and one library, which must stay in the same folder and come from
the same build. The editor is a separate program so that it only uses memory while it is open:

- `respectacle.exe`: tray, hotkeys, capture and overlay, including its drawing tools.
- `respectacle-editor.exe`: the editor window, started by `Ctrl+E`.
- `respectacle_core.dll`: all the code. Each program calls one C function in it, because a Rust
  `dylib` would also need Rust's runtime and libgcc as separate DLLs.

On Linux the library is linked into both programs for now; phase 7 decides about a `.so`.

```text
src/
  lib.rs             entry points of both programs
  bin/               the two programs; they only call the library
  app.rs             tray and overlay
  editor.rs          the editor window
  handoff.rs         gives a screenshot to the editor through a pipe
  settings.rs        the settings window, with the hotkey recorder
  view.rs            values shown by both the overlay and the editor
  zoom.rs            zoom steps, scrolling, reduced pictures
  actions.rs         save / save as / copy / open with / cancel (shared)
  keymap.rs          hotkey parsing, matching, conflicts
  config.rs          TOML load, save, defaults
  geometry.rs        physical-pixel rectangles across monitors
  selection.rs       selection and handle logic (no UI)
  annotation/
    canvas.rs        pictures being drawn on; used by the overlay and the editor
    document.rs      items, undo / redo; crop in phase 4
    item.rs          annotation types; hit testing in phase 4
    styles.rs        last options of every tool
    render.rs        rasterises to RGBA
    effects.rs       blur, pixelate, shadow
  export.rs          encoding, file names
  platform/
    mod.rs           shared types, picks the module
    windows.rs
    unsupported.rs   stub, so tests run on Linux until phase 7
    linux.rs         phase 7
ui/
  overlay.slint  editor.slint  toolbar.slint  tools.slint  settings.slint
```

Principles:

- **The document model does not know about Slint.** The overlay and editor are two views of
  one document, so `Ctrl+E`
  hands it over. The editor is another process, so the document is serialised and sent
  through a pipe with the original picture; nothing is written to disk.
- **One renderer** draws both the preview and the export, so the saved file matches the screen.
- **All geometry is in physical pixels.** Conversion to logical units happens only at the UI edge.
- The item being drawn is a separate small layer, so a 4K image is not re-uploaded on every
  mouse move.

### Dependencies

Versions checked on 2026-12-31.

| Need | Crate |
|---|---|
| UI, tray icon | `slint` 1.19 (`backend-winit`, `renderer-software`, `system-tray`) |
| Win32 | `windows` 0.101 |
| Global hotkeys | `global-hotkey` 0.11 |
| Clipboard | `arboard` 3.7 |
| File dialogs | `rfd` 0.18 |
| Vector drawing | `tiny-skia` 0.12 |
| Text layout | `parley` 0.12 (already part of Slint), letter shapes from `skrifa` |
| Image encoding | `image` 0.25 |
| Config | `serde`, `toml`, `toml_edit`, `dirs` |
| Local time for file names | `chrono` 0.4 |

A minimal Slint window using the winit backend was cross-built from this Linux machine to
`x86_64-pc-windows-gnu` and confirmed working on Windows.

## 5. Windows implementation

| Feature | API | Reference |
|---|---|---|
| Screen capture | one `BitBlt` with `SRCCOPY` for all monitors | Greenshot `GdiCaptureBackend.cs` |
| Monitors | `EnumDisplayMonitors`, `MonitorFromPoint` | - |
| Active window bounds | `GetForegroundWindow`, `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)` | Greenshot `WindowsGraphicsCaptureInterop.cs` |
| Global hotkeys | `RegisterHotKey`; low-level hook only if this fails | Greenshot `HotkeyManager.cs` (uses a hook) |
| Clipboard | PNG and `CF_DIBV5`, with retries while it is locked | Greenshot `ClipboardHelper.cs` |
| Open with | temporary PNG and `SHOpenWithDialog` | - |
| DPI | Per-Monitor V2 | - |
| Autostart | `HKCU\...\CurrentVersion\Run` | - |

Order matters: read the foreground window and capture the pixels **before** showing the overlay.

## 6. Phases

Each phase ends in something that can be checked on a real Windows machine.

### Phase 0: prove the risky parts

A throwaway prototype that answers:

1. Can all three PrintScreen combinations be registered on Windows 10 and 11?
2. Does a borderless, topmost Slint window cover each monitor at mixed DPI and take keyboard focus?
3. How long from key press to visible overlay on a 4K monitor? Proposed target: under 200 ms.
4. Does dragging a selection stay smooth at 4K?

**Gate:** if Slint fails 2 or 4 and cannot be fixed, switch to egui, your pure-Rust fallback.
Only the `ui/` layer would change.

#### Results (2026-12-31, two 1920x1080 monitors at 100%, one left of the primary)

| Question | Result |
|---|---|
| 1. Hotkeys | All three registered; Snipping Tool's `PrintScreen` setting was off |
| 2. Overlay | Covers both monitors and takes keyboard focus |
| 3. Time to visible overlay | OpenGL 111-184 ms (12 runs), software 118-138 ms (3 runs) |
| 4. Dragging | About 8 ms per frame with both renderers |

Creating the windows after the key press took 0.8-1.5 s and made the monitors blink black.
The working design:

- One overlay window per monitor is created at start-up and kept hidden.
- On capture the windows are shown *cloaked* (`DWMWA_CLOAK`), so they draw without being visible,
  then all are uncloaked together.
- The windows do not use fullscreen mode.
- The software renderer is used: equally fast here, and independent of OpenGL drivers.

**Not tested:** 4K, overlay scaling above 100%, mixed DPI, Snipping Tool's setting turned on.

**Unexplained:** the first prototype was once reported to select the wrong monitor for
`Alt+PrintScreen`. All 10 logged selections in the second prototype were correct.

### Phase 1: capture and select

Tray, single instance, global hotkeys, capture, overlay, selection, handles, keyboard control, magnifier.

**Done when** all three hotkeys show the correct frozen area on a multi-monitor setup.

### Phase 2: actions

Save, save as, copy, open with and cancel, through the shared dispatcher. TOML config.

**Done when** the image pastes correctly into Paint, Word and a browser, and every key works.
*This is the first version usable every day.*

### Phase 3: annotation core

Document, renderer, undo/redo. Freehand, highlighter, line, arrow, rectangle and ellipse in the overlay.

**Done when** the exported image matches the preview.

### Phase 4: full editor

Done: two programs and a shared library, editor window, `Ctrl+E` handover, zoom.

Postponed: select, crop, number, blur, pixelate, shadows. Text moved to phase 6a.

**Done when** every tool in section 2 works and the shared keys behave as in the overlay.

### Phase 5: settings

Settings window: hotkey recorder, save folder, file name pattern, format, autostart.
Editors that are already open keep the settings they started with.

**Done when** changes apply without a restart and survive one.

### Phase 6: Windows release

Application icon, manifest, portable zip, README, licence notices, release build on GitHub.

- `build.rs` embeds the files in `windows/` into both programs. `windows/icon.ico` was made from `ui/icon.svg`.
- `scripts/package.sh` builds the zip, both locally and on GitHub.
- `.github/workflows/release.yml` runs the tests and publishes the zip for a tag such as `v0.1.1`,
  which must match the version in `Cargo.toml`.
- Before publishing, `scripts/smoke-test.ps1` checks on a Windows runner that both programs start.
- Rust 1.101 with the MinGW linker of Ubuntu 24.04 (binutils 2.41) makes programs that crash at start,
  as in `v0.1.0`. The workflow therefore builds on Ubuntu 26.04 with a fixed Rust version.
- `about.toml` and `about.hbs` define the list of third-party licences.

**Done when** the zip published on GitHub works on Windows.

### Phase 6a: text, standalone editor, portable switch

- **Text (done):** entering text in both the overlay and the editor.
  - Click to start. Enter adds a line; Esc or a click elsewhere ends typing and keeps the text.
  - With the text tool, a click on a finished text changes it and dragging moves it. Both can be undone.
  - While typing, `Ctrl+C` copies the selected text, or the picture if nothing is selected. `Ctrl+Z`
    undoes typing first. Saving keeps the text.
  - Limits: no input methods for Chinese, Japanese and Korean (pasting works), emoji have one colour.
- **Standalone editor:** `respectacle-editor.exe` started on its own shows File > Open
  (`Ctrl+Shift+O`) to open a picture.
- **Paste:** the editor accepts a picture from the clipboard. If a picture is already open, the pasted
  one is added on top as a movable annotation, which needs the moving part of the Select tool.
- **Portable / Local switch in the settings window:** moves the TOML files (`config.toml` and
  `tools.toml`) between `%APPDATA%\Respectacle` and the folder with the programs.
  - Switching to portable mode turns "Start with Windows" off.
  - If the target folder already has settings, it asks: use those, overwrite them or cancel.
  - If the target folder cannot be written to, it shows an error and changes nothing (proposed).

**Done when** text looks the same in the preview and the saved file, the editor can open and paste
pictures without a screenshot, and the settings survive switching in both directions.

### Phase 6b: interface in several languages

- Everything the programs show can be translated: overlay, editor, settings, tray menu and messages.
- Which languages, and how one is chosen, is still to confirm (section 10).

**Done when** every text in both programs appears in the chosen language and fits its place.

### Phase 7: Linux

- X11: direct capture and global hotkeys.
- Wayland: capture and shortcuts go through the XDG desktop portals (`ashpd`). The desktop may
  ask for permission, and the user may have to confirm the shortcuts.
- Wayland does not let applications position their own windows, so the overlay uses one
  fullscreen window per monitor.

## 7. Testing

- **Unit tests:** selection geometry, monitors with negative coordinates, key parsing and
  conflicts, undo/redo, file names, config defaults.
- **Image comparison tests:** one per annotation tool, against stored reference images.
- **Manual checklist on Windows:** 100/150/200% scaling, mixed DPI, a monitor left of the
  primary, an elevated foreground window, a locked clipboard.

Linux can build the Windows binary and run the platform-independent tests. Hotkeys, capture
and overlay behaviour need a real Windows machine or VM.

## 8. Risks

| Risk | Mitigation |
|---|---|
| Windows 11 can assign `PrintScreen` to Snipping Tool | Detect it and explain how to turn it off; never change the setting silently |
| Another tool owns the hotkey (Greenshot, OneDrive) | Show which hotkey failed and offer another |
| A low-level hook misses keys when an elevated window has focus | Prefer `RegisterHotKey` |
| File dialogs open behind the topmost overlay | Cloak the overlay while a dialog is open; show it again if the dialog is cancelled. "Open with" hides it completely, because the picker closes when it loses the focus |
| Text looks different while typing and after export | Same layout and renderer for both (done) |
| GDI may return black for protected or exclusive-fullscreen content | Accept for now; add Windows Graphics Capture only if needed |

## 9. Reused source code

| Source | What to port | Licence |
|---|---|---|
| Spectacle `SelectionEditor.cpp`, `CaptureOverlay.qml` | selection and overlay behaviour | LGPL-2.0-or-later |
| [KQuickImageEditor](https://invent.kde.org/libraries/kquickimageeditor) `src/annotations` | document, tools, history, tool defaults (`annotationconfig.kcfg`) | LGPL-2.0-or-later |
| KQuickImageEditor `stackblur.cpp` | blur | BSD-2-Clause |
| Greenshot | Win32 details listed in section 5 | GPL-3.0-or-later |

Spectacle's annotation engine is in KQuickImageEditor, **not** in the local Spectacle checkout,
so that repository is needed from phase 3. Ported files keep their original copyright notices.

## 10. Still to confirm

1. Phase 6b: which languages come first?
2. Phase 6b: follow the Windows language, with a choice in the settings (proposed)?

## 11. Known bugs

1. **VMware replaces a copied screenshot with text.** When a VMware window gets the focus after
   `Ctrl+C`, VMware puts the virtual machine's clipboard text on the Windows clipboard (seen 0.7 s
   and 2.4 s later). The copy itself succeeds, and the image stays if another program gets the focus.
   Possible workaround, untested: turn off copy and paste in VM Settings > Options > Guest Isolation.
