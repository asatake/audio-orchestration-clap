# Top view

## What you see

- Sources are numbered orange discs.
- Listeners are cyan discs with a headphone icon. The badge below shows the number and mode, such as `L1 · ST` or `L2 · BI`. When the view is crowded the badge shrinks to `L2`; the selected one always keeps the full badge.
- The faint fan on a disc shows the facing direction (not range or gain).
- The glow around a source is its input level after its `Gain` (−60 to 0 dB).
- A muted source is grey with a red `M` mark at its upper right, and it does not glow.
- Distance rings are drawn every 2 m around the stage origin, labelled 4 / 8 / 12 / 16 m. They are not centred on a Listener.
- The selected source shows a thin orange directivity outline. It is a circle at 0 % and pinches towards the back as `Directivity` rises.
- Snap dots appear when `Snap` is on.

## Controls

| Action | Result |
| --- | --- |
| Left-drag an object's body | Move |
| Click | Select |
| Click empty space | Deselect |
| Click a Listener's badge | Toggle `ST` / `BI` |
| Drag the square `L` / `R` handle of the selected source | Change the width (symmetric, 0.5–12 m) |
| Drag the square `Back` handle of the selected source | Change the depth (0.5–12 m). Display only; the sound does not change |
| Drag the round handle in front of the selected source's mouth | Turn so the mouth points at the pointer (15° steps) |
| Drag the round handle in front of the selected Listener | Turn (15° steps) |
| Right-drag an object (body, handle or badge) | Change the height z (up = higher, ±16 m) |
| Scroll / pinch | Zoom at the pointer (100–600 %) |
| Left-drag empty background | Pan (only when zoomed in) |

- A label such as `z +2.50 m` appears during a right-drag and when you hover an object whose z is not 0.
- `Snap` applies to moving, resizing, height and yaw (15°). Hold Option / Alt during a drag to disable it temporarily. While moving, an orange tick marks the snap target.
- The footer `-` / `+` zoom by ×0.8 / ×1.25. `Reset view` returns to 100 % and centres the view.
- When the editor opens, the view frames the whole scene automatically (up to 220 %).
- There are no keyboard shortcuts.
- Every drag is one undo step and one automation gesture in the host.

## Mute (`M`)

Select a source and click `M` in the footer to silence it for every Listener; click again to unmute it. You can still move and turn a muted source.

## Directivity (`Dir`)

The `Dir` cell in the footer shows the source's `Directivity`. Drag it horizontally to change it by 0.5 % per pixel (0–100 %); double-click to reset it to 0 %. It is hidden when the window is too narrow. See [How it sounds](sound.md) for its effect.
