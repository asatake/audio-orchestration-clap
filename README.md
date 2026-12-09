# audio-orchestration-clap

DAW 上の複数のオーディオ入力を上から見た平面に配置し、最大 3 か所の聴取位置（Listener）ごとのステレオミックスを出力するプラグイン群。Rust と [nice-plug](https://codeberg.org/RustAudio/nice-plug) で CLAP と VST3 を出力する。設計は [docs/design.md](docs/design.md)、同梱している修正版クレートは [vendor/README.md](vendor/README.md) を参照。

## Orchestration Stage

上から見た平面上に最大 32 個のステレオ音源を置き、最大 3 か所の聴取位置（Listener）ごとのステレオミックスを別出力へ出す CLAP / VST3 プラグイン（名称は仮）。設計は [docs/design.md](docs/design.md)、計算部は `crates/stage_core`、プラグイン本体は `plugins/orchestration_stage`。

音源と Listener は平面上の位置（x, y ∈ [-16, 16] m）に加えて高さ（z ∈ [-16, 16] m）と水平方向の向きを持つ。ステレオでは前後を区別できないため、後方の音源は前方の鏡像の位置に聞こえる。

バイノーラル用の HRTF は SADIE II（Apache-2.0、[NOTICE](NOTICE) 参照）から変換したデータを埋め込んでいる。作り直すときは [Zenodo](https://zenodo.org/records/12092466) の `D1_HRIR_SOFA.zip` を展開し、`cargo xtask hrtf <SOFA ファイル>` を実行する（`D1_48K_24bit_256tap_FIR_SOFA.sofa` を使う）。

### ダウンロードとインストール

[Releases](https://github.com/asatake/audio-orchestration-clap/releases) から、使う形式の zip を 1 つ選んでダウンロードする。下のリンクは常に最新版を指す。

| OS | CLAP | VST3 |
| --- | --- | --- |
| macOS（Apple Silicon / Intel） | [OrchestrationStage-macos-clap.zip](https://github.com/asatake/audio-orchestration-clap/releases/latest/download/OrchestrationStage-macos-clap.zip) | [OrchestrationStage-macos-vst3.zip](https://github.com/asatake/audio-orchestration-clap/releases/latest/download/OrchestrationStage-macos-vst3.zip) |
| Windows（x64） | [OrchestrationStage-windows-clap.zip](https://github.com/asatake/audio-orchestration-clap/releases/latest/download/OrchestrationStage-windows-clap.zip) | [OrchestrationStage-windows-vst3.zip](https://github.com/asatake/audio-orchestration-clap/releases/latest/download/OrchestrationStage-windows-vst3.zip) |

zip にはプラグイン本体と、`LICENSE`・`NOTICE`・`licenses/` が入っている。インストールの前に Studio Pro を終了しておく。

macOS 版は Apple の公証を受けていない（ad-hoc 署名のみ）。ブラウザでダウンロードしたものは隔離属性が付き、そのままでは DAW が読み込めないので、下の手順で外す。Windows 版は Studio Pro での動作を確認していない。

#### macOS: スクリプトで入れる

ターミナルで次を実行する（`clap` を `vst3` にすると VST3 版）。`~/Library/Audio/Plug-Ins/CLAP`（または `VST3`）に入る。

```sh
curl -fsSL https://raw.githubusercontent.com/asatake/audio-orchestration-clap/main/scripts/install.sh | sh -s -- clap
```

- 2 つ目の引数に `v0.1.0` のようなタグを渡すと、その版を入れる。ダウンロード済みの zip のパスを渡すと、その zip から入れる。
- スクリプトは、古いバンドルを消してから新しいものを移し、隔離属性を外し、バンドルの更新日時を新しくする（Studio Pro が再スキャンするように）。

#### macOS: 手で入れる

1. zip を展開する（Safari は自動で展開することがある）。
2. Finder の「移動 > フォルダへ移動」で `~/Library/Audio/Plug-Ins/CLAP`（VST3 は `~/Library/Audio/Plug-Ins/VST3`）を開く。フォルダがなければ作る。
3. 古い `OrchestrationStage.clap` があれば先にゴミ箱へ入れてから、展開した `OrchestrationStage.clap` を移す。上書きコピーはしない（「インストール（ソースからビルドした場合）」参照）。
4. Studio Pro を起動する前に、ターミナルで次を実行する。隔離属性が付いたまま起動するとスキャンに失敗し、以後読み込まれなくなる（そのときは下の「スキャンに失敗したとき」）。

   ```sh
   xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/CLAP/OrchestrationStage.clap
   touch ~/Library/Audio/Plug-Ins/CLAP/OrchestrationStage.clap
   ```

#### Windows: スクリプトで入れる

PowerShell を「管理者として実行」で開き、次を実行する（`clap` を `vst3` にすると VST3 版）。`C:\Program Files\Common Files\CLAP`（または `VST3`）に入る。Studio Pro が既定でスキャンするのはこのフォルダ。

```powershell
& ([scriptblock]::Create((Invoke-WebRequest -UseBasicParsing https://raw.githubusercontent.com/asatake/audio-orchestration-clap/main/scripts/install.ps1).Content)) -Format clap
```

`-Source v0.1.0` で版を、`-Source <zip のパス>` でダウンロード済みの zip を指定できる。

#### Windows: 手で入れる

1. zip を右クリックして「プロパティ」を開き、「許可する」にチェックを入れて OK を押してから展開する。
2. `OrchestrationStage.clap` を `C:\Program Files\Common Files\CLAP` に、VST3 は `OrchestrationStage.vst3` フォルダごと `C:\Program Files\Common Files\VST3` にコピーする。古いものがあれば先に消す。

#### スキャンに失敗したとき（macOS）

スキャンに失敗したプラグインは `~/Library/Application Support/Fender/Studio Pro 8/Arm64/PluginBlocklist.settings` に登録され、以後読み込まれない。Studio Pro を終了した状態で、その `<Section>` を消してから起動し直す。

#### アンインストール

インストール先の `OrchestrationStage.clap` または `OrchestrationStage.vst3` を消す。

### ビルド

```sh
cargo xtask bundle orchestration_stage --release
```

生成物:

- `target/bundled/OrchestrationStage.clap`
- `target/bundled/OrchestrationStage.vst3`

### インストール（ソースからビルドした場合）

```sh
rm -rf ~/Library/Audio/Plug-Ins/CLAP/OrchestrationStage.clap ~/Library/Audio/Plug-Ins/VST3/OrchestrationStage.vst3
cp -R target/bundled/OrchestrationStage.clap ~/Library/Audio/Plug-Ins/CLAP/
cp -R target/bundled/OrchestrationStage.vst3 ~/Library/Audio/Plug-Ins/VST3/
```

既存のバンドルに上書きコピーしない。同じファイルに書き込むと macOS が古いコード署名の情報で検証し、読み込んだプロセス（Studio Pro のスキャナーを含む）を強制終了する。先に削除すると、バンドルディレクトリの更新日時も新しくなり、Studio Pro が再スキャンする。その後 Studio Pro を再起動する。

スキャンに失敗したときは「スキャンに失敗したとき（macOS）」を参照。

### リリース

1. `plugins/orchestration_stage/Cargo.toml` の `version` を上げて main に入れる。
2. main の該当コミットに `v<version>` のタグを付けて push する（例: `git tag v0.1.0 && git push origin v0.1.0`）。
3. GitHub Actions（`.github/workflows/release.yml`）が macOS（universal）と Windows でテストとビルドをし、4 つの zip を載せた Release を作る。タグが `version` と合わないと失敗する。

- `v0.1.0-rc.1` のようにハイフンを含むタグはプレリリースになる。プレリリースは最新版のリンクの対象外なので、試すときはスクリプトにタグを渡す。
- プルリクエストでも同じテストとビルドが走り、zip は Actions の成果物として取り出せる。

### Studio Pro での使い方

- インストゥルメントトラックとして追加する（エフェクトとして登録していないため、Bus には挿入できない）。
- ソースのトラックは出力先またはセンドでプラグインの `Src 1`〜`Src 32` へ送る。
- 出力は `Listener 1` がトラック本体、`Listener 2` / `Listener 3` はインストゥルメントの出力を展開すると別チャンネルとして現れる。
- 音源は口を Listener 側へ向けた陰影付きのソリッドのホーン（メガホン形。上面図と 3D で同じ形）、Listener は陰影付きのリング（トーラス）と向きの三角柱で描かれる。どちらもキャンバス上でドラッグして動かす。音源は口の左右の端（L / R）のハンドルで口の幅を、喉の端（Back）のハンドルで奥行きを変える。
- 音源または Listener を右ボタンでドラッグすると高さが変わる（上へ動かすほど高い）。高さがあるとオブジェクトの影が下にずれ、`z` の値がラベルで表示される。負の高さの輪郭は破線になる。
- 音源は口の前にある丸いハンドル（口がポインタの方を向く）、Listener は向きを示す三角柱の先にある丸いハンドルをドラッグして水平方向の向きを変える。
- 音源の `Directivity`（0〜100 %、既定 0 %）を上げると、ホーンの軸から外れた Listener ほど高域が下がる（真後ろで最大約 20 dB）。画面には表示されないので、ホストのパラメータ一覧（`Source n` のグループ）から変える。
- 音源の口の両端の外側にある `L` / `R` は、左右の入力がそれぞれ口のどちらの端に対応するかを示す。番号は喉の外側の枠に表示される。
- Listener の名前（`Listener k`）の下のバッジ `ST` / `BI` をクリックすると出力モードを切り替える。`ST` は定パワーパンで左右のみ、`BI` は HRTF（SADIE II の KU100）によるバイノーラルで、前後と高さも聞き分けられる（ヘッドホン向け）。どちらのモードでも全出力に固定のレイテンシ（48 kHz で 144 sample = 3.0 ms）があり、ホストへ報告される。
- 画面上部の `Snap` で音源・Listener の移動、音源のリサイズ、高さ（グリッドの倍数）、向き（15°刻み）をグリッド（隣のリストで 0.25 / 0.5 / 1 / 2 m、既定 0.5 m）に吸着させる。ドラッグ中に Option/Alt を押している間は一時的に無効になる。設定は曲と一緒に保存される。
- 画面上部の `Top` / `3D` で上面図と 3D 表示を切り替える。選択は共有され、表示とカメラの位置は曲と一緒に保存される。音源の幅・奥行きと音源・Listener の向きは `Top` で変える。
- `3D` では、何もない所のドラッグでカメラが回り（横が方位、縦が仰角）、スクロールまたはピンチで距離が変わり、ダブルクリックで既定の位置に戻る。
- `3D` で音源または Listener を左ボタンでドラッグするとその高さの水平面上を動き、右ボタンでドラッグすると高さが変わる。バッジ `ST` / `BI` はクリックで切り替わる。
- 画面上部の `Sources` / `Listeners` の `-` `+` で有効な音源と聴取位置を増減する。初期状態は音源 1 と Listener 1 だけが有効で、無効な Listener の出力は無音。

## Orchestration Routing Probe

ホスト（Fender Studio Pro 8）が次の 2 点を満たすかを確かめるための最小プラグイン。DSP は持たない。

- 複数トラックを 1 インスタンスの別々のステレオ入力ポートへ送れるか
- 3 つのステレオ出力ポートを別々のミキサーチャンネルとして扱えるか

エフェクト版とインストゥルメント版（`(Inst)`）を 1 つのバンドルに含み、CLAP と VST3 を同一コードベース（[nice-plug](https://crates.io/crates/nice-plug) 0.4.2）から出力する。GUI はなく、ホストの汎用 UI を使う。

### 仕様

| 種別 | ポート | 内容 |
| --- | --- | --- |
| 入力 | `Src 1`（メイン）, `Src 2`〜`Src 32`（サイドチェイン） | ステレオ × 32 |
| 出力 | `Me 1`（メイン） | 選択信号をそのまま出力 (L, R) |
| 出力 | `Me 2`（補助） | 選択信号のモノラル和を左のみに出力（右は無音） |
| 出力 | `Me 3`（補助） | 選択信号のモノラル和を右のみに出力（左は無音） |

パラメータ:

- `Source`: `All` / `Src 1`〜`Src 32`（既定 `All`）。選択信号は指定ソース、`All` なら 32 ソースの総和
- `Gain`: -24〜+12 dB（既定 0 dB、スムージングあり）。全出力に適用

ホストが宣言より少ないポート・チャンネルしか渡さない場合、欠けた入力は無音として扱い、欠けた出力は書き込まない。

- CLAP ID: `com.asatake.orchestration-routing-probe`（エフェクト）、`com.asatake.orchestration-routing-probe-inst`（インストゥルメント）
- VST3 class ID: ASCII `OrchRoutingProbe`（エフェクト）、`OrchRoutingPInst`（インストゥルメント）

ホストが渡したバッファ構成とチャンネルのポインタを `~/Library/Logs/OrchestrationRoutingProbe.log` に追記する。ポインタが同じなら、そのポートはホストの破棄用バッファを共有している。

### ビルド

```sh
cargo xtask bundle routing_probe --release
```

生成物:

- `target/bundled/OrchestrationRoutingProbe.clap`
- `target/bundled/OrchestrationRoutingProbe.vst3`

### インストール

```sh
cp -R target/bundled/OrchestrationRoutingProbe.clap ~/Library/Audio/Plug-Ins/CLAP/
cp -R target/bundled/OrchestrationRoutingProbe.vst3 ~/Library/Audio/Plug-Ins/VST3/
```

Studio Pro はバンドルディレクトリの更新日時で再スキャンを判断する。既存バンドルへ上書きコピーするとディレクトリの日時が変わらず古いキャッシュが使われるため、コピー後に `touch` する。

```sh
touch ~/Library/Audio/Plug-Ins/CLAP/OrchestrationRoutingProbe.clap ~/Library/Audio/Plug-Ins/VST3/OrchestrationRoutingProbe.vst3
```

その後 Studio Pro を再起動する。バンドルにはエフェクト版 `Orchestration Routing Probe` とインストゥルメント版 `Orchestration Routing Probe (Inst)` の 2 つが入っている。

### Studio Pro でのテスト項目

1. エフェクト版は空の Bus に、インストゥルメント版はインストゥルメントトラックとして挿入する
2. ソース用の別トラック 2 本以上にそれぞれ異なる信号（例: 異なる周波数のテスト音）を用意する
3. 各ソーストラックの出力先またはセンドで、プラグインの `Src 1`〜`Src 32` へ割り当てられるか確認する
4. `Source` を `Src 1`〜`Src 32` に切り替え、選んだトラックの信号だけが出力に現れるか確認する
5. `Source = All` で全ソースが加算されるか確認する
6. `Me 1`〜`Me 3` が別々のミキサーチャンネル（または出力ポート）として現れるか確認する
7. メーターで出力の違いを確認する: `Me 1` は L/R 両方、`Me 2` は L のみ、`Me 3` は R のみ
8. `Gain` が全出力に効くか確認する
9. 上記を CLAP 版と VST3 版の両方で行い、ポート数・名前・ルーティング可否を比較する
