# Changelog

## 0.4.0

### New

**Checking**
- Live DRC: the board is checked after every change and while routing, and errors are striped where they are.
- Click an error on the board to see what is wrong and what to do, approve it or fix it. Approve or disapprove one or all at once.
- Thin traces, small via drills, airwires and traces at fault have a one-click fix.

**Editing and routing**
- A "Change" button: pick a setting and value, then click whatever should have it (also `CHANGE` in the command line).
- A button that moves a trace between pads or vias to another layer, adding and removing vias to keep it connected.
- An "Optimize" button that joins up traces and nets: pieces in one line, overlaps, small gaps, little steps and kinks. Drawings are left as they are.
- The rip up button offers one trace, connected copper or everything.
- An "Un-pour" button shows copper areas as outlines again (also `RIPUP @`).

**Updates**
- The title bar shows the version, and says when a newer one is out. It asks GitHub for the number of the latest release; Settings can turn that off. Versions before this one do not check.

### Changed

- Renaming a net in the schematic asks whether to rename only the piece picked or all of it.
- A routed trace is renamed in the schematic, not on the board.
- Pressing Esc while routing, or picking another tool, keeps the traces already laid.
- The board check is faster and no longer holds up the drawing.

### Fixed

- Your own keyboard shortcuts stopped working after a click on the drawing.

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
