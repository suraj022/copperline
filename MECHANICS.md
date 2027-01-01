# Rules and numbers behind Copperline

What the rebuild follows, and where each item came from. "Function 0x…" and
"data 0x…" are addresses in the original program. "Estimated" means it was not
recovered and was chosen by judgement.

## File format

- Schematics, boards and libraries are the original's XML (version 6 and later),
  as described by `doc/eagle.dtd` in the install. The older binary files are not read.
- Anything the rebuild does not understand is kept and written back.
- Saving keeps the previous file as `name.s#1` / `name.b#1` (estimated).
- Internal resolution of the original: 1/320000 mm (function 0xba640a).

## Geometry

- Rotation text such as `MR270`: rotate first, then mirror about the vertical
  axis. Confirmed by the sample projects: with this order every connection in
  five of them comes out as stored.
- On a schematic, lettering on a mirrored part stays readable; on a board,
  underside lettering is mirrored (the sample PDF printouts and boards).
- Lettering is never upside down unless marked "spin".

## Defaults (function 0xba640a, data 0x1b19ee0–0x1b19f2a)

| Item | Value |
| --- | --- |
| Net wire width | 0.1524 mm (6 mil) |
| Bus width | 0.762 mm (30 mil) |
| Snap distance for routing | 0.508 mm (20 mil) |

The same block also holds a selection radius factor (0.02), a catch factor
(0.05) and minimum on-screen text and grid sizes; the rebuild does not use them.

Preset track widths follow the table near data 0x1b19e24. Layer colours follow
the palette at data 0x1b16e60 (the original's dark background).

## Design rules (parsed by function 0xd86b84; values from `default.dru`)

| Rule | Value |
| --- | --- |
| Clearance, wire/pad/via/surface pad | 6 mil |
| Copper to board edge | 40 mil |
| Hole to hole | 6 mil |
| Smallest width | 6 mil |
| Smallest drill | 0.35 mm |
| Ring as a share of drill | 0.25 |
| Pad ring limits | 10 – 20 mil |
| Via ring limits | 8 – 20 mil |
| Solder mask opening | 4 mil |
| Thermal gap | 10 mil |

A board's own `designrules` override these.

- Ring = share × drill, held between the two limits (estimated: the code that
  computes it was not found). Diameter = drill + 2 × ring, or the stored
  diameter if that is larger.

## Schematic behaviour

- Drawing grid 0.1 inch (sample schematics).
- A net takes the name of a supply symbol on it first, then a name you gave it,
  then `N$1`, `N$2`, …
- A part with a supply pin that is not drawn joins the net named after the pin.
- Pin lengths: point 0, short 2.54, middle 5.08, long 7.62 mm (estimated).
- Junction dot diameter 1.016 mm (estimated). Pin name and pad number lettering
  size (estimated).
- Electrical check messages follow the wording table at data 0x1b17510–0x1b176e0.
  Which conditions raise each one is inferred from the wording (estimated).

## Board behaviour

- Every change to the schematic is carried to the board.
- Airwires are the shortest tree joining the separate pieces of each signal,
  on layer 19.
- Poured areas keep the rule or net-class clearance from other signals and
  connect their own pads with thermal spokes.
- From the command reference `bin/eagle_en.htm` (POLYGON): a polygon shows as a
  dotted outline until RATSNEST calculates it; RIPUP returns it to an outline;
  CHANGE recalculates one already showing. With Orphans off (the default),
  pieces touching no other object of the signal are removed, unless the signal
  has polygons only; output (print, factory files) calculates every polygon.
- Manufacturing preview: colours are those stored in `<mfgpreviewcolors>` of
  the example boards (mask `0xC8008000`, silkscreen `#FEFEFE`, copper
  `#FFBF00`, substrate `#786E46`, background `#282828`), and changes are saved
  there. The shapes are those of the factory files. Extra colour choices and
  the 80% mask opacity are estimated.
- From the same page: polygons of rank 1 to 6 are poured in that order and cut
  out of those after them (default rank 1); same-rank polygons of different
  signals are left to the design rule check; cutout polygons and the restrict
  layers remove poured copper; a thermal spoke is half the pad drill (half the
  SMD's short side) wide, between one and two polygon widths; hatch lines are
  50 mil apart unless set.
- The rebuild's choices: moving or reshaping a polygon returns it to an outline;
  moving other things leaves the calculated copper as it was until the next
  Ratsnest; the gap between ranked polygons is the largest of isolate, wire
  clearance and net class clearance; curves of clearances use 16 sides, drawn
  outside the true circle.
- Design check names follow the table at data 0x1b17470–0x1b174f8. The geometry
  tests behind them are the rebuild's own.
- Defaults of the original, stated by the person who used it (2026-12-25): a
  new board is 100 × 100 mm (it can be made larger) with a 1.27 mm grid; track
  width 0.1524 mm; via drill 0.3 mm; junction dots and pin lettering 0.6 mm.
  The default design rules ask for at least 0.35 mm drills, so a 0.3 mm via on
  a new board is reported by the check until that rule is lowered.

## Controls

- Double-click ends a wire or route and space changes layer while routing (the
  program's mouse hints). Right-click closes a copper area (string at 0x13c8748).
- Right-click rotates and middle-click mirrors while placing (estimated).

## Commands and library editor

- The command list and typed syntax follow the reference in `bin/eagle_en.htm`
  (command, options, `(x y)` in the grid unit, `;`, `#` comments). Only the
  forms listed in `src/script.rs` are accepted.
- Right-click opens a menu when nothing is being placed or carried.
- Module block ports reach 5.08 mm past the block's edge (wire ends in
  `examples/ngspice/Digital/adder.sch`).
- Library drawing grid: symbols 0.1 inch, footprints 0.025 inch (the second
  estimated).
- Smash, split, miter, align, fan-out and length tuning work as the reference
  describes them; the exact geometry (fold pitch, via placement) is the
  rebuild's own (estimated).
- Design rule files are read and written as `name = value` lines.

Not rebuilt: the ULP programming language, simulation, cloud
libraries, editing the inside of a module, differential-pair and multi-signal
routing, and reading the old binary file format.

## Factory files

- Gerber RS-274X in mm and Excellon drill; which layers go into each file
  follows `examples/cam/examples/example_2_layer.cam`.
- A JSON `.cam` job can be followed instead: its own file names, layers, drill
  split and parts lists are used. Drawing (PDF) outputs, mirrored, rotated,
  offset and negative outputs, and inner layers the board lacks are left out.

## Lettering and copper areas, matched to the original's factory files

- A letter's ink, pen included, is exactly the text height tall.
- Letters have their own widths, in ninths of the height: 0.5 for dots, colons
  and `i`; 1.5 `l`; 1 for `I 1 ( ) [ ] " j`; 2 `f r t { }`; 3 `C E F J L`;
  6 `A M m w @`; 7 `W`; 5 for other capitals, digits and `_ & # % Ω`; 4 for the
  rest. The gap between letters is 2/9 and a space is 0.6 of the height.
- A solid copper area does not squeeze through a gap narrower than its line
  width; what that cuts off is treated as a loose island.

## The rebuild's own choices (not from the original)

- Auto-router: a two-layer grid search, shortest connections first. Via cost of
  8 grid steps matches the `cfVia` setting stored in sample boards; the other
  costs and the 90-second limit are estimated. It is not the original's router.
- Mounting hole 3.2 mm, routing grid 0.254 mm (both estimated).
- The starter parts, the part maker, the lettering font and the icons are original.

## 3D view and STEP export

Every value here is an estimate of ordinary practice, not taken from the
original program. Design files carry no part heights; a part's HEIGHT attribute
(in mm) replaces the estimate. A part's footprint comes from its drawing on the
documentation layer, else the silkscreen, else its pads. A footprint that
surrounds three or more other parts is shown only as its pin rows (pins within
3 mm of each other). Logos, fiducials, test points, mounting holes and parts
marked not to be fitted get no block. Holes under 0.5 mm are left out of the
board solid.

| Value | Estimate |
|---|---|
| board thickness | 1.6 mm |
| part height: 0201 chip | 0.3 mm |
| part height: 0402 chip | 0.35 mm |
| part height: 0603 chip | 0.45 mm |
| part height: 0805 and 1206 chip | 0.6 mm |
| part height: 1210 chip | 0.9 mm |
| part height: through-hole resistor | 2.5 mm |
| part height: surface-mount integrated circuit | 1.5 mm |
| part height: through-hole integrated circuit | 4.0 mm |
| part height: surface-mount connector | 3.0 mm |
| part height: through-hole connector and pin row | 8.5 mm |
| part height: switch or button | 4.0 mm |
| part height: other surface-mount part | 1.5 mm |
| part height: other through-hole part | 5.0 mm |

The STEP file carries the outer faces' copper as flat coloured faces (not
solids, which made the file several times larger) 0.035 mm off the board, one
component each for the top and bottom traces and pads: traces, solid pours and
drawn copper under the solder mask, and bare pads where the mask is open. The
shapes are those of the factory files, kept inside the outline and out of the
holes. Hatched pours are left out: on the person's board they made the file
hundreds of megabytes. Inner layers and lettering are not written. Colours are
the board's preview colours, the solder mask counting for 0.8.

## Autodesk 3D models

A part records its 3D package as `urn:adsk.eagle:package:{id}/{version}`
(seen in the original's example boards). The original program fetched package
exports from library.io and had whole-board STEP files made by an Autodesk
service. This app instead fetches one STEP model per package the way the
library.io website does, after the person signs in on Autodesk's page:

1. sign in: `actions/login?tenant=circuits&redirect=.../checkLoginSuccess`
2. `packages/{id}/versions/{version}/colabDoc?datamodel_version=9` gives
   `body.model3d.assetId`
3. `3dmodels/{assetId}/model/status` until `complete`
4. `3dmodels/{assetId}/model` is the STEP file

The public search's results name `3dmodels/{id}/step` as a model's STEP file
(`model3d`, with `stepStatus`; seen 2026-12-25). So the app tries `model` and
then `step`, at once and again when the status says ready, waiting only while
the status is neither ready, `failed` nor `conflict`. If neither gives a STEP file, the
message says what the status and each address answered.

On a lapsed session: POST `actions/login/oauthtoken`, else
`actions/refreshToken` and try again. Source for all of these: library.io's
public page code, read 2026-12-24. The person has since downloaded models this
way with their own account.

The return page (`/checkLoginSuccess`) at once moves on to the person's
libraries page (same source), so the app does not watch for that address: once
the window is back on library.io it asks `actions/userUsageInfoFromSession`
until that answers 200. A 401 for one model while that still answers means the
account may not have that model, not that the person is signed out.

Each model's origin sits on the footprint origin, on the board surface, with Z
pointing away from the board. Confirmed 2026-12-24: the person reports that the
exported STEP shows the correct models, and their downloaded models sit on
their footprints in the 3D view.

## Net class clearances and footprint copper

Clearances between net classes are a table: a class stores its clearance to
itself and to lower-numbered classes only (the original's messages, "A net class
can only store clearances to other net classes with lower numbers" and "Net
class %3 contains only the clearances to net classes 0..%3"). The check, the
polygon pours and the autorouter use the entry for the two signals' classes.
Estimate: a class's clearance to itself (all the simple dialog column stores)
is also kept against other classes, as this app did before.

Estimate: copper drawn in a footprint that touches the pads of one signal is
part of that signal in the board check, so its own trace may cross it. Drawn
copper touching two signals is still reported.

## Holes in the 3D board

The 3D view and STEP export cut every hole that goes right through: pads and
vias from layer 1 to 16 (lined with copper), and mounting holes (bare). Holes
that overlap become one opening and holes on the edge bite into it. A closed
outline on layer 46 (Milling, named so in the original's layer list) is cut out
too. Blind and buried vias, and single milled lines that enclose nothing, are
not cut.

A part's model can be replaced or removed and then moved and turned (X, then Y,
then Z, in the footprint's own space). This is this app's own feature: the
choice is kept per footprint and library, not in the design file. Choices and
added STEP files sit in the config folder (`models3d`); Autodesk downloads stay
with the program's data.

Not every public model has a STEP file: a search result without a `model3d`
field has only a Fusion drawing or a failed translation (228 sample results
from six searches, 2026-12-25). The person got status `conflict` and 404 from
both addresses for one "usb c" result. The search shows only results that have
`model3d`.

A model can also be picked from library.io's public search,
`explore/3dmodels?q={words}&start={n}&rows={n}`, which answers without a
sign-in and gives each model's number, name and maker, with a picture at
`explore/3dmodels/{id}/thumbnail`. It is downloaded signed in, by steps 3 and 4
above, with that number. Estimate to confirm: that number is the same kind as a
package's `assetId`. On 2026-12-25 the person got "still preparing" from a real
sign-in (most likely from a search result), which led to also trying `step`; not
yet confirmed to work with their account.

## Dragging traces and polygons, and routing by hand

From the original's command reference (`bin/eagle_en.htm`, read 2026-12-25):

- MOVE has three ways of treating wires: preserve angles, free, and disconnect.
  Ends of tracks connected to a part cannot be moved on their own.
- MOVE takes a polygon's edge or corner like a wire segment; Shift takes the
  whole polygon. SPLIT adds a corner; DELETE removes one, and a polygon down to
  three corners goes altogether. Polygon fill is solid, hatch or cutout; rank is
  1 to 6; hatch spacing defaults to 50 mil.
- ROUTE's obstacle modes are ignore, walk around (the usual one) and push;
  it can remove the loop a new route makes, takes width and drill from the net
  class, steps back with Backspace and completes to the airwire's end with Enter.

How this app does them (its own choices, to be checked against the original):

- Keep angles: a wire dragged by its middle slides square to itself while the
  runs next to it lengthen or shorten along their own directions; an end on a
  pad or via gets a new 45 degree piece (90 degrees in the schematic). The slide
  stops where the shape would fold over. Taking hold within the pointer's reach
  (7 screen pixels) of a loose end or joint moves the joint, re-laying both
  runs at 45 degree steps.
- A moved part's traces are laid again as a straight and a slanted run; net
  wires as a step half way, never putting a corner on a pin or another wire end.
- A polygon side keeps its neighbours' angles the same way; a corner moves
  freely. Ctrl-drag on a side or wire bends it into an arc.
- Walking around searches a grid of half the track width (at least 0.127 mm)
  within 8 to 30 mm of the two points, then pulls the way tight. It does not add
  vias and does not push other traces.
- The old trace is removed only when it is a plain run with no branch or pad
  between the two ends of the new one.
- A run dragged nearly into line with a parallel run of its trace, or with the
  pad it leads to, snaps into line (within the trace's width, or the pointer's
  reach up to 0.5 mm). Pieces that then carry straight on from each other become
  one, also after laying a route.
- While routing, one airwire runs from the pointer to the nearest part of the
  signal not yet joined.
- Space while routing spawns a via to the next layer under the pointer. It
  follows the pointer and nothing is placed until a left click, which lays the
  trace to it, puts the via there and carries on from it on the new layer.
- The carried via snaps to a connect point (a pad, via or trace end of the part
  of the signal not yet joined) from three times the click reach away. A click
  there finishes the route; a through-hole pad or via there gets no second via.
- A highlight fades the rest of the drawing (by 0.7) and leaves the view where
  it is.
- A width or drill picked by hand is kept: for the net class that set it, or as
  the size for all routing.

Not built: push routing, differential pairs, routing several signals at once,
and the slice tool.

## Models from SnapEDA

This app's own feature, not the original's. SnapEDA's (SnapMagic's) terms,
read 2026-12-25 at `snapeda.com/about/terms/`, forbid automated access without
written permission, and their search API is by request, so nothing is fetched by
the program: the person uses the site in a window of its own (or their browser),
and a STEP file, or a zip holding one, downloaded there is put on the chosen
part's footprint. Tried with a stand-in page on this computer, not with SnapEDA
itself.

Asked for by the person on 2026-12-25 and done this way: the pointer snaps to
the centre of a pad or via anywhere over it, and to a trace's end nearby (only
the routed signal's once a route is started; Alt turns it off). Space goes to
the board's next copper layer, round from the last to the first, with a via at
the pointer; pressing again before the next click only changes the layer that
via leads to, and coming back to the first removes it. The via is drawn at the
size the design rules give its drill. Right-click goes first between the 45
degree run at the pointer and at the start, then the square and straight shapes.

The site's 3D button sends the page to a `.STEP` address on its storage server
(seen on 2026-12-25 in the files its window had cached, after the person got
nothing on downloading). Such a response can come without being marked as a
download, which the web view drops silently, so the window saves any model,
archive or unshowable file the page goes to.

## Settings

The original keeps these under Options: User interface (backgrounds, cursor,
mouse wheel zoom, where 0 turns it off and the sign gives the direction), Set
(SNAP_LENGTH 20 mil, WIRE_BEND @ to choose the bends a right-click goes
through, selection distance), Backup (9 earlier copies as `.s#1`..`.s#9`, a
safety copy every 5 minutes as `.s##`) and Directories. Source for all of
these: `bin/eagle_en.htm`. The settings page carries the ones this app can act
on; its own choices for wheel zoom, pinch speed, click reach (the original
uses a share of the view) and grid spacing (the original hides a grid finer
than 5 px, this one thins it) are estimates.

## Live DRC and error approval

From the original (manual, "Live Design Rule Check" and "The DRC Errors
Window"; `doc/UPDATE_en.txt`; setting `Option.LiveDrc`): after a change, such
as moving a part, and while routing, the board is checked by itself, the errors
list is updated and error areas are drawn on the board. Their size says roughly
by how much a limit is missed. They are never printed or exported. An error can
be approved (it leaves the board and moves to an Approved branch), disapproved,
or all approved at once after a question; approving marks the file as changed.
Un-pouring is RIPUP on a polygon, or `RIPUP @` (all) and `RIPUP @ GND` (one
signal): polygons go back to outlines until Ratsnest.

The rebuild's own choices: Live DRC starts on (the original's default is not
known); areas are slanted stripes, at least 16 px across, of an estimated size;
airwires are listed but not striped; marks update when a drag is dropped, not
during it; while routing only the new copper's width, drill, clearance, board
edge and forbidden areas are checked, and drill-to-drill distance waits for the
full check. "Fix" is an addition: it widens a thin trace or enlarges a small via
drill to the rules' minimum, or starts routing an airwire.

Clicking an error on the drawing (with the Select tool) opens a card beside it:
what is wrong, the measured values and layer, what to do, Approve, and a fix
where there is one, including ripping up the trace at fault. The card is the
rebuild's own; the original works from its errors window.

In the schematic, findings are ringed, and checked again after a change once
ERC has been run. A difference between schematic and board has no place, so no
mark.

## Design blocks

The original says a design block may hold a board and a schematic and pastes all
of it that the open design can take; settings such as design rules stay those of
the open drawing; the board part of one placed from the schematic goes below the
existing content, and placed from the board its schematic is added on new
sheets. Source: `bin/eagle_en.htm` (PASTE, pasting a design block).

The rebuild gathers both sides from a selection made on either one: the chosen
parts, nets that run only between them (power symbols come too), and traces that
reach their pads and no others. A chosen pin whose net also runs to parts left
behind keeps that net name on a 5.08 mm stub (estimated). Parts that clash are
renumbered, numbered nets get new numbers, named nets join those of the same
name. One undo removes both sides. Differences: pieces from several sheets go
onto one sheet, and the gap of 10.16 mm below the board is an estimate. Blocks
are this app's own `.block` files, not the original's `.dbl`.

## Forward and back annotation check

In the original a board and schematic must hold equivalent parts and nets. An
element with no pads, or with pads none of which is connected, is tolerated, as
are signals that reach no pad. It only reports differences; they are put right by
hand (NAME, VALUE, PINSWAP, REPLACE), and while there are any, annotation is off.
On the board, deleting an airwire, adding a part with pads and SIGNAL are refused
while the schematic is loaded. Source: `bin/eagle_en.htm` (Forward&Back
Annotation, Consistency Check).

The rebuild compares both ways by those rules and, unlike the original, offers
fixes: one difference at a time or all from one side, each as one undo step. A
part recognised under another name (same package, value and connections, with
only one candidate) is renamed rather than replaced. Where only one side can be
trusted to be changed safely, only that fix is offered. Renaming a signal on the
board renames its net; a part given another package keeps its place. A pair
that does not match shows the list when opened, and changes are still carried
across (the original would switch that off).


## SMD pad corners

A pad's corner radius is a share (0 to 1) of half its shorter side. The board's
rules hold the share (`srRoundness`) with a smallest and largest radius
(`srMinRoundness`, `srMaxRoundness`); the names and the 0 to 1 scale are the
original's. How the three combine is **not confirmed**: the rebuild applies them
only when the share is above 0, keeps the radius within the limits (a largest of
0 means no limit), and never makes a pad less round than its part drew it.

The slider in the Properties panel gives every SMD pad exactly its share. That
is marked by `srExactRoundness`, a setting of the rebuild's own; the original
ignores it and so keeps any pad its part drew rounder. "Back to each part's own"
sets the share and limits to 0. Copper, solder mask, paste, checks, preview and
3D all use the same radius.


## Change, and moving a trace to another layer

From the original (help, "CHANGE"): a setting and its value are picked from a
menu, then each object clicked takes it; a group gets it at once. Settings
include layer, width, line style, text size, ratio, font, alignment, drill,
diameter, shape, net class, package, technology and the polygon settings. In the
rebuild a selection made beforehand takes the value at once, and "Other…" takes
a typed value. The lists of ready-made sizes are the rebuild's own.

Moving a trace to another layer as one click is the rebuild's own tool; the
original does it with CHANGE LAYER, piece by piece. A trace here is the pieces
on one layer joined without a via or pad between them (Shift-click takes one
piece). Vias are added where it then has to reach copper on another layer, and
removed where they join nothing any more, unless a copper area on another layer
still uses them. Through-hole pads need none. At a surface pad a short piece
stays on the pad's layer so the via stands clear of the pad by the rules'
via-to-SMD distance (`mdSmdVia`); where there is no room, the via goes on the
pad and the message says so. The tool does not reroute: a new crossing shows up
as a check error.


## Renaming nets and traces

A net in several places asks, in the schematic, whether only the segment picked
or every one takes the new name (the original also offers "every segment on this
sheet", left out here). The board follows: pads on a renamed segment move to the
new signal, and copper already laid stays with the old one.

The person's rule for this rebuild: on the board, a signal with traces that the
schematic also has is not renamed there; the panel says so and opens the
schematic. Unrouted signals, signals only the board has, boards without a
schematic, and everything that is not a signal name are renamed on the board.
(The original lets a routed signal be renamed on the board.)


## Optimize

From the original (help, "OPTIMIZE"): wire segments that lie in one straight
line are joined into one. Running `OPTIMIZE;` in a script does just that here.

The toolbar button is the rebuild's own and goes further, on the selected lines
or everything, but only on electrical layers (copper 1 to 16 and nets): pieces lying over each other become one; a loose end that nearly
touches an end, pad or pin is moved onto it; a small step or kink is taken out,
moving a parallel piece over so that 0/45/90 degree angles stay, and only
between points that cannot move does a piece end up a few degrees off. Lines
never leave their pads, vias or junctions, and a new copper piece that would
break a clearance is not made. Drawings (silkscreen, outline, documentation)
are left as drawn; copper lines outside any signal are joined, never reshaped.
The distance that counts as "nearly" is a setting (0.254 mm to start with).


## Rip up

The rebuild's own menu (the original's RIPUP takes a segment per click, or a
signal by name): "one trace" takes the pieces on one layer between pads and
vias (Shift-click takes one straight piece), "connected copper" everything
touching it or joined through its pads and vias, "everything" all traces and
vias after a question. Copper areas stay. A via left without any trace goes
too, unless a copper area of the signal covers it.
