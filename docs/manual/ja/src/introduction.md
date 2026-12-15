# はじめに

Orchestration Stage は、DAW 上の複数のステレオ入力を 3D 空間に配置し、聴取位置ごとのステレオミックスを出力する CLAP / VST3 インストゥルメントである。

- 最大 32 個のステレオ音源（Source）を空間に置く。
- 最大 3 か所の聴取位置（Listener）を置く。Listener ごとのミックスはそれぞれ別のステレオ出力へ出る。
- Listener ごとに、ステレオのパンニング（`ST`）とバイノーラル（`BI`）を選べる。

![Orchestration Stage の画面](img/sample_top.png)

音源と Listener は水平の位置（x, y）に加えて、高さ（z）と水平方向の向きを持つ。画面は上から見た `Top` と立体的に見る `3D` を切り替えて使う。

English version: [Manual (English)](https://asatake.github.io/audio-orchestration-clap/en/)
