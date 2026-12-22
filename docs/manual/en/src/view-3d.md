# 3D view

Click `3D` in the header to switch.

![3D view (Field)](img/sample_field.png)

The view is a perspective camera looking at the origin. By default it sits at azimuth 0° (on the −y side), elevation 30° and distance 40 m.

## Controls

| Action | Result |
| --- | --- |
| Left-drag empty space | Orbit the camera (horizontal = azimuth, vertical = elevation) |
| Scroll / pinch | Change the distance (footer % is 50–400 %) |
| Double-click empty space | Reset the camera |
| Left-drag a source or Listener | Move on the horizontal plane at its height |
| Right-drag a source or Listener | Change its height |
| Click a badge | Toggle `ST` / `BI` |
| Alt during a drag | Disable `Snap` temporarily |

The 3D view has no width, depth or yaw handles; change those in `Top`. The selection is shared with `Top`.

## Field and Solid

Choose the drawing style with `Field` / `Solid` in the footer.

`Field` (default) draws the same disc markers as `Top`, in perspective. It shows stems down to the floor (z = 0), rings, fans, glow and the selected source's directivity outline.

`Solid` draws shaded solids.

![3D view (Solid)](img/sample_solid.png)

- Sources are horns whose mouths point in the facing direction, with number boxes above them. The selected source shows `L` / `R` letters.
- A muted source is grey and translucent, with an `M` left of its number.
- Listeners are tori (rings) with a `Listener k` name and an `ST` / `BI` badge.
- The floor has a grid at the `Snap` spacing, plus shadows and stems.
- Objects below z = 0 have a dashed outline.
- Glow and the directivity outline are not shown.

## Saved with the song

| Saved | Not saved |
| --- | --- |
| View mode (`Top` / `3D`) | `Top` zoom and pan |
| 3D camera | `Field` / `Solid` choice (opens as `Field`) |
| `Snap` on/off and grid | Selection |
