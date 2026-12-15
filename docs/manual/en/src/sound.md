# How it sounds

## Sources

A source's mouth has two ends: the left input sits at the `L` end and the right input at the `R` end (±width / 2 from the centre of the mouth). Each end is rendered as a point source.

## Distance gain

The gain is 8 / max(r, 8), where r is the 3D distance from the Listener to the centre of the source.

- Within 8 m there is no change.
- Beyond 8 m the level drops by 6 dB per doubling of distance.
- A source never gets louder than the original.
- There is no delay, Doppler effect, reverb or air absorption.

The default source 1 (0, 4) and Listener 1 (0, −4) are exactly 8 m apart (0 dB).

## ST (stereo)

Each end is panned between left and right with a constant-power pan, according to its azimuth relative to the Listener's facing.

- A source behind the Listener is folded to the mirror position in front.
- Height affects only the distance.
- Wider and closer sources sound wider; a source seen edge-on sounds narrow.

## BI (binaural)

Each end is convolved with an HRTF for its direction (azimuth, and elevation from the height difference). Front/back and up/down are audible. Use headphones. The dataset is the KU100 of SADIE II; see [License and credits](credits.md).

## Directivity

Directivity affects only high frequencies (corner around 1.5 kHz). The attenuation in dB is:

> Directivity × 20 × (1 − cos β) / 2

β is the angle between the mouth axis and the Listener, including height. At 100 % the attenuation is about −10 dB at 90° and −20 dB directly behind. Low frequencies and the overall loudness are unchanged. It applies in both `ST` and `BI`.

## Gain

The per-source `Gain` and `Master` both range from −60 to +12 dB.
