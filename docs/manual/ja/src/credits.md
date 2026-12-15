# ライセンスとクレジット

本体は GNU General Public License v3.0 で提供される。全文はリポジトリの `LICENSE` にあり、`NOTICE` と `licenses/` も合わせて参照する。zip にも同じものが入っている。

バイノーラル用の HRTF には SADIE II Database から変換したデータを埋め込んでいる。

- SADIE II Database, KU100 dummy head (D1), file `D1_48K_24bit_256tap_FIR_SOFA.sofa`
- Copyright 2018, University of York. AudioLab, Department of Electronic Engineering, University of York, United Kingdom.
- Apache License, Version 2.0 で提供されている。
- AudioLab & Kearney, G. C. (2024). SADIE II Database (Version 2-2). <https://doi.org/10.5281/zenodo.12092466>
- Armstrong, C., Thresh, L., Murphy, D., & Kearney, G. (2018). A Perceptual Evaluation of Individual and Non-Individual HRTFs: A Case Study of the SADIE II Database. Applied Sciences, 8(11), 2029. <https://doi.org/10.3390/app8112029>

変更点: 方位を 5° に間引き、各耳を最小位相に変換して 128 タップに切り詰め（フェードアウト付き）、両耳間時間差を別に取り出し、方向の並びをプラグインの座標系に合わせ、32 ビット浮動小数で保存している。
