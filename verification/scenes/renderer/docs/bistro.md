# Bistro の素材を検査する

リポジトリのルートから実行します。出力を作る場合は[作業ディレクトリ](../../../../docs/development/workflow.md#task-outputs)の `$taskRun` を使います。専用機能のビルドや細かな設定は、各節のツールで行います。

<a id="bistro-preparation"></a>

## Bistro素材の取得・変換・検証

対象と描画条件は[実装方針の確定要件](../../../../docs/design/implementation-policy.md#bistro-requirements)に従う。
このoffline検証はPython 3.11、NumPy 1.26.4、Pillow 11.1.0、Node 24、Blender 4.5.16 LTSを使う。
公式原本ZIP、検証済み屋外glTF一式と環境HDRは`verification/scenes/renderer/assets/bistro/`でGit LFS管理する。
[素材manifest](../assets/bistro/manifest.json)の409ファイルは合計1,769,364,887 byteである。
作業用の素材とレポートは[課題ごとの `$taskRun`](../../../../docs/development/workflow.md#task-outputs)、Blender など外部ツールのインストール先は `.tools/bistro/` とする。通常の Rust ビルドはこれらへ依存しない。
CIの`asset-tools`は小fixtureとLFSポインタを検査し、Bistro実体やBlenderをダウンロードしない。

Git LFSを導入済みのcloneで、次を一度実行する。共用hooksはBeadsの処理とLFSの送信処理を保持し、
pre-pushのref入力を両方へ渡す。`git lfs install --force`で上書きしない。

```powershell
git config --local core.hooksPath .beads/hooks
git lfs install --local --skip-repo
git lfs pull --include="verification/scenes/renderer/assets/bistro/**" --exclude=""
python -B verification/scenes/renderer/pipeline/bistro/verify_lfs_assets.py
```

通常CIと同様に実体を取得しないclone/pullには`GIT_LFS_SKIP_SMUDGE=1`を設定する。
そのcheckoutでは`python -B verification/scenes/renderer/pipeline/bistro/verify_lfs_assets.py --pointers`で全ポインタのOID/sizeを照合できる。
実体照合は`git lfs pull`後に行い、ポインタを実画像やZIPと取り違えない。
`bd hooks install --beads`による更新でも、Beadsマーカー外のLFS処理を保持する。

[NVIDIA公式ページ](https://developer.nvidia.com/orca/amazon-lumberyard-bistro)のDownload入口は
`https://developer.nvidia.com/bistro`である。redirect先の期限付きtokenは再現情報へ保存しない。
`Bistro_v5_2.zip`のSHA-256は`0d50e3c724c6c5da19f8eb99ad3f53e36fec37ffa2df9621f9ccf0603f3934e1`。
[Blender公式4.5配布](https://download.blender.org/release/Blender4.5/)の
`blender-4.5.16-windows-x64.zip`は`e258e90a1ebc14798ad65b3426bc5f11f5e0e013541c61cc7c3ee9bbf4ca0ce6`。
Blender の ZIP は `.tools/bistro/downloads/` に保存し、照合後に `.tools/bistro/tools/` へ展開する。
素材は共有済みの`verification/scenes/renderer/assets/bistro/source/Bistro_v5_2.zip`を使える。公式から取得する場合も同じSHA-256を要求する。
素材と Blender は SHA-256 を照合してから、それぞれ `$taskRun/bistro/source/` と `.tools/bistro/tools/` へ初回展開する。
原本ZIPは`Bistro_v5_2/`を含むため、素材の初回展開は次で行う。既存の展開物を`-Force`で上書きしない。

```powershell
New-Item -ItemType Directory -Force "$taskRun/bistro/source" | Out-Null
Expand-Archive -LiteralPath verification/scenes/renderer/assets/bistro/source/Bistro_v5_2.zip -DestinationPath "$taskRun/bistro/source"
```
入力の変更は別配布物として再監査し、既存入力を上書きしない。同梱licenseとクレジットを保持する。

次はルートからの実行例である。Python依存は専用venvへ導入してよい。

```powershell
python -m venv .tools/bistro/venv
$bistroPython = '.tools/bistro/venv/Scripts/python.exe'
& $bistroPython -m pip install -r verification/scenes/renderer/pipeline/bistro/requirements.txt
npm.cmd ci --ignore-scripts --prefix verification/scenes/renderer/pipeline/bistro-validator
$bistroSource = "$taskRun/bistro/source/Bistro_v5_2"
$bistroBlender = '.tools/bistro/tools/blender-4.5.16-windows-x64/blender.exe'
$bistroFbxModule = '.tools/bistro/tools/blender-4.5.16-windows-x64/4.5/scripts/addons_core/io_scene_fbx'
$bistroAudit = "$taskRun/bistro/logs/source-inventory.json"
$bistroTextures = "$taskRun/bistro/logs/textures.json"
$bistroPng = "$taskRun/bistro/prepared-textures"
$bistroOutput = "$taskRun/bistro/output/verified"
$env:BLENDER_USER_RESOURCES = "$taskRun/bistro/blender-user"
& $bistroPython -B verification/scenes/renderer/pipeline/bistro/source_inventory.py --source "$bistroSource/BistroExterior.fbx" --blender-fbx-module $bistroFbxModule --asset-root $bistroSource --output $bistroAudit
& $bistroPython -B verification/scenes/renderer/pipeline/bistro/prepare_textures.py $bistroSource $bistroAudit $bistroPng $bistroTextures
& $bistroBlender --background --factory-startup --threads 4 --python-exit-code 1 --python verification/scenes/renderer/pipeline/bistro/convert_blender.py -- $bistroSource $bistroAudit $bistroTextures $bistroPng $bistroOutput
& $bistroPython -B verification/scenes/renderer/pipeline/bistro/compare_source_bindings.py --source "$bistroSource/BistroExterior.fbx" --audit $bistroAudit --baseline "$bistroOutput/baseline.json" --blender-fbx-module $bistroFbxModule --output "$taskRun/bistro/logs/source-bindings.json"
& $bistroPython -B verification/scenes/renderer/pipeline/bistro/compare_geometry.py "$bistroOutput/baseline.json" "$bistroOutput/BistroExterior.gltf" --output "$taskRun/bistro/logs/geometry.json"
& $bistroPython -B verification/scenes/renderer/pipeline/bistro/compare_materials.py "$bistroOutput/baseline.json" $bistroTextures $bistroPng "$bistroOutput/BistroExterior.gltf" --output "$taskRun/bistro/logs/materials.json"
node verification/scenes/renderer/pipeline/bistro-validator/validate.mjs "$bistroOutput/BistroExterior.gltf" "$taskRun/bistro/logs/validator.json"
```

各コマンドの非ゼロ終了を確認して停止し、失敗reportを成功へ置き換えない。
source inventoryは固定Blenderの純粋なFBX parserを使い、Blenderアプリへの取込と独立して元配列・slot・参照を調べる。
変換は既知FBXのhashとauditのsource hash、固定Blender版を要求する。重複面の頂点分離後にMesh検査を行い、
元のraw CORNER normalを直接出力するための限定したfunction変更もhashへ残す。インストール済みtoolのファイルは書き換えない。
DDSのbase mipをPNGへ変換し、normalの正Z復元/緑反転を含む画素規則を照合する。元DDSの全mipをglTFへ収録したとは扱わない。
形状比較は全instance・world transform・三角形の数/向き/重複・材質・normal・UV0/UV1を照合し、
同位置の重複三角形も全属性の一対一対応を要求する。頂点数や配列順の一致を条件にしない。
source binding比較は元FBX配列からlocal位置・corner normal・UV2組・面ごとの材質を独立に照合する。
Blenderの63 byte超の名前短縮も固定版の規則で追跡し、Model/Geometryの取り違えを検出する。

別の出力先で変換コマンドをもう一度実行し、
`verification/scenes/renderer/pipeline/bistro/compare_outputs.py <first.gltf> <second.gltf> --output <report.json>`で全参照fileのbyte一致を確認する。
共有済みの変換結果は`verification/scenes/renderer/assets/bistro/converted/BistroExterior.gltf`であり、再生成物と同じコマンドで比較できる。
`render_validation.py <source.blendまたは出力.gltf> <同じviews.json> <画像directory>`を同じBlender引数で実行すると、
固定camera/lightのCycles CPU 8 sample・960×540画像を作る。`compare_previews.py`で比較画像と数値を保存する。
これは変換QAであり、最終1920×1080の描画品質・Vulkan/D3D12の受入画像や性能値ではない。
素材検査の結果をまとめるには、後述の透明度と表示条件の検査まで実行してから `summarize.py --help` の各レポートを指定する。出力先は `$taskRun` の下に置く。

検証profileのTANGENT省略による警告、未使用UVのinfo、確定した全ゼロalphaの扱いは
[検証結果](../../../../docs/verification/bistro.md#bistro-assets)を参照する。警告を黙って抑制せず、全量reportと失敗した変換条件も保持する。
検査の保証は取込・作成・更新境界へ置き、描画ごとのasset全量検査や診断専用payload保持を前提にしない。

### 2材質のalpha根拠と比較画像の再現

[確定方針](../../../../docs/design/implementation-policy.md#bistro-alpha)は元alpha保持・不透明overrideなしである。
`inspect_alpha.py`は固定原本ZIPと展開物・FBX audit・現行glTFの対応、元DXT5の全17 mipのalpha、
DDS base mipと既存PNGの全RGBA、manifestの全payloadを照合する。上記のsource inventoryを先に生成する。
prepared PNGがない場合は`--prepared`だけを省ける。原本DDSと現行PNGの照合は省かない。

```powershell
& $bistroPython -B verification/scenes/renderer/pipeline/bistro/inspect_alpha.py --source $bistroSource --audit $bistroAudit --gltf verification/scenes/renderer/assets/bistro/converted/BistroExterior.gltf --output "$taskRun/bistro-alpha/alpha-evidence.json"
& $bistroBlender --background --factory-startup --threads 4 --python-exit-code 1 --python verification/scenes/renderer/pipeline/bistro/render_alpha_comparison.py -- verification/scenes/renderer/assets/bistro/converted/BistroExterior.gltf verification/scenes/renderer/assets/bistro/alpha-views.json "$taskRun/bistro-alpha/renders" --samples 32
& $bistroPython -B verification/scenes/renderer/pipeline/bistro/compare_alpha.py "$taskRun/bistro-alpha/renders" "$taskRun/bistro-alpha/preview.png" "$taskRun/bistro-alpha/comparison.json"
```

追跡済みviewsは窓と瓶の近景で、瓶には確認しやすい固定area fill lightを追加する。
各視点のcamera/lightはalpha保持・対象だけ強制不透明・対象coverageの3条件で共通である。
全sceneのmeshを保持し、対象材質のcopyだけを変更して終了時に元slotへ戻す。
coverageは不透明copyのmaterial index passを用い、他の幾何による遮蔽も残す。
比較ツールはcoverageと交差する画素差がない視点を失敗にする。有限sampleの間接光・noiseも差分へ含まれるため、
差分値をruntimeの合否閾値や性能値へ転用しない。設定・入力/resource/script hashとfull-size画像のhashはreportへ残す。

`summarize.py` には、原本 FBX のハッシュと全 mip の透明度を検査した `--alpha-report "$taskRun/bistro-alpha/alpha-evidence.json"` と、次節で生成する `--conditions-report "$taskRun/bistro-conditions/comparison.json"` を渡す。

<a id="bistro-conditions"></a>

### Bistroの固定視点・照明・比較手順

[conditions.json](../assets/bistro/conditions.json)が固定視点7件、30秒の巡回、sun/IBL/露出と再現入力である。
標準の晴天で計測する場合は [照明条件](../../../../docs/verification/bistro.md#bistro-conditions) を使う。
入力検査は準備境界で一度行い、変更時に再実行する。Rendererのdraw/submitへscanや診断payloadを加えない。

```powershell
python -B verification/scenes/renderer/pipeline/bistro/conditions.py verification/scenes/renderer/assets/bistro/conditions.json --verify-inputs --frames-output "$taskRun/bistro-conditions/route-frames.json"
& $bistroBlender --background --factory-startup --threads 4 --python-exit-code 1 --python verification/scenes/renderer/pipeline/bistro/render_conditions.py -- verification/scenes/renderer/assets/bistro/converted/BistroExterior.gltf verification/scenes/renderer/assets/bistro/conditions.json "$taskRun/bistro-conditions/renders" --asset-root .
& $bistroPython -B verification/scenes/renderer/pipeline/bistro/compare_conditions.py "$taskRun/bistro-conditions/renders" "$taskRun/bistro-conditions/bistro-conditions-preview.png" "$taskRun/bistro-conditions/comparison.json" --config verification/scenes/renderer/assets/bistro/conditions.json
```

最初のコマンドはZIP/glTF/bin/HDRのsize/SHAとcamera/光/経路の有限値・範囲・参照・補間時の視線を検証する。
全textureを含むLFS実体の照合は先の`verify_lfs_assets.py`を使う。
フレーム列はframe `i`の論理時刻を`i/60`とする0〜1799で、終端30秒は開始poseと重複するため出力しない。
実測の壁時計やマウス入力で経路を進めず、同じframe番号には同じposition/target/FOVを渡す。
自由カメラ・衝突判定とは別の仕組みで、閉路の折返しは線形補間である。

Blender 4.5.16 LTS/固定buildで全mesh/materialを保持し、Cycles CPU・960×540・32 sample・seed 0、
adaptive samplingなしで構図・露出を確認する。CPU OpenImageDenoise（accurate/HDR/normal・albedo guide）の
表示用32-bit scene-linear EXRと、別のnoise除去前EXR、固定Khronos PBR Neutral→sRGBのPNGを出力する。
入力/設定/tool/image hashと実効設定も保存する。noise除去は本番のAAを追加した意味ではない。
hash対象の設定JSONは`.gitattributes`の`-text`で実行時のbyteを保持し、新規condition toolと検証JSONはLFへ固定する。
OSの改行自動変換で実行記録とcheckoutのhashが変わらないよう、index内のblobも照合する。
本番の1920×1080、GGX/IBL前処理/CSM、AA/BloomやGPUの正しさ・性能をこの結果で受け入れない。
HDRは原本byteを維持し、Rec.709輝度4のcapを元texelへ適用して高輝度源を抑える。
太陽の物理的な完全分離や、撮影時の照度復元とは扱わない。

Vulkan と D3D12 の画像比較は次の順に進める。

1. `conditions.json`と全入力・shader/compiler・IBL cook出力・Graph/画質設定、commit/build/driverをhash付きで保存する。
   投影のray・Y方向・depth・front faceは単純fixtureでも確認する。
2. 各APIを同じ機材で3回以上反復し、同APIの揺れと二API差を分ける。
   全7視点と巡回frame 0/300/600/900/1200/1500/1799のSDR、Bloom前HDR、depth、shadow、Bloom bypassを保存する。
3. 材質欠落、sRGB二重変換、alpha不透明化、shadowずれの既知の誤りを入れた補助出力で感度を確認する。
   RGB/HDRの絶対・相対誤差、誤差画素数、名前付きROIの閾値を決め、受入runより前に設定hashを固定する。
   輪郭を一括除外せず、解像度違い・NaN/Infは失敗とする。CPUプレビューのnoiseから数値閾値を借りない。
4. 最適化＋厳格検証と、最適化＋Renderer追加検証/専用診断のコンパイル除外＋native検証無効を別runで照合する。
   alpha 0の2材質はcolor/depth/shadow被覆0を確認する。表示・resize/最小化復帰・pending終了は別に確認する。

性能予算はRTX 3060での実測から設定する。cold読込/変換・upload・shader/pipeline準備を定常描画と分け、
2巡回（各1800 frame）をwarm-up、続く3巡回を計測する。30秒は各巡回の論理時刻であり、
実行を30秒へ引き伸ばしたり打ち切ったりしない。offscreenはVSyncなしでCPU build/compile/record/submit/retire、
GPU timestamp、frame壁時計、GPU常駐量・使用量/予算・high-waterを生sampleとrun別p50/p95で保存する。
APIは逐次実行し、温度/clock・背景負荷・電源設定と変動を記録する。windowedのpresent/VSync待ちは別測定とする。
固定FPSやVRAM予算、二APIの性能優位は現時点で主張しない。

今後の実GPU受入では、両APIを同時に負荷実行せず、同じ機材で逐次確認する。
offscreenの最終SDR・Bloom前HDR・必要な中間出力と差分を保存し、画面表示・自由操作・resize・最小化復帰・
pending終了も別に確認する。最適化＋Renderer追加検証あり＋Vulkan Core/SyncValまたはD3D12 Debug Layer/適用するGBVの厳格受入と、
Renderer追加検証・専用診断をコンパイル除外しnative検証を無効にした最適化経路の内容照合を別runで行う。
性能測定も後者の構成で行い、厳格受入の計装付き時間と分ける。
[GBVはshader・commandを計装する](https://learn.microsoft.com/en-us/windows/win32/direct3d12/using-d3d12-debug-layer-gpu-based-validation)ため、
その実行時間を通常性能として扱わない。既存の警告/エラーゼロと破棄後までの確認を維持する。
画像閾値は既知の誤りを検出できる条件から受入前に固定し、性能予算は同条件の実測から決める。
再検証の結果は[該当分野の検証記録](../../../../docs/verification/current.md)に反映し、未確認範囲は変更を扱う Beads 課題に残す。

<a id="bistro-pbr"></a>

## Bistroのruntime cook・Forward PBR・計測

通常の表示は[標準ビューアー](viewer.md#standard-daylight)を使います。以下は元 DDS と中間形式の対応、接線、アルファ、圧縮結果を詳しく調べるときの手順です。

### 実行用データのcook

前節のLFS素材を取得し、Python依存を導入してから実行する。
`mikk.py`はvendored MikkTSpace commit `3e895b49d05ea07e4c2133156cfa94369e19e409`と小さなC bridgeを
Clangで共有ライブラリへビルドし、source/libraryのhashとcompiler版・flagsを`build.json`へ残す。
WindowsでClangがPATHにない場合は`--compiler`で実行ファイルを明示できる。

```powershell
python -m pip install -r verification/scenes/renderer/pipeline/bistro/requirements.txt
python -B verification/scenes/renderer/pipeline/bistro/mikk.py "$taskRun/bistro-pbr/mikk"
python -B verification/scenes/renderer/pipeline/bistro/cook.py verification/scenes/renderer/assets/bistro/converted/BistroExterior.gltf "$taskRun/bistro-pbr/cooked" --mikk-library "$taskRun/bistro-pbr/mikk/bistro_mikk.dll" --source-zip verification/scenes/renderer/assets/bistro/source/Bistro_v5_2.zip
```

Linuxのhelper名は`libbistro_mikk.so`である。出力先は新規または空directoryを指定する。
失敗したcookの部分出力を成功として再利用せず、原本・検証済みglTF/PNGを上書きしない。
生成物は`manifest.json`、`vertices.bin`、`indices.bin`と画像ごとのpacked mip streamで、[課題の出力先](../../../../docs/development/workflow.md#task-outputs)に保持する。
manifestはsource、変換recipe、Mikk source、全mesh/node/primitive/material/texture対応、transform、
各streamの長さ/hashと接線fallback等の件数を記録する。

Bistro の既定設定は元 DDS の全 405 画像・3,529 mip を BC1/BC3/BC5 のまま GPU に送る。
cook 時に base mip を既存 PNG と照合する。Sponza のように元画像が PNG/JPEG の場合、
色は線形空間、法線は方向を正規化して mip を生成し、色と ORM に BC7、法線に BC5 を使う。
色は sRGB ビュー、ORM と法線は線形ビューでサンプルする。CPU ベイカー用には、最長辺が
128 texel 以下になる最初の mip を圧縮結果から復号して画像ごとに保存する。

`cook.py --texture-policy settings.json` で形式を指定できる。例えば次の設定では ORM を BC7 にし、
指定した画像を RGBA8 にできる。`images` のキーは glTF 内の画像 URI と完全に一致させる。

```json
{"default":"auto","roles":{"orm":"bc7"},"images":{"textures/detail.png":"rgba8"}}
```

優先順は画像 URI、用途、全体設定の順。用途は `base_color`、`emissive`、`normal`、`orm`、
形式は `auto`、`rgba8`、`bc1`、`bc3`、`bc5`、`bc7`。BC5 は法線専用で、BC1 の新規エンコードは
不透明画像に限る。全画像を非圧縮で比較するには `{"default":"rgba8"}` を使う。
出力 manifest の各画像に形式・ミップ範囲・SHA-256、各 base color mip に alpha の最小値と最大値が入る。
runner report の `material_texture_bytes` は全 mip の GPU 転送用ペイロードの合計で、既定テクスチャ、
CPU ベイク用画像、ネイティブアロケーションのパディングを含まない。D3D12 で最上位 mip の幅または高さが
4 の倍数でない BC 画像を使うには `UnalignedBlockTexturesSupported` が必要になる。該当機能のない対象では
その画像のインポート形式に `rgba8` を指定する。

接線は正しいnormalとUVからMikkTSpaceで生成する。退化UV/geometryとfloat32角度重みのcollapseを
別に数え、接線が得られないcornerでは有効なhandednessを保って決定的な直交fallbackを使う。
world transformを反映したposition/normal/tangent、handednessと反射時のwindingを照合する。
2つのalpha0材質も元値・画像・geometryを保持する。不透明化をcookへ埋め込まない。
同じコマンドを別directoryへ実行し、manifestと全streamのhashを比較して再生成の一致を確認する。
小fixtureの契約回帰は`python -B -m unittest discover -s verification/scenes/renderer/pipeline/bistro -p 'test_*.py'`で実行する。
