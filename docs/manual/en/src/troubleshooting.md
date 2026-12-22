# Troubleshooting

## The plug-in is not found / the scan fails (macOS)

If the quarantine attribute is still set, the scan fails and the plug-in is never loaded again. Remove the attribute as described in [Installation](installation.md), then delete the plug-in's `<Section>` from the blocklist as described under "When the scan fails".

## I cannot insert it on a Bus

`Orchestration Stage` is an instrument; it is not registered as an effect. Add it as an instrument track.

## The `Listener 2` / `Listener 3` output is missing

- Expand the instrument's outputs.
- Make sure that Listener is enabled (raise the `Listeners` count). The output of a disabled Listener is silent.

## There is no sound

- Is the source enabled (the `Sources` count, or `On`)?
- Is the source muted (an `M` next to its number)?
- Is the source track routed to the right `Src n`?
- Is the Listener enabled?
- Is the source far away? Beyond 8 m it gets quieter with distance.

## `BI` sounds odd on speakers

`BI` is meant for headphones. Use `ST` on speakers.

## `Directivity` seems to do nothing

Directivity affects only high frequencies, and only Listeners that are off the mouth's axis. A Listener directly in front, and the low frequencies, are unchanged.
