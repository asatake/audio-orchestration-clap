# Installation

Download one zip for the format you use from [Releases](https://github.com/asatake/audio-orchestration-clap/releases). The links below always point to the latest release.

| OS | CLAP | VST3 |
| --- | --- | --- |
| macOS (Apple Silicon / Intel) | [OrchestrationStage-macos-clap.zip](https://github.com/asatake/audio-orchestration-clap/releases/latest/download/OrchestrationStage-macos-clap.zip) | [OrchestrationStage-macos-vst3.zip](https://github.com/asatake/audio-orchestration-clap/releases/latest/download/OrchestrationStage-macos-vst3.zip) |
| Windows (x64) | [OrchestrationStage-windows-clap.zip](https://github.com/asatake/audio-orchestration-clap/releases/latest/download/OrchestrationStage-windows-clap.zip) | [OrchestrationStage-windows-vst3.zip](https://github.com/asatake/audio-orchestration-clap/releases/latest/download/OrchestrationStage-windows-vst3.zip) |

Each zip contains the plug-in, this manual as PDF (Japanese and English), `LICENSE`, `NOTICE` and `licenses/`. Quit Studio Pro before installing.

The macOS build is not notarized by Apple (ad-hoc signed only). Files downloaded in a browser carry a quarantine attribute, and the DAW cannot load them as they are. Remove it as described below.

## macOS: install with the script

Run the following in Terminal (replace `clap` with `vst3` for the VST3 build). The plug-in goes to `~/Library/Audio/Plug-Ins/CLAP` (or `VST3`).

```sh
curl -fsSL https://raw.githubusercontent.com/asatake/audio-orchestration-clap/main/scripts/install.sh | sh -s -- clap
```

- Pass a tag such as `v0.1.0` as the second argument to install that version. Pass the path of a downloaded zip to install from it.
- The script removes the old bundle, moves the new one in, removes the quarantine attribute and refreshes the bundle's modification time so that Studio Pro rescans it.

## macOS: install by hand

1. Unzip the file (Safari may do this automatically).
2. In Finder, choose Go > Go to Folder and open `~/Library/Audio/Plug-Ins/CLAP` (`~/Library/Audio/Plug-Ins/VST3` for VST3). Create the folder if it does not exist.
3. If an old `OrchestrationStage.clap` exists, move it to the Trash first, then move the new `OrchestrationStage.clap` in. Do not copy over the existing bundle: writing into the same files makes macOS verify them against the old code signature and kill the process that loaded them, including Studio Pro's scanner.
4. Before starting Studio Pro, run the following in Terminal. If Studio Pro starts with the quarantine attribute still set, the scan fails and the plug-in is never loaded again (see "When the scan fails" below).

   ```sh
   xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/CLAP/OrchestrationStage.clap
   touch ~/Library/Audio/Plug-Ins/CLAP/OrchestrationStage.clap
   ```

## Windows: install with the script

Open PowerShell with "Run as administrator" and run the following (replace `clap` with `vst3` for the VST3 build). The plug-in goes to `C:\Program Files\Common Files\CLAP` (or `VST3`), which is the folder Studio Pro scans by default.

```powershell
& ([scriptblock]::Create((Invoke-WebRequest -UseBasicParsing https://raw.githubusercontent.com/asatake/audio-orchestration-clap/main/scripts/install.ps1).Content)) -Format clap
```

Use `-Source v0.1.0` to pick a version, or `-Source <path to zip>` to install from a downloaded zip.

## Windows: install by hand

1. Right-click the zip, open Properties, check "Unblock", click OK, then unzip it.
2. Copy `OrchestrationStage.clap` to `C:\Program Files\Common Files\CLAP`. For VST3, copy the whole `OrchestrationStage.vst3` folder to `C:\Program Files\Common Files\VST3`. Delete any older copy first.

## When the scan fails (macOS)

A plug-in whose scan fails is registered in `~/Library/Application Support/Fender/Studio Pro 8/Arm64/PluginBlocklist.settings` and is not loaded again. With Studio Pro quit, delete its `<Section>` from that file and start Studio Pro again.

## Uninstall

Delete `OrchestrationStage.clap` or `OrchestrationStage.vst3` from the install folder.
