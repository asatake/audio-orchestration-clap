# インストール

[Releases](https://github.com/asatake/audio-orchestration-clap/releases) から、使う形式の zip を 1 つ選んでダウンロードする。下のリンクは常に最新版を指す。

| OS | CLAP | VST3 |
| --- | --- | --- |
| macOS（Apple Silicon / Intel） | [OrchestrationStage-macos-clap.zip](https://github.com/asatake/audio-orchestration-clap/releases/latest/download/OrchestrationStage-macos-clap.zip) | [OrchestrationStage-macos-vst3.zip](https://github.com/asatake/audio-orchestration-clap/releases/latest/download/OrchestrationStage-macos-vst3.zip) |
| Windows（x64） | [OrchestrationStage-windows-clap.zip](https://github.com/asatake/audio-orchestration-clap/releases/latest/download/OrchestrationStage-windows-clap.zip) | [OrchestrationStage-windows-vst3.zip](https://github.com/asatake/audio-orchestration-clap/releases/latest/download/OrchestrationStage-windows-vst3.zip) |

zip にはプラグイン本体と、このマニュアルの PDF（日本語・英語）、`LICENSE`・`NOTICE`・`licenses/` が入っている。インストールの前に Studio Pro を終了しておく。

macOS 版は Apple の公証を受けていない（ad-hoc 署名のみ）。ブラウザでダウンロードしたものは隔離属性が付き、そのままでは DAW が読み込めないので、下の手順で外す。

## macOS: スクリプトで入れる

ターミナルで次を実行する（`clap` を `vst3` にすると VST3 版）。`~/Library/Audio/Plug-Ins/CLAP`（または `VST3`）に入る。

```sh
curl -fsSL https://raw.githubusercontent.com/asatake/audio-orchestration-clap/main/scripts/install.sh | sh -s -- clap
```

- 2 つ目の引数に `v0.1.0` のようなタグを渡すと、そのバージョンを入れる。ダウンロード済みの zip のパスを渡すと、その zip から入れる。
- スクリプトは古いバンドルを消してから新しいものを移し、隔離属性を外す。最後に、Studio Pro が再スキャンするようにバンドルの更新日時を新しくする。

## macOS: 手で入れる

1. zip を展開する（Safari は自動で展開することがある）。
2. Finder の「移動 > フォルダへ移動」で `~/Library/Audio/Plug-Ins/CLAP`（VST3 は `~/Library/Audio/Plug-Ins/VST3`）を開く。フォルダがなければ作る。
3. 古い `OrchestrationStage.clap` があれば先にゴミ箱へ入れてから、展開した `OrchestrationStage.clap` を移す。上書きコピーはしない。同じファイルに書き込むと macOS が古いコード署名の情報で検証し、読み込んだプロセス（Studio Pro のスキャナーを含む）を強制終了するためである。
4. Studio Pro を起動する前に、ターミナルで次を実行する。隔離属性が付いたまま起動するとスキャンに失敗し、以後読み込まれなくなる。そのときは下の「スキャンに失敗したとき」の手順に従う。

   ```sh
   xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/CLAP/OrchestrationStage.clap
   touch ~/Library/Audio/Plug-Ins/CLAP/OrchestrationStage.clap
   ```

## Windows: スクリプトで入れる

PowerShell を「管理者として実行」で開き、次を実行する（`clap` を `vst3` にすると VST3 版）。`C:\Program Files\Common Files\CLAP`（または `VST3`）に入る。Studio Pro が既定でスキャンするのはこのフォルダ。

```powershell
& ([scriptblock]::Create((Invoke-WebRequest -UseBasicParsing https://raw.githubusercontent.com/asatake/audio-orchestration-clap/main/scripts/install.ps1).Content)) -Format clap
```

`-Source v0.1.0` でバージョンを、`-Source <zip のパス>` でダウンロード済みの zip を指定できる。

## Windows: 手で入れる

1. zip を右クリックして「プロパティ」を開き、「許可する」にチェックを入れて OK を押してから展開する。
2. `OrchestrationStage.clap` を `C:\Program Files\Common Files\CLAP` に、VST3 は `OrchestrationStage.vst3` フォルダごと `C:\Program Files\Common Files\VST3` にコピーする。古いものがあれば先に消す。

## スキャンに失敗したとき（macOS）

スキャンに失敗したプラグインは `~/Library/Application Support/Fender/Studio Pro 8/Arm64/PluginBlocklist.settings` に登録され、以後読み込まれない。Studio Pro を終了した状態で、その `<Section>` を消してから起動し直す。

## アンインストール

インストール先の `OrchestrationStage.clap` または `OrchestrationStage.vst3` を消す。
