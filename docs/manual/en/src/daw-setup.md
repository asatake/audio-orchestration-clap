# Using it in a DAW

The plug-in has been verified in these hosts:

| Host | Format |
| --- | --- |
| Fender Studio Pro 8 (macOS and Windows) | CLAP / VST3 |
| Studio One 6 Artist | VST3 |

Studio One 6 does not support CLAP, so use the VST3 build there.

## Setting up tracks

1. Add `Orchestration Stage` as an instrument track. It is not registered as an effect, so it cannot be inserted on a Bus.
2. Route each source track to the plug-in's `Src 1`–`Src 32`, using the track's output or a send. `Src n` feeds source n.
3. In the editor, enable the sources you use with `Sources`.

A mono input feeds both left and right. MIDI is not used.

## Outputs

| Output | Content |
| --- | --- |
| `Listener 1` | The track's own output (main) |
| `Listener 2` / `Listener 3` | Separate channels that appear when you expand the instrument's outputs |

The output of a disabled Listener is silent. Each Listener's mix has its own mixer channel, so you can add effects and sends to it.

## Latency

All outputs have a fixed latency in both `ST` and `BI`. It is 128 + round(16 × fs / 48000) samples: 144 samples = 3.0 ms at 48 kHz. The plug-in reports it to the host, which compensates for it.
