# Parameters

All parameters can be automated from the host. They are organised in the groups `Source n` (n = 1–32) and `Listener k` (k = 1–3), plus `Master`.

`Gain` and `Master` have no control in the editor; change them only from the host's parameter list.

## Source n

| Name | ID | Range | Default | Notes |
| --- | --- | --- | --- | --- |
| `On` | `son_n` | on / off | on only for n = 1 | |
| `Mute` | `smute_n` | on / off | off | While on, silent for every Listener |
| `X` | `sx_n` | −16 to 16 m | see below | |
| `Y` | `sy_n` | −16 to 16 m | see below | |
| `Z` | `sz_n` | −16 to 16 m | 0 | Height |
| `Width` | `sw_n` | 0.5 to 12 m | 1.5 | Width of the mouth |
| `Depth` | `sd_n` | 0.5 to 12 m | 1.5 | Display only; the sound does not change |
| `Yaw` | `syaw_n` | −180 to 180° | 0 | |
| `Gain` | `sgain_n` | −60 to +12 dB | 0 | |
| `Directivity` | `sdir_n` | 0 to 100 % | 0 | High frequencies only |

Default positions: source 1 is at (0, 4). Sources 2–32 are spread from −80° to +80° on two arcs of radius 5 m and 9 m around (0, 1).

## Listener k

| Name | ID | Range | Default | Notes |
| --- | --- | --- | --- | --- |
| `On` | `lon_k` | on / off | on only for k = 1 | |
| `X` | `lpx_k` | −16 to 16 m | 0 / −4 / 4 (k = 1 / 2 / 3) | |
| `Y` | `lpy_k` | −16 to 16 m | −4 | |
| `Z` | `lpz_k` | −16 to 16 m | 0 | |
| `Yaw` | `lyaw_k` | −180 to 180° | 0 | |
| `Binaural` | `lbin_k` | on / off | off | Off is `ST`, on is `BI` |

## Master

| Name | ID | Range | Default |
| --- | --- | --- | --- |
| `Master` | `master` | −60 to +12 dB | 0 |

## State saved with the song that is not a parameter

These are not automatable but are saved with the song.

| State | Content |
| --- | --- |
| View mode | `Top` / `3D` |
| 3D camera | Azimuth, elevation and distance |
| `Snap` | On/off |
| Grid | 0.25 / 0.5 / 1 / 2 m |
