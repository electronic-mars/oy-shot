# OY Shot

A small, fast screenshot tool for Windows 10 and 11: press a key, take an area, draw on it, send it on.

**[Download](https://github.com/electronic-mars/oy-shot/releases/latest)** · [Ways to say thanks](https://electronic-mars.github.io/#support)

![An area of an invoice chosen on a frozen screen: two sums are blurred, a line is highlighted, another is framed in red with an arrow and the words «Is this the total?», two numbered steps stand beside; under the area the tools, undo and redo, the colours and the Copy key](docs/screenshots/draw.webp)

## What it does

- **Take.** The key freezes every monitor at once. Drag an area, click a window, or press Enter for the whole screen. **R** takes the last area again, **C** copies the colour under the pointer.
- **Draw.** Pencil, highlighter, line, arrow, rectangle, circle, text, numbered steps and blur, in six colours and three widths. Every drawing can be moved, recoloured and undone until the picture leaves.
- **Send on.** Copy, save as PNG or JPEG, share through Windows, or pin the picture over all windows. From the notice of a saved file the picture can be dragged straight into a chat or a letter.
- **Read.** Ctrl+T lights up the text in the picture: choose words with the mouse and copy them, copy everything, or copy columns as a table. One more key blurs mail addresses, telephones and card numbers. Windows' own recogniser reads it, nothing leaves the computer.
- **Light.** One file of about 1 MB, a few megabytes of memory while it waits (about 20 after it has read a text), no graphics card needed.
- **No ads, no telemetry, no account.** Once a day it looks for a new version and installs it only when you press «Update»; that look can be turned off. Licensed under the [GNU GPL v3](LICENSE).

| A click takes the window under the pointer; the magnifier shows single pixels and their colour | The words found in the picture, chosen as in an editor |
|---|---|
| ![A window lit up on a dimmed screen, a magnifier with the colour's code beside the pointer](docs/screenshots/choose.webp) | ![Lines of an invoice bright on a dimmed picture, some words chosen, a bar with Copy selected, As a table and Hide selected](docs/screenshots/text.webp) |

The magnifier and the light of windows can be turned off, the tray icon can be black and white:

<img src="docs/screenshots/settings.webp" width="660" alt="The settings: pages for keys, the picture, files, general and about; a small desktop shows what the magnifier and the highlighted window look like">

## Keys

While choosing an area:

| | |
|---|---|
| Take a window | click it |
| Take the whole screen | Enter |
| Take the last area again | R |
| Copy the colour under the pointer | C |
| Move by one pixel, by ten | arrows, Shift+arrows |
| Resize an area | Ctrl+arrows |

Then:

| Tool | Key | | Action | Key |
|---|---|---|---|---|
| Pick and move | V | | Copy and close | Ctrl+C, Enter, double click |
| Pencil | P | | Save to the folder | Ctrl+S |
| Highlighter | M | | Save as | Ctrl+Shift+S |
| Line | L | | Pin to the screen | Ctrl+P |
| Arrow | A | | Read the text | Ctrl+T |
| Rectangle | R | | Share | Ctrl+E |
| Circle | O | | Undo, redo | Ctrl+Z, Ctrl+Y |
| Text | T | | Delete the chosen drawing | Delete |
| Step number | N | | A step back, close | Esc or right click |
| Blur | B | | Colour, width | 1–6, mouse wheel |

Over the words found: drag to choose, Ctrl+A chooses all, Ctrl+C or Enter copies, Ctrl+R hides, the right button opens a menu, Esc goes back.

Shift keeps a square, a circle or an angle of 45°. A double click on a text opens it again.

A pinned picture is dragged by any place; the wheel resizes it, Ctrl+wheel makes it see-through, a double click closes it.

## Download

Installers are attached to the [GitHub releases](https://github.com/electronic-mars/oy-shot/releases). The installer is per-user and needs no administrator rights. It is not code-signed yet, so Windows SmartScreen will ask for confirmation on first start. After that the program updates itself from releases signed by its own key.

The interface is in English and Ukrainian.

## Build from source

Needs Rust 1.100 or newer with the MSVC tools and the Windows SDK; for the installer, Inno Setup 6.

```bash
cargo build --release
tools\build.cmd
```

The first makes `target\release\OYShot.exe`, the second also `dist\OYShot-X.Y.Z-setup.exe`. The checks are described in [docs/RELEASING.md](docs/RELEASING.md).

| File | What it does |
|---|---|
| `capture.rs` | the picture of all monitors, the list of windows |
| `overlay.rs`, `screen.rs` | choosing, tools and the bar as plain logic; its window and actions |
| `overlay/text.rs` | the words found in the area: choosing, copying, hiding |
| `notes.rs` | the drawings: kinds, hits, painting, blur |
| `gfx.rs`, `icons.rs` | Direct2D into memory, the palette, the signs |
| `output.rs` | PNG, JPEG, the clipboard, file names |
| `toast.rs`, `pin.rs`, `panel.rs` | the notice, the pinned picture, the settings |
| `menu.rs` | the menus and lists |
| `ocr.rs`, `share.rs` | reading text and sharing, both by Windows itself |
| `update.rs` | a newer version: looking, checking the signature, installing |
| `selftest.rs` | scenarios through the same calls as the mouse and the keys |

| Switch | What it does |
|---|---|
| `--tray` | starts without opening the settings |
| `--capture` | takes a picture at once; a copy already running does it |

## Ways to say thanks

OY Shot is free and made by one developer in their spare time. If it saves you time, there are a few ways to help it grow:

**[Ways to say thanks →](https://electronic-mars.github.io/#support)**

A star on GitHub, a bug report or an idea in the [issues](https://github.com/electronic-mars/oy-shot/issues) is thanks too.

From the same developer: [OY Player](https://github.com/electronic-mars/OY), a video player that also cuts and annotates.

## Third-party components

The icons are from Lucide; the Rust crates are listed with their licences in [THIRD-PARTY.md](THIRD-PARTY.md).
