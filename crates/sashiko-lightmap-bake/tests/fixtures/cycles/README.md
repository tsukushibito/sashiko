# Cycles の拡散光輸送参照

## 現在の検証室 · Stanford Lucy

既定の検証は一様な空を受ける平面と `lucy-room` の2シーン。2 m角の室内に、高さ1.55 mの灰色の Lucy（5,647頂点、11,290三角形）を床に接して置いた。赤・緑の壁、床の反射率、天井の発光面は箱の回帰シーンと共通。全ベイカーは同じ三角形・面法線・線形拡散反射率を使う。[室内のプレビュー](lucy/lucy-room.png)・[シーン定義](lucy/scenes.json)・[実測](../../../../../docs/verification/current.md#lucy-lightmap)

リポジトリ直下で Blender 4.2.0 の Python を使う。1行目は Cycles の4シード各2,048 samples/texelで参照値を再生成・照合し、床と彫刻の EXR、カメラ付き `.blend`、プレビュー、旧CPU測定を出力する。2行目は Sashiko と Glim を同じ入力で比較する。箱を使った過去の計測は下記の `--room box` で再現できる。

```powershell
.tools/namaqualand-blender/Scripts/python.exe -B tools/lightmap/cycles_reference.py build/tasks/sashiko-1xgv/reference --m0
.tools/namaqualand-blender/Scripts/python.exe -B tools/lightmap/compare_bakers.py build/tasks/sashiko-1xgv --backend m1 --samples 4096 --density 32
```

床は左右の色移り、台座付近、開けた正面の4パッチと64×64の全面を評価する。彫刻は128×128の専用UVに焼いた間接光を使う。参照テクセルの中心が三角形内部にあり、Cyclesで被覆された点を、その三角形の重心座標で各ベイカーの出力UVへ写す。`report.json` の `lucy_surface` はその点での RGB MAE と最大チャンネル誤差の P95。`lucy-surface-minus-cycles.npy` は符号付き差分で、評価外は NaN。彫刻の誤差は今後の密度配分を比較するベースラインで、床用の合否閾値は適用しない。プレビューだけ露出+1・デノイズありのカメラ画像を使う。[床パッチ参照](lucy/reference.json)・[床 EXR](lucy/lucy-room-indirect.exr)・[彫刻 EXR](lucy/lucy-surface-indirect.exr)

Lucy のスキャンは Stanford University Computer Graphics Laboratory、簡略メッシュは Microsoft RenderFormer の `examples/objects/lucy/11k.obj`。固定コミットの OBJ を gzip で同梱し、展開した原本の SHA-256 を取込時に照合する。研究用の検証素材として使用し、商用利用は Stanford の許可条件に従う。[スキャンの出典・使用条件](https://graphics.stanford.edu/data/3Dscanrep/)・[使用した OBJ](https://github.com/microsoft/renderformer/blob/eec6a9b8d592303def45e458dd4ebd09d6572abc/examples/objects/lucy/11k.obj)

<a id="budget"></a>

## 容量指定のライトマップを測る

Blender 4.2.0 の Python、NumPy、Pillow と Ray Query 対応 GPU を使う。次のコマンドは新しい出力ディレクトリを作り、同一入力で面積比例配分と適応配分を順にベイクする。Glim は保存済みの同容量結果を参照する。

```powershell
.tools/namaqualand-blender/Scripts/python.exe -B tools/lightmap/budget_compare.py build/tasks/sashiko-63dc/lucy --budget 699048 --samples 4096
```

開発検証には別出力先と `--validation` を指定する。各方式の `indirect.rgba16f` は基底レベルから1×1までを並べたリトルエンディアンの生データ。`drawing.json` にメッシュの位置・UV・インデックスと元面の重心座標、`report.json` に全工程の秒数・容量・誤差を出力する。固定カメラ画像は完成ページの間接光×受光面の反射率を露出+1で表示し、誤差画像は床と彫刻の有効な参照領域で絶対RGB差を10倍して表示する。[測定結果](../../../../../docs/verification/current.md#budget-lightmap)

比較図の左端は Cycles の拡散間接光（`DiffInd`）と拡散色（`DiffCol`）を線形 RGB で掛けたカメラ画像。既存の固定カメラで CPU 2,048サンプル/画素、シード17、デノイズ無効とし、Standard・sRGB・露出+1 EV で保存する。

```powershell
.tools/namaqualand-blender/Scripts/python.exe -B tools/lightmap/cycles_indirect_camera.py build/tasks/sashiko-x2q6/cycles-indirect.png
```

<a id="lightmap-chart-density"></a>

### チャート内で行・列の密度を変える実験を再現する

RTX 3060、OIDN 2.3.0 CUDA、Blender Python と Windows SDK を使った。x64 Visual Studio Developer PowerShell でリポジトリ直下から実行する。出力先は `build/tasks/` の直下に置く。保存した2室内の入力から予備測定・本ベイク・独立参照を生成し、解析信号、固定カメラ、2方向の縮小を再評価して6つの結果 JSON を照合する。[測定結果](../../../../../docs/verification/current.md#lightmap-chart-density)

```powershell
Expand-Archive docs/verification/evidence/lightmap-chart-density.zip build/tasks/sashiko-1dmc-density
& ./build/tasks/sashiko-1dmc-density/replay.ps1
```

<a id="lightmap-density-pilot"></a>

### 保存した輸送データで密度候補を再採点する

上の「チャート内で行・列の密度を変える実験」で生成した3面×3予算の NPZ を使う。リポジトリ直下で次を実行する。採点と再確認はCPUのみ。従来の選択と独立参照の面全体 MAE を元のアーカイブに照合し、新しい選択を含む結果を出力する。

```powershell
$out = 'build/tasks/sashiko-ujmp'
$python = './.tools/namaqualand-blender/Scripts/python.exe'
& $python -m zipfile -e docs/verification/evidence/lightmap-density-pilot.zip $out
if ($LASTEXITCODE -ne 0) { throw 'Extraction failed' }
& $python -B "$out/rescore.py" build/tasks/sashiko-1dmc-density "$out/replay.json"
if ($LASTEXITCODE -ne 0) { throw 'Scoring failed' }
& $python -c "import filecmp, sys; sys.exit(not filecmp.cmp(sys.argv[1], sys.argv[2], shallow=False))" "$out/replay.json" "$out/results.json"
if ($LASTEXITCODE -ne 0) { throw 'Replay differs' }
```

<a id="lightmap-surface-mips"></a>

### 表面積と補間を考慮したミップを実機で比較する

上の「チャート内で行・列の密度を変える実験」で生成した Lucy の本ベイク3シード、独立参照と D3D11 読み戻し実行ファイルを使う。リポジトリ直下から実行する。既存のボックスミップ測定に照合してから、新しいページの読み戻し、各ページの SHA-256、誤差画像を出力する。末尾の照合は記録環境（RTX 3060、610.88、OIDN 2.3.0 CUDA）での完全再現用。別の worktree にツールを導入済みの場合は `--tool-root` にそのチェックアウトを指定できる。[実測結果](../../../../../docs/verification/current.md#lightmap-surface-mips)

```powershell
$out = 'build/tasks/sashiko-wssy'
$python = './.tools/namaqualand-blender/Scripts/python.exe'
& $python -m zipfile -e docs/verification/evidence/lightmap-surface-mips.zip $out
if ($LASTEXITCODE -ne 0) { throw 'Extraction failed' }
& $python -B "$out/study_mips.py" build/tasks/sashiko-1dmc-density "$out/replay"
if ($LASTEXITCODE -ne 0) { throw 'Measurement failed' }
& $python -c "import filecmp, sys; sys.exit(not filecmp.cmp(sys.argv[1], sys.argv[2], shallow=False))" "$out/replay/results.json" "$out/results.json"
if ($LASTEXITCODE -ne 0) { throw 'Replay differs' }
```

<a id="lightmap-smooth-density"></a>

### 同じ行数を割り当てて密度の切り替え方を比較する

上の「チャート内で行・列の密度を変える実験」で作成した `lucy-back.npz` の独立参照、`sample.exe` と `target/release/chart-signal-study.exe` を使用する。リポジトリ直下から実行すると、7配分の輸送を3シードで再計算し、各シードのページと、ノイズ除去前に3シードを平均したページを実機で測定する。既存2配分の各シードについて、面積加重最小二乗ミップの全ページのハッシュと4指標を過去の測定に照合する。完全一致の照合は記録環境（RTX 3060、OIDN 2.3.0 CUDA）用。実行ファイルと OIDN が別のチェックアウトにある場合は `--tool-root` でそのルートを指定する。[測定結果](../../../../../docs/verification/current.md#lightmap-smooth-density)

```powershell
$out = 'build/tasks/sashiko-qznh'
$python = './.tools/namaqualand-blender/Scripts/python.exe'
& $python -m zipfile -e docs/verification/evidence/lightmap-smooth-density.zip $out
if ($LASTEXITCODE -ne 0) { throw 'Extraction failed' }
& $python -B "$out/smooth.py" build/tasks/sashiko-1dmc-density "$out/replay"
if ($LASTEXITCODE -ne 0) { throw 'Measurement failed' }
& $python -c "import filecmp, sys; sys.exit(not filecmp.cmp(sys.argv[1], sys.argv[2], shallow=False))" "$out/replay/results.json" "$out/results.json"
if ($LASTEXITCODE -ne 0) { throw 'Replay differs' }
```

<a id="lightmap-camera-padding"></a>

### 4シードのカメラ参照で再採点し、余白を変えて実ページを比較する

リポジトリ直下で以下を実行すると、保存した線形 RGB の接合辺（4×328画素）と各候補の GPU 読み戻しから採点できる。Git LFS の ZIP には `camera/camera-{17,41,73,101}.exr` の全画面、デノイズした平均参照の接合辺、ページ別の実測値も収録した。[検証結果](../../../../../docs/verification/current.md#lightmap-camera-padding)

```powershell
$out = 'build/tasks/sashiko-38u1'
$python = './.tools/namaqualand-blender/Scripts/python.exe'
& $python -m zipfile -e docs/verification/evidence/lightmap-camera-padding-evidence.zip $out
if ($LASTEXITCODE -ne 0) { throw 'Extraction failed' }
& $python -B "$out/score.py" score $out "$out/references.npz" "$out/rescored.json"
if ($LASTEXITCODE -ne 0) { throw 'Scoring failed' }
& $python -c "import filecmp, sys; sys.exit(not filecmp.cmp(sys.argv[1], sys.argv[2], shallow=False))" "$out/rescored.json" "$out/scores.json"
if ($LASTEXITCODE -ne 0) { throw 'Scores differ' }
```

画像生成から再測定する場合は次を実行する。上のチャート密度実験でビルドした実機用 `sample.exe` と `target/release/chart-signal-study.exe`、Blender 4.2.0 CPU、OpenCV 4.11（EXR 対応）、OIDN 2.3.0 CUDA を使う。カメラは各シードを全画面の32 bit 浮動小数点 EXR に出力する。以前の単一 PNG を生成するコマンドも引き続き使用できる。

```powershell
& $python -B tools/lightmap/cycles_indirect_camera.py --linear-seeds "$out/camera"
if ($LASTEXITCODE -ne 0) { throw 'Cycles render failed' }
& $python -B "$out/score.py" prepare "$out/camera" "$out/rebuilt-refs.npz"
if ($LASTEXITCODE -ne 0) { throw 'Reference preparation failed' }
& $python -B "$out/measure.py" "$out/rebuilt" build/tasks/sashiko-1dmc-density/sample.exe
if ($LASTEXITCODE -ne 0) { throw 'Hardware replay failed' }
& $python -B "$out/score.py" score "$out/rebuilt" "$out/rebuilt-refs.npz" "$out/rebuilt/scores.json"
if ($LASTEXITCODE -ne 0) { throw 'Scoring failed' }
```

<a id="lightmap-four-texel-mips"></a>

### 4テクセル間隔で BC6H の全段・基底のみ・LOD 2上限を比較する

Git LFS のアーカイブに面積比例と適応のベイク入力・基底を含む実ページ・描画メッシュ・全シードの結果を保存した。再測定には上のチャート密度実験でビルドした `target/release/chart-signal-study.exe`、OIDN 2.3.0 CUDA と BC6H UF16 をサンプリングできる D3D11 デバイスを使う。エンコーダーは Intel ISPC Texture Compressor の BC6H basic。記録環境は O3DE 26.10 SDK 付属の DLL、結果 JSON に SHA-256 を含む。元の4シードの参照 EXR は直前のカメラ実験のアーカイブにある。リポジトリ直下の x64 Visual Studio Developer PowerShell で実行する。[実測結果](../../../../../docs/verification/current.md#lightmap-four-texel-mips)

```powershell
$out = 'build/tasks/sashiko-bjfx'
$python = './.tools/namaqualand-blender/Scripts/python.exe'
$dll = './.tools/o3de-26.10-portable/sdk/o3de_26.10/bin/Windows/profile/Default/ispc_texcomp.dll'
& $python -m zipfile -e docs/verification/evidence/lightmap-four-texel-mips-evidence.zip $out
if ($LASTEXITCODE -ne 0) { throw 'Extraction failed' }
Push-Location $out
try { cl /nologo /EHsc /std:c++17 /O2 sample_bc.cpp /Fe:sample.exe; if ($LASTEXITCODE -ne 0) { throw 'Reader build failed' } } finally { Pop-Location }
& $python -B "$out/compare_mips.py" "$out/bakes" "$out/replay" "$out/sample.exe" $dll
if ($LASTEXITCODE -ne 0) { throw 'Measurement failed' }
& $python -c "import filecmp, sys; sys.exit(not filecmp.cmp(sys.argv[1], sys.argv[2], shallow=False))" "$out/replay/results.json" "$out/results.json"
if ($LASTEXITCODE -ne 0) { throw 'Measurements differ' }
```

容量指定ベイカーから再生成する場合は、空の出力先で `tools/lightmap/budget_compare.py <出力先> --budget 699048 --samples 4096 --validation` を実行し、そのディレクトリを `compare_mips.py` の第1引数に渡す。上のカメラ実験までの測定は当時の余白と配置に対応する。当時の容量指定ベイカーから再現する場合はコミット `74c25dda` を使用する。

<a id="lightmap-chart-cuts"></a>

### 分割方法を変えたときの壁の縦線と像を比較する

x64 の Visual Studio Developer PowerShell でリポジトリ直下から実行する。Windows SDK、Blender Python と OIDN 2.3.0 CUDA を使い、保存済みの実ページを GPU で LOD 0・2 で読み出す。旧境界両側の表示段差、天井との接合辺の色差、像の表面誤差を再計算し、保存値と照合して全景の比較画像を出力する。ベイク自体は上の容量指定コマンドを使う。[測定結果](../../../../../docs/verification/current.md#lightmap-chart-cuts)

```powershell
Expand-Archive docs/verification/evidence/lightmap-chart-cuts.zip build/tasks/sashiko-b7pb/replay
.tools/namaqualand-blender/Scripts/python.exe -B build/tasks/sashiko-b7pb/replay/study.py
```

<a id="hardware-lightmap-edge"></a>

### 奥壁・天井のエッジを通常の GPU サンプラーで追跡する

x64 の Visual Studio Developer PowerShell でリポジトリ直下から実行する。Windows SDK の D3D11 / D3DCompiler、既存の Blender Python と OIDN 2.3.0 CUDA 環境を使う。保存した新旧ページ・UV を読み、通常の線形サンプラーで LOD 0・0.5・1・1.5・2 および視点から求めた UV 勾配を検査する。記録した RTX 3060 環境での計測値と照合する。GPU ベイクを再実行するには同じ予算699,048 Bで本書の `budget_compare.py` を Lucy 4,096サンプル、箱1,024サンプルで使う。[条件・数値・画像](../../../../../docs/verification/current.md#hardware-lightmap-edge)

```powershell
Expand-Archive docs/verification/evidence/lightmap-hardware-edge.zip build/tasks/sashiko-wrrh/replay
.tools/namaqualand-blender/Scripts/python.exe -B build/tasks/sashiko-wrrh/replay/replay.py
```

<a id="chart-boundaries"></a>

### チャート境界のデノイズ・縮小表示を再検証する

固定版 OIDN 2.3.0、Blender Python、CUDA を使い、リポジトリ直下で次を実行する。前節群の Git 保管資料から現行配置と照明で選別した結合配置の生ページ・描画 UV・チャート矩形を復元する。ベイクを繰り返さず、同じ10入力に後処理を適用する。40個の全ミップ列のハッシュ、読み出しを含む80条件の品質指標を保存値と照合する。異なる単色を持つ隣接チャートでも要求 LOD 0〜8を検証する。[測定条件と判断](../../../../../docs/verification/current.md#chart-boundaries)

```powershell
Expand-Archive docs/verification/evidence/lightmap-chart-boundaries.zip build/tasks/sashiko-55jx/replay
.tools/namaqualand-blender/Scripts/python.exe -B build/tasks/sashiko-55jx/replay/replay.py
```

<a id="chart-merge"></a>

### 隣接チャートの結合と暗部・ミップを再検証する

リポジトリ直下の Windows PowerShell で実行する。固定版 Blender Python、OIDN 2.3.0 CUDA と本書の既存参照資料を使用する。`replay.py` は保存済みのページ・UV・矩形をハッシュ照合して復元し、3方式・15試行の数値と画像を再計算する。元の計時は `measured.json` に保持する。

```powershell
Expand-Archive docs/verification/evidence/lightmap-chart-merge.zip build/tasks/sashiko-ldxb/replay
.tools/namaqualand-blender/Scripts/python.exe -B build/tasks/sashiko-ldxb/replay/replay.py
```

ベイクから再実行するには、同フォルダーの `prepare.py`、`run.py`、`analyze.py` を順に実行する。開発検証には `prepare.py --validation`、`validate.py` を使う。検証用クレートの元は `d83c81e9`。本ベイクのシードのみを変えた3反復と、4,096サンプルの照合・箱の対照を含む。[結果と評価範囲](../../../../../docs/verification/current.md#chart-merge)

<a id="uv-allocation"></a>

### 配置変更と空きの再配分を検証する

次節と同じ Windows の Blender Python、固定版 OIDN と CUDA を使う。リポジトリ直下で展開すると、保存済みの描画用 UV、各チャートのガター込み矩形、生のページから全20条件の品質・被覆・誤差画像を再計算できる。元の計時と照合用数値は `measured.json` に保持する。配置図の青は UV 三角形が中心を覆うテクセル、黄は矩形内の未被覆、灰はガター、暗灰は未配置。図は左から現行、移動のみ、現行パッカー＋再配分、詰め直し＋再配分。右下の切り抜きは彫刻の絶対 RGB 誤差を10倍表示したもの。[条件と結果](../../../../../docs/verification/current.md#uv-allocation)

```powershell
Expand-Archive docs/verification/evidence/lightmap-uv-allocation.zip build/tasks/sashiko-9rli/replay
.tools/namaqualand-blender/Scripts/python.exe -B build/tasks/sashiko-9rli/replay/replay.py
```

GPU ベイクから反復する場合は、同じ場所の `prepare.py`、`run.py`、`extra.py`、`analyze.py` をこの順で実行する。`prepare.py` はリポジトリのクレートから独立した試験バイナリをビルドする（測定元 `1ee2d284`）。`extra.py` は再配分のパッカー呼出回数上限を除いた感度確認。開発検証の照合には `prepare.py --validation` と `extra.py --validation` を順に実行する。予備測定のシードは固定、本ベイクは0、100、200を既定シードに加算した。

<a id="denoise-study"></a>

### デノイズ前後を比較する

Windows のリポジトリ直下で実行する。上記の Blender 環境と固定版 Glim、CUDA 対応 GPU を使う。OIDN 2.3.0 の公式 Windows x64 ZIP（SHA-256 `272781c9398eec7aeef9cd1be5b5aad7bb3debfc574308ce930b8e55ee51effd`）を `.tools/` に展開する。同梱の CLI と Glim がロードする DLL は同じ配布物を指定する。Blender 同梱 DLL では今回の RTLightmap は実行時エラーになった。[OIDN 2.3.0 公式配布](https://github.com/RenderKit/oidn/releases/tag/v2.3.0)

```powershell
Expand-Archive docs/verification/evidence/lightmap-denoise-study.zip build/tasks/sashiko-nnha/replay
.tools/namaqualand-blender/Scripts/python.exe -B build/tasks/sashiko-nnha/replay/analyze.py
.tools/namaqualand-blender/Scripts/python.exe -B build/tasks/sashiko-nnha/replay/combined.py
```

保存した計測を保持する場合は別ディレクトリに展開する。`analyze.py` は保存済み入力から filtered.rgba16f、間接光の指標・画像と事後処理の秒数を再生成する。`combined.py` は Glim の通常材質 EXR を直接評価する。元のベイクから反復する場合は次を実行し、その後に上記2本を実行する。直接光の参照は固定の Cycles CPU、各2,048サンプル・4シードの平均。[結果と計時範囲](../../../../../docs/verification/current.md#lucy-denoise)

```powershell
cargo build --release --locked -p sashiko-lightmap-bake --example budget_atlas --features vulkan
.tools/namaqualand-blender/Scripts/python.exe -B build/tasks/sashiko-nnha/replay/run.py
.tools/namaqualand-blender/Scripts/python.exe -B build/tasks/sashiko-nnha/replay/direct.py
```

<a id="seed-study"></a>

### 本ベイクのシード依存性を再検証する

リポジトリ直下の Windows PowerShell で実行する。保存した12ページから床・彫刻の指標と固定カメラ画像を再計算できる。GPU ベイクまで繰り返す場合は最終行に `--rebake` を付ける。再ベイクには既定の Rust ツールチェーンと依存キャッシュ、Vulkan SDK 1.4.341.1、RTX の Ray Query 実行環境、システム Python の SciPy 1.15.3 を使用した。スクリプトは課題ディレクトリ内のクレートに実験条件を適用する。比較の基準ソースは `450b8112`。[検証結果](../../../../../docs/verification/current.md#lucy-seed-study)

```powershell
Expand-Archive docs/verification/evidence/lightmap-seed-study.zip build/tasks/sashiko-8l5a/replay
python build/tasks/sashiko-8l5a/replay/replay.py
```

<a id="receiver-study"></a>

### 床の追加サンプル配分と彫刻の面評価を再検証する

リポジトリ直下で実行する。アーカイブに格納した12シード×4方式の床の出力、各表面点の16バッチの間接光、各テクセル内の4受光位置の法線から集計と図を再生成する。前節のシード検証と同じベースページを参照する。再ベイクは最終行に `--rebake` を追加する。基準ソースは `1a7999a0`。実験用クレートは既存のSPIR-Vを使用する。[条件と結果](../../../../../docs/verification/current.md#lucy-receiver-study)

```powershell
Expand-Archive docs/verification/evidence/lightmap-receiver-study.zip build/tasks/sashiko-r1oi/replay
python build/tasks/sashiko-r1oi/replay/replay.py
```

## 箱を使った M0・M1 の回帰シーン

[シーン定義](scenes.json)は Blender の右手 Z-up 座標（m）を使う。glTF の Y-up 座標へは `(x, z, -y)` で変換する。床の法線は Blender の +Z。すべての反射面は粗さ 0 の Diffuse BSDF（Lambert）で、RGB は線形 Rec.709。室内は正面を開け、天井直下に両面発光の正方形を置く。室内の環境放射輝度はゼロとする。

| シーン | 測定の目的 |
|---|---|
| `uniform-plane` | 一様な環境下の平面。受光側の反射率を除いた直接光 `E/π` は環境放射輝度 (0.25, 0.5, 1)、間接光はゼロになる。 |
| `diffuse-room` | 赤壁側・緑壁側の床で色移りを測る。中央の箱の真下では面光源が完全に隠れ、正面側には直接光が届く。 |

## 再生成と照合

リポジトリ直下から Python 3.11、`bpy==4.2.0`、`numpy==1.26.4` を使う。次の PowerShell 例では、既存の Blender 用仮想環境を使用する。

```powershell
$python = ".tools/namaqualand-blender/Scripts/python.exe"
$output = "build/tasks/sashiko-2n4s/regenerated"
$reference = "crates/sashiko-lightmap-bake/tests/fixtures/cycles/reference.json"
& $python -B tools/lightmap/cycles_reference.py $output --room box --compare $reference
```

出力先に Blender で開ける 2 個の `.blend` と測定結果ができる。保存したシーンは床全面の UV を持つ。測定時にだけ UV を各受光点の周囲 2 mm 四方へ移し、4×4 テクセルをベイクして平均する。別ベイカーでも同じ面積と法線で照合できる。サンプル数を増やした確認には `--samples 4096` を追加する。

Windows 版 bpy 4.2.0 ではベイク完了後に終了処理が停止する場合がある。この単発コマンドは検査とファイル保存の完了後にプロセスを終了する。終了時に Blender のメモリ解放診断が出る環境では、検査結果の行と終了コード（成功 0、測定・比較の失敗 1）を確認する。

[固定参照値](reference.json)にはシード順の生のパッチ平均と4シードの平均を記録した。Cycles CPU の Diffuse Bake で Direct と Indirect を個別に選び、受光側の Color 成分を除く。拡散反射による色移りには各面の反射率が効く。値は線形 float 画像の RGB で、露出・表示変換・デノイズ・圧縮の前の `E/π`。発光面または空から受光面へ直接届く光を Direct、反射面を経由した光を Indirect に含める。

2,048 samples/texel、最大・拡散バウンスともに8。適応サンプリング、輝度クランプ、デノイズは無効。各色成分のシード平均からの偏差、平面の解析値との差、再生成した平均と保存値の差に `0.002 + 0.04 × |基準値|` を許容する。これはこの参照データの再現判定幅である。実シーンの画質や Sashiko の実装精度には別の受け入れ条件を設ける。

## M0 の現行ベイカー比較と床全面のライトマップ

リポジトリ直下で次のコマンドを実行する。上記の Blender 用 Python とワークスペースの Rust ツールチェーンを使う。Cycles の5パッチを再ベイクして固定参照値と照合し、両シーンの床全面の拡散間接光と現行 CPU ベイカーとの比較表を生成する。

```powershell
.tools/namaqualand-blender/Scripts/python.exe -B tools/lightmap/cycles_reference.py build/tasks/sashiko-bg1e/m0 --room box --m0
```

比較には Blender が読み込んだメッシュのワールド座標、三角形、拡散反射率、発光色を使う。現行の `prepare_surface_bake` と `sample_points` に、各 2 mm 四方のパッチを 4×4 に分けたセルの中心を与える。取得した照度を π で割る。今回の一様な空と発光メッシュでは、全拡散反射率をゼロにしても遮蔽と直接届く光は同じなので、そのベイク値を直接光、元のベイク値との差を間接光として記録できる。これはこの2シーンの測定方法である。

現行 CPU は固定サンプル列を持ち、外部シードを受け取らない。16,384 と 65,536 rays/受光点を別々に測定する。標準出力に高サンプル時の比較表、出力先の `legacy-comparison.json` に両サンプル数の値と差、Cycles の平均とシード間の最大偏差を色成分ごとに保存する。Cycles の8バウンスと現行実装の探索深度の差も含んだ比較である。[保存済みの測定値](legacy-comparison.json)

床全面の参照画像は 64×64 の RGBA 32-bit float OpenEXR。RGB は受光側アルベドを除いた線形の拡散間接光 `E/π`、A は被覆（全床で1）。2 m 四方の床を UV [0,1]² に対応させ、U は Blender の +X、V は +Y に増加する。4シード各 2,048 samples/texel の平均を ZIP 可逆圧縮で保存する。再生成時には全画素の読み戻し一致と被覆を検査し、5か所で床テクセルと小パッチの値を照合する。床1テクセルは 31.25 mm 幅なので、小パッチと比較する検査には絶対 0.006 ＋相対 5% を使う。[一様環境の床 EXR](uniform-plane-indirect.exr)・[室内の床 EXR](diffuse-room-indirect.exr)

<a id="m1"></a>

## M1 の再測定

上記の Blender Python 環境と、下記手順で配置した Glim を使う。次の1コマンドで新ベイカーを release ビルドし、両シーンの測定、Cycles との照合、Glim との比較を実行する。

```powershell
.tools/namaqualand-blender/Scripts/python.exe -B tools/lightmap/compare_bakers.py build/tasks/sashiko-xsw3 --room box --backend m1 --samples 4096 --density 32
```

`--backend sashiko --validation` を同じ設定で指定すると、Vulkan 開発検証を必須にして新ベイカーのみを測る。新ベイカーは同一実行で直接・間接の2ページを出力する。時間は両方の書き出しと UV 対応表までを含み、比較用 RGBA16F 変換は別計測。容量の比較には1照明成分の全ミップを使う。生の各ページは小端の RGB32F、行0が V=0。`mapping.json` はメッシュ番号と先頭三角形番号に対応する各頂点のページ UV を保持する。

輸送単体は各 2 mm パッチの16受光点を別プロセスで直接評価する。完成ページでは同じ座標を双線形補間する。4,096 paths/texel・32 texels/m の受入では両方の直接・間接 RGB を Cycles に対し絶対0.002＋相対4%で判定する。間接光の64×64床全面では RGB 平均絶対誤差 ≤ 0.004、画素ごとの最大チャンネル絶対誤差の P95 ≤ 0.012 を要求する。結果と符号付き誤差画像は各実行ディレクトリに保存する。[実機結果](../../../../../docs/verification/current.md#m1-lightmap)

シェーダーを変更した場合は Vulkan SDK 1.4.341.1 の `glslangValidator -V --target-env vulkan1.2 -Os crates/sashiko-lightmap-bake/shaders/diffuse.comp -o crates/sashiko-lightmap-bake/shaders/diffuse.comp.spv` で再生成し、`spirv-val --target-env vulkan1.2 crates/sashiko-lightmap-bake/shaders/diffuse.comp.spv` で検査する。

<a id="external-bakers"></a>

## Glim と Godot の比較

Windows x64、Python 3.11 と上記の Blender 環境を使う。Glim 0.15.1 は公式 Unity パッケージのネイティブ DLL を直接呼び出す。Godot 4.6.3 は Vulkan Forward+ のエディターを最小化して起動し、作業用プロジェクトで標準の Bake Lightmaps を実行する。セットアップは公式配布 ZIP と実行ファイルの SHA-256 を検査して `.tools/` に配置する。[Glim](https://github.com/z3y/glim/releases/tag/v0.15.1)・[Godot](https://github.com/godotengine/godot-builds/releases/tag/4.6.3-stable)

```powershell
$python = ".tools/namaqualand-blender/Scripts/python.exe"
& $python -B tools/lightmap/setup_compare.py
& $python -B tools/lightmap/compare_bakers.py build/tasks/sashiko-k6tj --room box --samples 128 --density 32
& $python -B tools/lightmap/compare_bakers.py build/tasks/sashiko-k6tj --room box --samples 1024 --density 32
& $python -B tools/lightmap/compare_bakers.py build/tasks/sashiko-k6tj --room box --samples 1024 --density 64
```

各回の出力は新規の `comparison-*/` に保存する。`--backend glim` または `--backend godot` で片方を再測定できる。両方を実行する場合は同じ GPU 名を要求し、各パスの時間を順番に計測する。測定中は同じ GPU で別のベンチマークを実行しない。

- **入力と配置**　M0 と同じ Blender メッシュを三角形化し、平面チャート・面積・反射率・発光・空を共通入力にする。Godot には面の実寸と `--density`（texels/m）からサイズヒントを与える。Glim には全受光面積と密度から求めた正方形の辺を次の2の冪に切り上げて渡し、ネイティブの UV パッカーで配置する。実際の床密度は各出力のページ寸法と UV 矩形から分かる。
- **光輸送**　非方向性、8 バウンス、デノイズ無効。Glim の直接光・発光・間接光のサンプル設定と Godot の Low 品質の ray count に指定値を渡す。両者の実際のレイ本数は異なる。通常材質と、反射率だけをゼロにした材質で個別に焼き、その差から拡散間接光を求める。この差には両パスの推定誤差が入る。
- **画質**　各ベイカーの圧縮前の線形 EXR を共通の RGBA16F に変換する。実際の床スライスと UV 矩形を使い、ベースミップを双線形補間する。M0 の5パッチは各16点で平均し、床全面は64×64のテクセル中心で Cycles の間接光と比較する。`report.json` は RGB の平均絶対誤差と、画素ごとの最大チャンネル絶対誤差の P95 を記録する。`indirect-minus-cycles.npy` は下端が先頭行の符号付き RGB 差分。解析平面と箱の影で出力単位・読み取り位置の取り違えを検出する。
- **時間**　`prepare_and_bake_seconds` は共通入力を渡した後の各ツール固有の準備からネイティブ出力まで。`bake_seconds` はそのうち Glim の `app_run`、Godot の Bake Lightmaps 操作にかかった秒数。Godot はエディターのテクスチャインポートも行う。通常材質の `full` を1回分の出力時間とし、校正用の `direct`、起動・終了を含む `process_seconds`、比較用の形式変換は別々に記録する。共通シーンの変換やパッケージ取得は計測外。
- **容量**　`atlas.rgba16f` は各ページのレベル0から1×1までを順に格納した実データ。`atlas_rgba16f_full_mip_bytes` は全ページ・全ミップの合計バイト。GPU メモリのアラインメント、ネイティブ圧縮形式、UV メタデータ、プローブ等の容量はこの指標の範囲外。完成品の圧縮効率を調べるときは圧縮・復号後の誤差と容量を別途測る。

## 素材の出典

`Box.glb` は Cesium © 2017、CC BY 4.0。KhronosGroup/glTF-Sample-Assets の固定コミットから原本を同梱した。室内シーンではインポート後に寸法・配置を設定し、材質を中立色の拡散面に置き換える。部屋と測定点はこの試験用に定義した。[原本](https://github.com/KhronosGroup/glTF-Sample-Assets/blob/5bad5aaa0bbb5d0f9cdc934e626f27d0df1e79b8/Models/Box/glTF-Binary/Box.glb)・[素材クレジット](https://github.com/KhronosGroup/glTF-Sample-Assets/tree/main/Models/Box)・[ライセンス](https://creativecommons.org/licenses/by/4.0/)
