# vendor

crates.io から取得したクレートに、上流で修正されていない不具合の修正を当てて同梱している。ルートの `Cargo.toml` の `[patch.crates-io]` でこちらを使う。各クレートのライセンスはそれぞれのディレクトリの `LICENSE` に従う（ISC、上流 <https://codeberg.org/RustAudio/nice-plug>）。

| クレート | 版 | 当てている修正 |
| --- | --- | --- |
| `nice-plug` | 0.4.2 | VST3 の追加出力バスを kAux ではなく kMain として報告する（Studio Pro はエフェクトでもインストゥルメントでも kAux の出力を使えないため） |
| `nice-plug` | 0.4.2 | VST3 `setBusArrangements` の補助バス番号のずれを直す（メイン入力がないと配列の範囲外を読む） |
| `nice-plug-core` | 0.4.2 | `AudioIOLayout::main_output_name` がメイン入力の名前を返していたのを、メイン出力の名前を返すようにする |
| `nice-plug-xtask` | 0.1.1 | macOS のバンドルの `Info.plist` のバージョン（固定の `1.0.0`）を、パッケージの version の `major.minor.patch` にする（プレリリースの接尾辞は落とす） |
