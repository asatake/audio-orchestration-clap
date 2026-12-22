# The screen

![The screen](img/sample_top.png)

The screen has a header at the top, the canvas in the middle, the mute list below it and a footer at the bottom.

## Header

| Item | Description |
| --- | --- |
| Brand | Shown at the left edge |
| `Sources` | Changes the number of enabled sources (0–32) |
| `Listeners` | Changes the number of enabled Listeners (1–3) |
| `Snap` | Turns snapping on or off and sets the grid spacing (0.25 / 0.5 / 1 / 2 m; default 0.5 m, on) |
| `Top` / `3D` | Switches between the top view and the 3D view |

### Sources `+` / `-`

- `+`: Enables the lowest-numbered disabled source and selects it. It is placed on a free spot at least 1.5 m from the other sources and the Listeners, as close to (0, 4) as possible (snapped to the grid if `Snap` is on). Its height z and yaw are reset to 0 and it is unmuted; its width, depth, gain and directivity keep their previous values.
- `-`: Disables the selected source, or the highest-numbered source if none is selected. A disabled source keeps its settings.

### Listeners `+` / `-`

- `+`: Enables the lowest-numbered disabled Listener.
- `-`: Disables the highest-numbered Listener. At least one Listener always stays on.

## Canvas

The area where you place sources and Listeners. See [Top view](top-view.md) and [3D view](view-3d.md) for the controls.

## Mute list (`Mute`)

The numbers of the enabled sources are listed here. Click a number to silence that source for every Listener; an `M` appears above the number. Click again to unmute it.

- The selection does not change, so you can switch several sources in a row. The selected source's number has an orange frame.
- You can still move and turn a muted source on the stage.
- If the numbers do not fit the width, scroll to reach the rest.

## Footer

| Item | Description |
| --- | --- |
| `X` / `Y` / `Z` / `Yaw` | Position and facing of the selected object (read-only) |
| `Dir` | The source's directivity (shown only when a source is selected) |
| `-` / `%` / `+` | Zoom |
| `Reset view` | Returns `Top` to 100 % and centres it; in `3D`, returns the camera to its default position |
| `Field` / `Solid` | Drawing style of the 3D view (shown only in `3D`) |

When nothing is selected, the footer shows hints. `Dir` is hidden when the window is too narrow.

## Coordinate system

- Units are metres. On screen, x points right, y points up (away from the default Listener) and z is height.
- Positions are limited to ±16 m on x, y and z.
- Yaw is positive clockwise as seen from above.
- A Listener with yaw 0 faces +y.
- A source with yaw 0 has its mouth facing −y (towards the default Listener), with L at −x and R at +x.
