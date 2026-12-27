# 小枝の共有と GPU による葉の展開

[里山](../README.md#satoyama)のコナラ、アラカシ、スギ、ヤマツツジを、単木の同じ LOD 0 で比較します。
各樹種で同一の枝・葉の姿勢、葉数、三角形、色画像、透過判定を使います。対象は個別に生成した葉です。
スギの枝の芯を覆う束、幹、地面、風、影、間接光やポスト処理は含みません。
単純な方向光と深度テストを使うため、ここでの時間はゲームのフレーム時間と区別してください。

| CSV の列 | データ | 描画単位 |
| --- | --- | --- |
| `mesh` | 展開済みの頂点と索引 | 全葉をまとめて 1 回 |
| `instances` | 小枝の頂点と索引、芽ごとの姿勢 | 小枝の型ごと |
| `gpu_instances` | 小枝の各葉の制御点、芽ごとの姿勢、共有の索引 | 小枝の型ごとに頂点シェーダーで展開 |
| `gpu` | 全葉の制御点と所属する芽、姿勢、索引 | 全葉をまとめて 1 回、頂点シェーダーで展開 |

## 再現

Windows の x64 Native Tools Command Prompt から PowerShell 7 を起動します。
D3D12、Graphics Tools、Windows SDK、C++17、Python と NumPy を使います。
検査用の作業ディレクトリを `$taskRun`、[植生エディタ](../../../../docs/development/production-tools.md#woodland)
の `batch --habitats --seed 42 --count 3` を全樹種分出力したフォルダーを `$models` に指定します。
B3 の排他中に以下をリポジトリ直下から実行します。

```powershell
$study = Join-Path $taskRun "branchlets"
New-Item -ItemType Directory -Force -Path $study | Out-Null
Copy-Item verification/scenes/terrain/branchlets/* $study
$names = "konara", "arakashi", "sugi-ravine", "yamatsutsuji"
$PSNativeCommandUseErrorActionPreference = $true
$ErrorActionPreference = "Stop"
Push-Location $study
try {
    cl.exe /nologo /W4 /O2 /std:c++17 /EHsc /Fe:branchlets.exe branchlets.cpp
    foreach ($name in $names) {
        python -B prepare.py "$models/$name-42" "$name.bin"
        ./branchlets.exe "$name.bin" "$name-check.rgba" validate > "$name-check.csv"
        python -B report.py "$name-check"
        ./branchlets.exe "$name.bin" "$name.rgba" > "$name.csv"
    }
    python -B report.py @names

    python -B prepare.py "$models/sugi-ravine-42" "tip.bin" --needle-patch
    ./branchlets.exe tip.bin tip-check.rgba validate > tip-check.csv
    ./branchlets.exe tip.bin tip.rgba > tip.csv
    python -B report.py tip tip-check
} finally {
    Pop-Location
}
```

`prepare.py` はエディタが書き出したメッシュと葉の制御点を照合します。
表示するバイト数は各方式で描画に必要な頂点、索引、制御点、姿勢の合計です。
4 方式を同時に持つ比較プログラムの常駐量、圧縮した配布ファイルやアラインメントを含む GPU 確保量は別です。

D3D12 の高性能アダプターで 1920×1080、視点距離は樹高の 1.50 倍と 0.61 倍です。
スギの接写用の `--needle-patch` では、樹高を H として (0, 0.73 H, 0.20 H) に重心が近い小枝を
最大 96 本選びます。原木の針葉一枚に 6 頂点と 5 三角形を使い、基準の頂点と索引は
`master.gltf` の形状と照合します。小枝間の相対位置を保ち、軸に沿った外接箱の最長辺を距離の基準にします。
この試験では画面外の枝の除外や LOD 切替を行いません。ゲームではカメラ位置と視野から枝を選び直します。

32 回の準備後、同じ角度での描画順を交替させて 240 回ずつ測ります。
`validate` はデバッグレイヤーを使い、各距離を 4 回確認します。
CSV は描画を挟むタイムスタンプの差を ms で記録します。
各距離の準備終了時に 4 枚を RGBA8 で読み戻します。
基準の被覆が 20,000 画素未満、被覆の対称差が基準の 0.2% 超、または全画素の RGB 絶対差の合計を
基準の被覆画素数と 3 で割った値が 255 階調で 0.5 超なら検査は失敗します。
[検証記録](../../../../docs/verification/vegetation.md#woodland)には本番採用の判断と測定条件を残します。
