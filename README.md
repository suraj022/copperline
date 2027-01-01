# Copperline

Schematic and circuit board design for Linux and Windows, with no sign-in. It
opens and saves EAGLE design files (`.sch`, `.brd`, `.lbr`).

Version 0.4: expect rough edges, and keep a copy of your designs. It is not
affiliated with or endorsed by Autodesk or SnapMagic. What changed in each
version is in the [changelog](CHANGELOG.md).

## What it does

- Schematic and board editors with routing, polygon pours, ratsnest, ERC and DRC,
  including live DRC while you work
- Library editor
- Comparing schematic and board, with fixes for what differs
- Design blocks that keep schematic and board layout together
- Manufacturing preview and Gerber, drill, parts list and placement files, as
  a zip or through your own `.cam` job
- 3D view and STEP export, with STEP models for parts
- Settings for the mouse, the look, new designs, backups and folders

When it starts, Copperline asks GitHub for the number of the latest release, to
tell you about updates. Nothing else is sent, and Settings can turn it off.

## Downloads

The Releases page has:

| System | Files |
|---|---|
| Debian, Ubuntu | `.deb` |
| Fedora, openSUSE | `.rpm` |
| Other Linux | `.AppImage`, or the plain program in `.tar.gz` |
| Windows | setup `.exe`, `.msi`, or the portable `.exe` |

The programs are not signed, so Windows may warn before running them. Windows
needs the WebView2 runtime, which recent versions already have.

The Windows build is new and has had less use than the Linux one.

## Building it

With Rust installed (and on Linux the WebKitGTK 4.1 and GTK 3 development
packages):

```sh
cargo install tauri-cli --version "^2" --locked
cargo test
cargo tauri build
```

## Licences

Third-party code and its licences are listed in [CREDITS.md](CREDITS.md).
