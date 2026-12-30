# Changelog

## 0.3.0

### New

- "Save as a zip…" packs the factory files into one zip.
- Run a CAM job (`.cam`) from your project into a zip, with the job's own file names. Jobs in the old style from before version 9, PDF drawings, mirrored, rotated, shifted or negative outputs, and layers the board does not have are not made.
- The airwire follows the pointer while you route.
- An "Airwires" button updates airwires without pouring the copper again.
- A corner roundness slider for all SMD pads, with a live preview.

### Changed

- Space while routing puts a via under the pointer, placed only when you click. It snaps to connect points.
- Routing settings you choose are remembered, with width and drill also kept per net class.
- Traces brought nearly into line snap into place and merge into one.
- Highlighting dims everything else and no longer moves the view.
- The 3D window shows its progress while it loads package models.
- Lettering and solid copper areas are closer to the original's factory files. Export again any factory files you have not sent yet.

### Fixed

- Moving or aligning a group moved smashed names and values twice as far.
- The letter "B" looked unfinished.
- Pad and track names could turn back into solid black boxes after updating airwires. This has not yet been confirmed on an affected computer.

## 0.2.0

### New

- Schematic and board check (forward and back annotation), with fixes for what differs and a status bar indicator.
- ERC and DRC findings are marked on the drawing.
- Design blocks keep schematic and board layout together.

### Changed

- Renaming a signal on the board renames its net in the schematic.
- Changing a part's package in the schematic keeps its place on the board.
- Pasting pieces of one unnamed net keeps them as one net.

### Fixed

- Inserting a design block did nothing or reported that nothing had been copied.
- Pasting or inserting parts from a managed library could lose a device.
- Pad and track names could show as solid black boxes.

## 0.1.0

First release: schematic, board and library editors, routing, polygon pours, ERC and DRC, manufacturing preview and factory files, 3D view and STEP export, for Linux and Windows.
