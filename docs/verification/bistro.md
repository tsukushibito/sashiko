# Bistro の統合受入と性能の検証

Bistro 屋外全体の B0〜B5 の受入は完了した（`sashiko-7ft`）。[B5 の統合結果](#bistro-b5-acceptance)には固定視点と巡回、実ウィンドウでの操作再生と表示、性能・メモリ測定を含む。

| 比較したい項目 | 測定点 |
|---|---|
| 素材と再現条件 | [原本の検証](#bistro-assets)・[視点、照明と比較方法](#bistro-conditions) |
| 取込・PBR・資源 | [二 API の PBR](#bistro-pbr)・[常駐と差し替え](#bistro-residency) |
| 影・HDR・外部 Bloom | [照明と画質](#bistro-lighting)・[小さな HDR 入力と Bistro 全体](#bistro-bloom-fixture) |
| フレーム時間 | [Godot による校正](#godot-bistro)・[オフスクリーンの 120 FPS 判定](#bistro-120-performance)・[統合後の測定](#bistro-b5-acceptance) |
| 受入後の変更 | [描画パイプラインの拡張](#bistro-raster-expansion)・[標準ビューアーの昼景](scenes.md#standard-daylight) |

各段階の未計測項目は、その実験の範囲を示す。`.tools/` のパスは計測時のローカル出力先で、Git に保存した比較資料は各節からリンクしている。

<a id="bistro-b5-acceptance"></a>

## 全Bistroの画像・実ウィンドウ・組込受入（B5）

実装は`6d63696`。Windows／RTX 3060で`full-a3`、`ibl-final`、1080p、外部Bloomのテントを使う。
画像の予備校正では両APIのstrict各3 processで7固定視点と巡回7点を取得し、9 planeと名前付きROIで照合した。
予備計測のB3既存許容範囲は正しい二API画像を受理し、路面付近の材質欠落、receiverのnormal offset増加、
二重sRGB、glass・labelの不透明化を検出した。元のalpha 0によるcolor／depth／shadow被覆はゼロだった。
正式受入前に設定hashを`630a69ae5cfe9f793f5b22014f70d30090de1d4529bfab97522cedd06baceda7`へ固定した。
同じEXE・入力で両API×strict／shipping×独立3 processの正式受入に進み、9 plane×14サンプルと
15 ROIのAPI間比較、計141件がすべて通過した。同APIの反復およびstrict／shippingはbyte一致した。
14点のSDR差分画像を保存した。校正結果のSHA-256は
`b9e128401cade2ae7b5eae5fb43bf9a04d99fc8ba2d02e6903a6498e2d8532a0`、
正式受入要約のSHA-256は`05dbef12614f1f9fd4e9111b7891a472689ebcd972f589635d0f99e078db4bd8`。

実ウィンドウではstrict／shipping×両APIの4 processでカメラ移動と視点操作、resize、最小化と復帰、
Graphが1〜2件pendingの状態からの終了を確認した。カメラ操作は実イベントと同じcontrollerへのアプリ内再生を使った。
1080pのlinear RGBA8表示元と、同視点のoffscreen SDRを各processで2,073,600画素比較した。
linearの8 bit量子化から導くsRGB許容区間に全画素が入り、丸め後の最大差は7 codeだった。
display scanoutの時刻は観測していない。最終native解放後まで診断はゼロだった。
別の4 processで24 warmup後に固定巡回1,800 frameを表示要求まで進め、GPUと表示を退役させた。
全構成で通常窓のRust確保・再確保・解放、VMA host、Renderer発行のnative作成・破棄はゼロで、
既存資源のresetは別計上した。全構成で最終native解放後の診断はゼロだった。
同じ全Bistroのoffscreen経路で素材差し替えと復元、同時View、容量拒否と再試行を
両API・両構成の4 processで再実行した。一般資源の実GPU試験もstrict／shipping各1件で、
可変入力・履歴、準備変更とmetadata返却を確認した。
保存したrawとreportは`.tools/b5/`、表示比較と巡回を合わせた要約SHA-256は
`68972f48120a86c2acea36e594fc33ce731b6d9d107236bb2e4d41d72a58c285`。
[再現手順](../guides/development.md#bistro-b5)。

### B5の性能・メモリ計測

既存の原本とMikkTSpaceライブラリから全量cookを新しい出力先に再生成した。1回の経過時間は251.35秒で、
405画像・全3,529 mipとgeometryを含むmanifestは、測定入力の`full-a3`とSHA-256が一致した。
実行時の初回読込、native準備、uploadは各processの別区間として記録する。

計測はWindows 11／Core i5-14600KF／RTX 3060・driver 610.88、Balanced電源planで実施した。
起動前に各childのPコアmask 4095とHighQoSを設定し、native読戻し後に起動した。
両APIを逐次実行し、1080p・同じ全素材、外部Bloomのテント、2 in-flightで、各条件を独立3 processとした。
通常releaseは`vulkan,d3d12,presentation`。offscreenのGPU計時off／onは各3,600 warmup＋5,400測定frame、
別枠の実ウィンドウのVSync on／offは各120 warmup＋600測定frameとし、計24 processが完了した。

| 測定項目 | Vulkan | D3D12 |
|---|---:|---:|
| 通常offscreen、process CPU平均のrun中央値 | 4.714 ms/frame | 4.277 ms/frame |
| 通常offscreen、frame間隔p95のrun中央値 | 6.260 ms | 5.750 ms |
| 通常offscreen、frame間隔p99のrun間範囲 | 6.901〜7.134 ms | 6.381〜6.550 ms |
| offscreen計時あり、Graph GPU p95のrun中央値 | 5.922 ms | 5.459 ms |
| 実ウィンドウ VSync off、frame間隔p95のrun中央値 | 6.295 ms | 5.975 ms |
| 実ウィンドウ VSync off、frame間隔p99のrun間範囲 | 7.028〜7.638 ms | 6.724〜6.934 ms |
| 実ウィンドウ VSync on、平均frame間隔のrun中央値 | 16.670 ms | 16.668 ms |
| 実ウィンドウ VSync on、frame間隔p99のrun間範囲 | 26.534〜26.607 ms | 16.941〜17.253 ms |

通常offscreenの初回asset読込／native準備／uploadのrun中央値は、Vulkan 0.390／0.390／4.817秒、
D3D12 0.398／1.149／5.136秒だった。計時ありoffscreenの終了前OS GPU usageは
Vulkan 5,614.4 MiB、D3D12 5,315.8 MiBで、同境界のOS budgetは11,340.0 MiB。
定常使用量の比較には、この境界で取得したOSの値、準備済みクラスの容量と上のゼロメモリ受入を使う。
今後の同条件比較では、両API共通の初期基準にoffscreen CPU側frame p95 6.5 ms、Graph GPU p95 6.0 ms、
VSync offのウィンドウframe p95 6.5 msを用いる。VSync onの分布は表示ペーシングの基準として保持する。

offscreen実行は`6d63696`のEXEを使用した。ウィンドウ計時で、回収前の計時枠とGPU処理中の実行枠が埋まる
ケースを観測した。完了済みsampleを回収し、該当する一時不足はpollで進める修正後の`2936ba0`で、
両API・VSync on/offの小実機試験と全ウィンドウ計測を実行した。発行済みのGraphと表示元の所有は再試行まで保持する。
同修正後に全Bistroの24 frame表示smokeと8 warmup＋48 frameの通常メモリを両API・両構成で再確認した。
全8 processで最終解放後の診断はゼロで、定常メモリを計測した4 processは確保・解放とnative作成・破棄のゼロ条件を満たした。
再確認した表示比較の要約SHA-256は
`3c801e73fa015628969be9b0898de9b6fd14daa9fde6eeae4eb78c1d4d61700e`。
cpu setの生情報は再開前後で記録し、変動したparked bit以外のトポロジーとCPU policy、電源planを照合した。
全runのcommand、EXE・入力・reportのhash、生sample、p50/p95/p99、GPU・presentとCPU phase、
冷間区間・記録境界のメモリは`.tools/b5/performance/`に保存した。比較要約のSHA-256は
`84f66641492f34a2881d486e5a738f5db477e282b54c88383eaf7ebea6998ec5`。

<a id="bistro-lighting"></a>

## BistroのIBL・影・HDRとGodot比較（B3）

`sashiko-7ft.4`／`.4.1`〜`.4.4`。共通の公開Graphへ、利用側で静的IBL、4分割CSM/PCF、
RGBA16F、EV+1、PBR Neutral、FXAAを接続した。効果名によるbackend専用命令は追加していない。
[再現手順](../guides/development.md#bistro-b3)、[設計と採用理由](../design/implementation-policy.md#bistro-b3)、
[共有データ](scenes/bistro-lighting.json)、[同じ視点の比較画像](scenes/bistro-lighting-preview.png)を参照する。

Godot比較に使った通常release、strict＋メモリ観測、Disabled＋メモリ観測、Godot projectは同じclean code commit
`6dfa9dfaa980f4f9d4b10799bd334160c2c2fffd`から準備した。EXE/PDB・有効feature・入力hashを保存した。
その後の統合差分は文書と検証データだけで、実行時のsource入力は一致する。
**Graph最適化後の全量12 processの画像・メモリ受入と、CPU範囲を校正した24 processの正式比較が完了した**。
旧Godot CPU p95から丸めた3.0 msはscopeの異なる参考値であり、Renderer全体の必達予算にはしない。
正式CPU指標を両processの全thread charged CPU/frame平均へ再校正し、今回の参照予算は4.5 msとした。
[性能の節](#bistro-b3-performance)で境界と実測の範囲を区別する。
Windows 11、Core i5-14600KF、RTX 3060 12 GiB、driver 610.88、Rust 1.99.0。
全BistroのcookはB2と同じ`d74e9863328c238ea4b2a8fc5b617fe28879acf904a46d6b59b4b6874488d4f5`。
1,296 mesh／1,591 primitive／132材質／405原画像＋4 default画像、3,529 mip、2,832,120三角形を保持する。

### 照明・出力と独立した検査

IBLは固定Blender 4.5.16／NumPy 1.26.4で原本4K HDRを復号し、原画素で輝度cap 4を適用する。
diffuse irradiance 128×64、specular 1024×512の11 mip、BRDF LUT 256×256をRGBA16Fで保存した。
強度3とyaw 0は実行時に一度だけ適用する。最も粗い反射に使うLODは4に固定し、
それより小さいmipをroughness 1へ割り当てて方向依存を失う初期案は採用しなかった。
最終IBL manifestは`4ad3a2943d51981edda5a7172f663e1baf68b6b55389b46f2ff9c7e26c4b049e`。
独立2 process・chunk 64／37で全5出力のhashが一致した。
別の積分による143反射probeと42 LUT probe、runtimeの補間・half量子化を含む最大正規化誤差は
0.009864未満で、事前の上限1/32を満たした。方向・roughness・強度等の7故障も検出した。
Godotへ渡すRGBE panoramaは方向を合わせた別出力であり、半精度のIBLと同じbyteや積分器ではない。
全25,165,824 RGB成分の再復号誤差はRGBE量子化の上限内だった。

元の131 ORM画像のRは全て0だった。固定Falcor版の既定はAO無効で、元sceneにも有効化指定がないため、
B3照明profileは両実装でAOを無効にする。Rendererは素材作成時のAO強度、Godotはnative材質のgetterで
適用結果を検査する。元画像・glTF・材質参照は保持する。AO有効の小fixtureは別に残し、
汎用shaderでR=0を特別扱いしない。初期のAO有効pilotは暗さの原因調査であり、最終画質の証拠には含めない。

影は2 in-flightそれぞれに2048² D32を4枚、距離120 m、分割λ=0.6、10%の境界blend、最終fade、
texelに合わせた投影、9 tap PCFを使う。biasはconstant／slope／normalを0.75／1.5／1.0 texelで固定した。
MASKのdiscard・両面指定と、BLENDのshadow非投影を保持する。主depthとshadowは通常Zであり、
near 0.02／far 500 mのまま。reversed-Zへ変更した結果とは扱わない。
線形HDR→露出×2→Neutral→FXAA→sRGBを各一回通す。AAなしの診断出力も別に保存する。

B3 の受入時点で二 API・診断なし release の workspace CPU 試験は 430 件成功（ignored 87 件は別枠）、
Bistro Python 126件（既存のWindows symlink権限試験1件skip）、Godot Python 19件が成功した。
all-target Clippy、fmt、任意Tracy構成のcompileとnative時計の`/W4 /WX` build・固定Godotでのsmokeも成功した。
strict/shipping・表示・memory構成の追加試験は[Graph最適化の記録](rendergraph.md#rendergraph-hotspot-optimization)へ分けた。
Bistroの実GPU試験はstrict／shippingそれぞれ5件成功し、材質、alpha、IBL、HDR出力、影と大geometryを検査した。
共通APIのdepth-only discard／linear sampler pairも両API・両構成で別に確認している。

### 二APIの画像・資源・通常frameメモリ

小fixtureの先行受入に加え、現行sourceの1080p全Bistroを二API×strict／Disabled×独立3 processの12 runで直列受入した。
通常窓24 frame＋warmup 8、2 in-flightで、全Bistroの通常窓ではカメラとCSM入力を更新する。
ROI外に主画像・7固定視点のHDR／SDR／depth、影4枚、AAなしを保存し、
差し替え4 cycle、textureと材質の変更・textureだけの変更、旧pending結果、同時View、容量不足と再試行も確認した。
同API反復・strict/Disabledはbit一致、二APIは既存のfixture／scene数値profileを変更せず、
先行fixture 300件／現行全量1,360件の比較が全て成功した。境界画素やalphaを比較対象から除外していない。
strictのVulkan Core／SyncVal、D3D12 Debug Layer／GBVは最終native解放後まで警告・エラー・callback失敗0だった。

全runの通常窓でRust 4種とVMA host 3種の確保／再確保／解放、native作成／破棄8種が全て0。
resetは別計上であり、setup/shutdownの正の対照も確認した。
範囲はGraph build/compile、prepare/record/submit、poll/retire、結果返却で、capture/file I/Oや変更検査は窓の外にある。
driver内部の確保、実表示、物理page常駐を保証した観測ではない。
現行12 runは`--steady-state-cpu`でwarmupの未回収結果を通常窓へ引き継ぐ経路も使う。
同じ最適化済みGraphの旧drain経路と新経路を別途照合し、両API・両構成の464 planeが全byte一致した。
CPU境界の変更が画像、pending所有権、最終回収を変えていないことを確認した。

以下は影のreadbackと変更検査も準備した受入構成の、4 cycle排出後に一定へ戻った値。
最小限の通常描画に必要な量や、通常releaseのメモリ費用とは区別する。

| 観測 | Vulkan | D3D12 |
|---|---:|---:|
| 登録資源の論理byte（packed image等） | 5,190,556,336 | 5,190,556,336 |
| cached論理byte | 278,489,832 | 278,489,832 |
| native allocation／committed resource件数 | 3,761 | 3,768 |
| VMA allocation／committed確保要件byte | 5,877,617,472 | 6,322,585,600 |
| VMA block／暗黙heap件数 | 149 | 3,768 |
| VMA block／committed確保要件byte | 6,160,084,992 | 6,322,585,600 |

OS usage/budget、heap別値、upload/readback、各変更段階の値も共有JSONへ残した。
VMA block、D3D12確保要件、OS process会計の差を、そのままdriver overheadやallocator性能差にはしない。

### Godotの材質mipと比較条件の修正

同じ公式release EXEによるROI外probeで、実行時glTF読込の405画像は全て非圧縮`ImageTexture`、
mip数0だった。従来の「PNG mipを生成」という説明は実態と違っていた。
B2の過去データは**元の解像度だけを持つPNG画像**の条件として保持する。
B3では読込時に全3,529段を明示生成し、132 normal画像の縮小段だけ法線を再正規化する。
復号後の元解像度の画素hash、667材質参照、Resource/RIDの保持と、native読戻しの実mip数・filterを確認する。
Rendererは原本DDSのmip画素を保持し、GodotはPNGから生成するので、縮小段の画素が一致する保証にはしない。

通常4条件（主camera cullingなし／あり×timer off/on）とSDK Core付き1条件の短い全Bistro検査が成功し、
固定8視点の32比較は全画素bit一致した。CoreはSDK 1.4.341.1のlayerがアプリから有効化され、
最終unload後まで警告・エラー・VUIDは0。SyncValを明示有効化した試験とは扱わない。
native `Image.get_data()`の合計4,356,779,663 byteはRGB8/RGBA8の読戻し表現であり、GPU確保byteではない。

Godotの`all`は主cameraのfrustum cullingを無効にする条件で、方向光のcascade/caster判定は残る。
Godotのdraw/primitive値はbatch等のエンジン統計で、RendererのGraph drawやnative命令の件数とは別の指標である。
Native BRDF・IBL・影のfilter／絞り込み・depth prepass・batching、AgXとNeutral、FXAAの位置、表示処理に差がある。
この比較を、同じraster命令量によるRenderGraph単体の費用や画素等価性の証明にはしない。

<a id="bistro-b3-performance"></a>

### CPU条件を揃えた正式比較と性能目標

`sashiko-7ft.10`の固定ソース監査では、Godot 4.7.2
`ed1daf0bf001b61586d9930840f2f1394092c079`の旧CPU timerがnative記録・submit・回収を除外することを確認した。
主thread描画ではpost-draw signal後にtimestamp結果をviewportへ反映するため、既存sampleのsetupは現在draw、
viewport CPU/GPUは以前の結果である。producer frame IDはscriptへ公開されず、その和を同一frameのCPUとみなさない。

| 処理 | 固定Godotソースの境界 | 旧setup／viewport |
|---|---|---|
| scene/canvas更新 | `begin_frame`／`TIMESTAMP_BEGIN`後の時計取得からsetup終了 | setupに含む |
| viewport・culling・描画命令追加 | `_draw_viewport`のbegin/end timestamp | viewport elapsedに含む。workerのjoinまでで、worker CPU総和ではない |
| screen blit/acquire | viewport本体終了後 | 除外 |
| Graph lowering・native command記録・submit/present | compositor end_frame→RD swap_buffers | 除外 |
| 次slotのfence待機・retire・query読出し | RD `_begin_frame` | 除外 |
| script/physics・draw前のmainloop同期 | `_draw`より前のmainloop | 除外 |
| timestamp dispatch・memory monitor更新 | post signal後だが`_draw`内 | 除外 |

根拠は固定版の[server drawとtimestamp反映](https://github.com/godotengine/godot/blob/ed1daf0bf001b61586d9930840f2f1394092c079/servers/rendering/rendering_server_default.cpp#L76-L165)、
[viewport開始](https://github.com/godotengine/godot/blob/ed1daf0bf001b61586d9930840f2f1394092c079/servers/rendering/renderer_viewport.cpp#L338-L343)と
[終了](https://github.com/godotengine/godot/blob/ed1daf0bf001b61586d9930840f2f1394092c079/servers/rendering/renderer_viewport.cpp#L750-L764)、
[viewport後のblit](https://github.com/godotengine/godot/blob/ed1daf0bf001b61586d9930840f2f1394092c079/servers/rendering/renderer_viewport.cpp#L977-L983)、
[RD swap_buffers](https://github.com/godotengine/godot/blob/ed1daf0bf001b61586d9930840f2f1394092c079/servers/rendering/rendering_device.cpp#L7868-L7881)、
[回収とGraph end](https://github.com/godotengine/godot/blob/ed1daf0bf001b61586d9930840f2f1394092c079/servers/rendering/rendering_device.cpp#L8048-L8127)、
[executeと待機](https://github.com/godotengine/godot/blob/ed1daf0bf001b61586d9930840f2f1394092c079/servers/rendering/rendering_device.cpp#L8187-L8220)である。
Safeの[main-thread描画](https://github.com/godotengine/godot/blob/ed1daf0bf001b61586d9930840f2f1394092c079/main/main.cpp#L2775-L2786)でも
[culling workerとjoin](https://github.com/godotengine/godot/blob/ed1daf0bf001b61586d9930840f2f1394092c079/servers/rendering/renderer_scene_cull.cpp#L3438-L3453)は残る。
別のverbose metadata probeではworker 20、max low-priority 6、実RD ring 2を観測した。
formal runの実worker数はscriptへ非公開のため設定値-1と区別する。ring容量2もRendererのhost未回収2件と同じ状態ではない。
verboseが表示する[既存RGB8→RGBA8変換](https://github.com/godotengine/godot/blob/ed1daf0bf001b61586d9930840f2f1394092c079/servers/rendering/renderer_rd/storage_rd/texture_storage.cpp#L2303-L2312)の
[通知条件](https://github.com/godotengine/godot/blob/ed1daf0bf001b61586d9930840f2f1394092c079/servers/rendering/renderer_rd/storage_rd/texture_storage.cpp#L2852-L2855)も確認し、
そのsmokeを正式値から除外した。素材を書き換えず従来のverbosityへ戻し、一般のwarning拒否は維持する。

比較用の`render_pre_post_ms`はSafe/main-threadのpre/post signal間を囲み、native lowering・submit・待機/回収も含む。
前後のmainloopと、post signal後のtimestamp dispatch・memory monitor更新は含まないため、
正式CPU基準は両engineの全process・全thread charged CPU/N平均とする。
Rendererは開始終了の実host未回収submission数を揃え、Godotは通常のframe ringを進める。
これは定常的な流入出の区間であり、実GPU occupancyや同じproducer frameの生成〜完了を揃えた測定ではない。
poll/retire・容量・寿命・失敗処理を保持し、Rendererの全loopと最終drain、明示yield、GPU、throughputも別に残す。
100 nsはOS CPUカウンタの単位であり精度の保証ではない。開始終了の読みは逐次なので端点のずれと計装費用も残る。
Godot native時計はbench専用の任意GDExtensionであり、製品Renderer libraryの依存や常設probeには追加していない。
固定公式Godotの生成header、ABIサイズ、EXE/descriptor/DLL/source hashを記録し、busy/sleepの独立smokeを確認した。

2026-11-18の正式比較は、材質の全mipを持つ同じcode source `6dfa9df`から準備した一組を用いた。
1920×1080、全Bistro、固定route、2 in-flight、各process 3,600 frame warmup＋1,800 frame測定とした。
Renderer二API×profiling off/on、Godot主camera culling off/on×timing off/onを各3独立process、計24 process、
順番を入れ替えて直列実行した。Godot主参照はculling無効の`all`であり、native shadow caster判定は残る。
通常Rendererはreleaseの`vulkan,d3d12`だけで、追加検証・memory計装・Tracyを含まない。
詳細native CPU timerとGPU queryはoff/onを分け、ROI端点のCPU/QPC時計と基本sample bookkeepingは両条件に残る。

全childを停止状態で作り、Pコア論理CPU 0〜11（mask 4095）とHighQoSをnative読戻ししてから再開した。
全24 processで非管理者・非AppContainerと同じCPU policyを確認した。controllerや他アプリの設定は変更していない。
build/cook・別試験・画像解析とは共有lockで排他し、収集前後のheavy process一覧は空だった。
GPU状態・clientとnative診断環境も前後に保存したが、desktop負荷・clock・温度を連続制御した記録ではない。

次は**詳細timer/query無効**の共通OS会計である。単位はms/frame、3 runの平均値の中央値と最小〜最大を示す。
run平均のpercentileや個別frameのCPU上限ではない。caller threadはprocessの内訳として読み、加算しない。

| 対象 | 全process CPU平均 | caller thread CPU平均 | QPC wall/N |
|---|---:|---:|---:|
| Renderer Vulkan | 7.127（7.083〜7.222） | 7.127（7.083〜7.205） | 7.261（7.203〜7.295） |
| Renderer D3D12 | 6.866（6.866〜6.901） | 6.866（6.858〜6.901） | 6.920（6.919〜6.996） |
| Godot all | 2.951（2.491〜4.462） | 2.517（2.387〜3.568） | 4.568（4.553〜4.782） |
| Godot frustum・補助条件 | 3.064（2.665〜3.967） | 2.431（2.274〜3.160） | 4.329（4.321〜4.420） |

Godot allのprocess CPU平均はrun順に2.951389／4.461806／2.491319 ms/frameだった。
最悪の4.461806を0.5 ms単位で切り上げ、**正式な平均CPU参照予算を4.5 ms/frame**とする。
2回目のwall/Nも4.782 msへ増えたがCPUほどの変動ではなく、原因は未特定である。遅いrunは除外していない。
Rendererは両APIともこの改善目標を上回った。旧3.0 msはsetup＋遅延viewport合成p95から導いた異なるscopeの参考値であり、
全Graph構築・native記録・submit・poll/retire・返却へ課す必達予算ではない。
CPU meanの差を同一仕事量の効率比へ読み替えず、4.5 msもframeごとのdeadlineや安定性保証にはしない。

**詳細timer/query有効**の別process群では、全process CPU平均の3 run中央値（範囲）は
Vulkan 7.188（7.144〜7.196）、D3D12 6.858（6.849〜6.910）、Godot all 2.891（2.821〜2.917）ms/frameだった。
独立runの変動が含まれ、on/off差をそのまま計装overheadにしない。端点時計は逐次読取りであり、
最初の返却配列構築が窓内、最後が窓外になる有限の費用とずれもある。100 ns単位は精度の保証ではない。

次は有効runのsampleごとの経過時間／GPU観測である。単位はms、p50は3 run中央値、p95はrun間範囲、p99は最悪run。
setupは現在draw、viewport/GPUは遅延結果なので、sample位置を同じproducer frameとみなさない。

| 対象と区間 | p50中央値 | p95範囲 | 最悪p99 |
|---|---:|---:|---:|
| Renderer Vulkan active host | 6.917 | 7.741〜7.956 | 9.371 |
| Renderer D3D12 active host | 5.064 | 5.999〜6.219 | 8.288 |
| Renderer Vulkan GPU | 7.390 | 7.493〜7.525 | 7.544 |
| Renderer D3D12 GPU | 7.037 | 7.132〜7.148 | 7.174 |
| Godot all pre/post draw elapsed | 4.523 | 4.633〜4.807 | 5.060 |
| Godot all 現在setup | 0.006 | 0.011〜0.012 | 0.023 |
| Godot all 遅延viewport CPU | 1.480 | 1.859〜2.447 | 2.993 |
| Godot all 遅延GPU | 4.543 | 4.608〜4.801 | 5.019 |

Godot all・timing有効の最悪GPU p95は4.801 msで、**GPU参照予算は5.0 ms**となる。
通常時のGodot all pre/post draw平均は3 run中央値4.515 ms、p95は4.658〜6.005 msだった。
旧CPU合成では欠けていたnative記録・submit・次slot待機/回収を含むが、これはcharged CPUとは別のelapsedである。
Godot反復画像88比較は固定profile（RGB差1 code以内・変更16画素以内・alpha完全一致）を満たした。
最大5画素・1 codeの差があり、全PNGのbit一致とは言わない。Rendererの反復画像も既存profileを通過した。

通常Rendererの全ROI charged CPU/Nは3 run中央値でVulkan 7.135／D3D12 6.875 msだった。
全ROI wall/Nは7.268／6.926 ms、最終drainと境界bookkeepingのtail総時間は各run
Vulkan 10.624〜12.689 ms／D3D12 9.946〜10.664 msで、すべて残している。tailを純粋なGPU待機とみなさない。
定常wall/Nの逆数の中央値は137.713／144.506 frame/sであり、offscreen throughputである。
iteration間隔p99は9.686〜12.024／9.223〜11.492 msだった。Godot allの通常post-draw間隔p99は4.913〜7.919 ms。
Rendererは今回のp99で60 frame/s相当の16.67 msを下回るが、120相当の8.33 msを超えた。
個別frameの最大や観測完了latencyは別途生sampleに残し、p99達成を全frame無停止の保証にはしない。
CPUとGPUを足してFPSを求めず、build-to-observed-completion latencyやoffscreen throughputを実表示FPSへ読み替えない。
ゲーム処理・scanout/input latencyを含む実表示の最終達成は未確認である。

### 残る費用と改善の範囲

詳細計測有効のrun平均の範囲は、Graph buildがVulkan 0.849〜0.889／D3D12 0.835〜0.856 ms、
native prepareが0.718〜0.732／0.241〜0.247 ms、native recordが0.618〜0.644／2.643〜2.694 msだった。
poll呼出しelapsedは4.160〜4.241／0.976〜1.010 ms、明示yieldは0.206〜0.210／0.855〜0.879 msである。
active hostは非重複phaseの和であり、loop/sample bookkeepingを含む全費用ではない。
native timerはcaller区間に、poll呼出しとyieldはpoll/retire区間に内包される。phaseのp95同士も加算しない。
Godotのblocking acquire/fence待機とRendererのnonblocking poll/yieldは同じ待機方針ではなく、
process CPU差からどちらかの純粋な描画費用やblocked時間を逆算しない。

新protocolの未最適化baseline `eed95cc` も、同じ入力・画質・route・3,600/1,800 frame・CPU policyで
二API各3独立processを収集した。通常stationary process CPU平均のrun中央値は
Vulkan 7.240→7.127 ms（−1.56%）、D3D12 6.953→6.866 ms（−1.25%）だった。
Vulkanのrun範囲は7.161〜7.274→7.083〜7.222 msで重なる。D3D12は6.927〜6.970→6.866〜6.901 msだった。
Graph build短縮に対してpoll/yieldが増え、全CPU改善は小さい。独立した時系列cohortであり、
A/B交互収集や統計的信頼区間ではないため、この小差を保証率や一意な最適化寄与とはしない。
別の同一旧境界による局所改善比較と、一般Graph入力での代償は[Graphの記録](rendergraph.md#rendergraph-hotspot-optimization)へ分けた。

この比較後のD3D12 record（`sashiko-c4y`）、影・PBR（`sashiko-7ft.8`）、poll/retireの候補は
[120 FPSに向けた追加計測](#bistro-120-performance)に記録する。
比較値だけからaliasing、複数queue、vendor固有方式の利益を結論づけない。
Renderer Neutral／post-tonemap FXAA／consumer IBLと、Godot AgX／pre-tonemap FXAA／native IBL・BRDF・
PCF・caster判定・depth prepass・batching・表示の差、素材mip画素の差は残る。
この比較には AgX 追加、Lumberyard の見え方変更、[外部 Bloom](#bistro-bloom-fixture)、[B5 の表示・操作・時間方向の受入](#bistro-b5-acceptance)を含めていない。
長時間soak、他機材、物理VRAM常駐、実OOM/device loss注入は未実行である。

<a id="bistro-bloom-fixture"></a>

## 外部Bloomの小HDR入力（B4）

`sashiko-7ft.5.1`。標準forward recipeのscene-linear callbackと利用側が直接構築するGraphで、
同じ外部Bloomの無効・テント・ボックスをそれぞれ確認した。RTX 3060でstrict／shippingを
最適化済みの別processとして実行し、9×5 RGBA16Fの6出力（各360 byte）を各APIで独立期待値に照合した。
Vulkan/D3D12は全出力でbyte一致。一定色は厳密一致、端に明部を持つ入力では交換による出力差とalphaの保持を確認した。
strictのVulkan Core/SyncValとD3D12 Debug Layer/GBVは実効で、最終native解放後の診断は両APIでゼロだった。
CPU契約試験2件でculling、不適合format、未初期化read、Graph slot返却を確認し、固定SDKでshader生成物を再照合した。
[再現手順](../guides/development.md#bistro-bloom-fixture)。

### 全Bistroへの露出前統合

`sashiko-7ft.5.2`。Windows／RTX 3060で全素材`full-a3`と`ibl-final`、1080p、2 in-flight、
8 warmup＋24定常frame、両API×strict／shipping×Bloom 3設定の12 processを逐次実行した。
7固定視点と巡回7サンプルで、API間のHDR・depth・SDR各42件、Bloom後HDR 28件の比較が通過した。
同APIのstrict／shippingはbyte一致し、Bloom設定間で前段HDR・depth・HDRのalphaを保持した。
無効→テント、テント→ボックスのSDR差を、各APIで固定6視点と巡回7サンプルすべてで確認した。
テントでは複数View、容量拒否と再試行、差し替えと復元を確認し、全12 runの通常窓で
Rust／VMA host／Renderer発行native作成・破棄の観測値はゼロだった。strictは最終解放後まで診断ゼロ。
色変換、固定画質、通常フレームの同期・寿命は共通 Graph に従う。実ウィンドウと長い性能計測は [B5](#bistro-b5-acceptance) で実施した。
コマンド、EXE、各reportと画像は`.tools/b4/`。比較要約のSHA-256は
`15be0ad2f29e04d5827c61f5c0a43ec8c3a6419ba77310b6f6cc942a48bd6c2b`。

<a id="bistro-raster-expansion"></a>

## B5後の描画パイプライン拡張

4× MSAA専用例はRTX 3060のVulkan／D3D12で1×、4×、drawなしの4× clear/resolveを照合した。
1×の部分被覆は0画素、4×の斜辺は両APIとも8画素で、奥に重ねた三角形は深度テストで隠れた。
D3D12の実機検証で1×と4×を区別しない再利用キーを発見し、サンプル数を追加した。
再試験では開発検証付きと製品構成の両方が最終解放時まで診断ゼロで終了した。

全Bistroの1080p・4×・Bloom tentを両API・両構成で実行し、同一APIのHDR・Bloom HDR・SDR captureは完全一致した。
B5の画像閾値を超えた画素は、各2,073,600画素のうちHDRとBloom HDRが各23、SDRが544で、すべて許容範囲に収まった。
実ウィンドウ4実行はresize・最小化・復帰・pending終了に成功し、表示元とoffscreen SDRの比較も量子化許容区間内だった。
`.tools/pipeline-expansion/msaa/smoke-summary.json` のSHA-256は
`592b67f38069889a54a6a4ddd60cfeeec8b7709e8bd6e24c5fc9437f4599fbed`。
別実行で24 warmup後に1,800フレームずつ巡回した。両API・両構成の確保・再確保・解放と
native資源作成・破棄はゼロだった。巡回要約のSHA-256は `0af0169819ab1b3603984e214e3fc5ba86b33d8e03cfe6c8f38eda3d9f79aaa1`。

MRT専用例は異なる形式の2色出力と深度を検証した。同一パスでinline定数のProgram → uniform bufferのProgram → inline定数のProgramを順に描き、
ブレンド順と深度の期待画素をVulkan／D3D12の両構成で照合した。
全BistroのDeferredとForwardの1080p比較では、同一APIのD32がバイト一致した。B5閾値を超えた画素は
HDRの485画素とSDRのVulkan 1,871画素／D3D12 1,861画素で、各2,073,600画素の許容範囲内だった。
DeferredのAPI間比較と同一APIの検証あり／製品構成も照合した。実ウィンドウではresize・最小化・復帰・pending終了と
表示元／offscreen出力の量子化区間を確認した。要約のSHA-256は `d42c59224b84e9fadbe2c110db1a8f5c4981bc1bee2b3d63461bd61695c51f84`。
既定のForward 1×は両APIで同じ視点のB5出力とHDR、Bloom HDR、深度、SDRがバイト一致した。

Forward+のタイル一覧とGPUの視野カリングはCPU参照の境界ケースと照合した。直接インスタンシングは
先頭以外から描画するインデックス範囲と左右の材質を確認し、間接描画は全可視・全不可視・混在とグループ境界を直接描画と比較した。
いずれもRTX 3060のVulkan／D3D12で開発検証ありと製品構成の実GPU試験が通過した。

全BistroのForward+と全ライト参照、同じ24配置のインスタンシングと個別描画を、1×／4×の両方で比較した。
Vulkan／D3D12、開発検証あり／製品構成の各組でHDR、Bloom HDR、SDRと1×のdepthがバイト一致した。
32回のオフスクリーン実行の通常区間は確保・再確保・解放とnative資源の作成・破棄がゼロだった。
Forward+とインスタンシングの実ウィンドウ16実行は、リサイズ、最小化、復帰、処理中の終了と
1080p出力のsRGB許容量内の一致を確認した。全48実行でnative診断はゼロだった。
`.tools/pipeline-expansion/staged/staged-comparisons.json`のSHA-256は
`c522cccbfcd76888773796957706bcb45628e36f0877aa7dcf7149389036cb5f`。

全Bistroに用意した127グループ、1,476プリミティブについて、共有ジオメトリの直接描画とGPUカリング後の間接描画を比較した。
Forward 1×のHDR、Bloom HDR、SDR、深度は、両API・両構成の各組でバイト一致した。
オフスクリーン8実行の通常区間はRust／nativeの確保・解放ゼロだった。
間接描画の実ウィンドウ4実行は同じ表示とライフサイクルの条件を満たし、全12実行でnative診断はゼロだった。
`.tools/pipeline-expansion/combined/combined-comparisons.json`のSHA-256は
`c901e4374cfa64c48051eb7b259b5627bc9e861b1ef9f333a8fe953b0c968957`。

全Bistroの巡回を、Deferred 1×、Forward+とインスタンシングの1×／4×、
Forward 1×／Deferred 1×／Forward+ 4×に間接描画を組み合わせた計8通りで検証した。
両API・開発検証あり／製品構成の32実行は、1080p実ウィンドウで24 warmup後に各180フレームを表示した。
全実行でRustとVMAホストの確保・再確保・解放、およびRendererが発行するnative資源の作成・破棄はゼロだった。
既存資源のresetは別に計上した。処理中の終了を含めて、native診断はゼロだった。
`.tools/pipeline-expansion/memory-routes/summary.json`のSHA-256は
`47a6e47a0d2228d26549596a1915f3effdac34d08be20e0282ad41c9e010a060`。

### 1080p巡回の性能比較

B5と同じWindows 11、Core i5-14600KFのPコア、HighQoS、Balanced電源プラン、RTX 3060（driver 610.88）を使った。
`2ca3c58`の製品ビルドでGPUタイミングを有効にし、同じ全Bistro、1080p実ウィンドウ、VSync off、Bloom tent、2 in-flightに固定した。
各構成・APIは独立processを3回起動し、毎回120 warmup後の600フレームを記録した。

| 描画構成 | Vulkan フレーム間隔 p95 | D3D12 フレーム間隔 p95 | Vulkan Graph GPU p95 | D3D12 Graph GPU p95 |
|---|---:|---:|---:|---:|
| Forward 1× | 6.314 ms | 5.947 ms | 5.891 ms | 5.328 ms |
| Forward 4× | 7.417 ms | 6.916 ms | 6.962 ms | 6.342 ms |
| Deferred 1× | 5.094 ms | 5.192 ms | 4.622 ms | 4.473 ms |
| 全ライト参照 1× | 11.844 ms | 11.825 ms | 11.161 ms | 11.052 ms |
| Forward+ 1× | 8.364 ms | 7.969 ms | 7.988 ms | 7.206 ms |
| 全ライト参照 4× | 14.506 ms | 14.983 ms | 13.953 ms | 14.054 ms |
| Forward+ 4× | 10.249 ms | 9.848 ms | 9.669 ms | 8.925 ms |
| 24回の個別描画 1× | 6.344 ms | 5.978 ms | 5.906 ms | 5.341 ms |
| 1回のインスタンス描画 1× | 6.415 ms | 5.934 ms | 5.915 ms | 5.335 ms |
| 共有ジオメトリ・直接 1× | 6.197 ms | 5.896 ms | 5.594 ms | 5.112 ms |
| 共有ジオメトリ・間接 1× | 6.792 ms | 6.123 ms | 6.283 ms | 5.285 ms |

値は各processで求めたp95の3回中央値。Forward+は同じ64灯の全ライト参照からフレーム間隔p95を29〜34%短縮した。
Forward 4×のフレーム間隔p95は1×から約1.0〜1.1 ms増え、ドレイン時のOS報告GPU使用量の中央値は約171〜174 MiB増えた。
Deferred 1×はこのシーンのForward 1×よりフレーム間隔p95が0.76〜1.22 ms短く、同GPU使用量は約101〜125 MiB多かった。
24配置を1コマンドにまとめた場合、フレーム間隔p95の変化は両APIとも0.08 ms以内だった。

同じ共有ジオメトリと材質順の間接描画は、直接描画よりフレーム間隔p95がVulkanで0.595 ms、D3D12で0.227 ms長かった。
グループ別のテンプレート転送・エンコードとGPUカリングを含む。VulkanのGraph prepare平均は0.405 → 0.517 ms、
record平均は0.363 → 0.421 msだった。D3D12のGraph record平均は1.115 → 1.097 msだった。
Graph GPU p95には固定スロットの実行も含まれる。Bistroではこの構成を `--submission indirect` で選択する。

66実行の報告と各フレームの生データは `.tools/pipeline-expansion/performance/` に保存した。
`cohort-summary.json`のSHA-256は `96790497a5560b761752ce52a5ce4929286e244d412e22396499540318ad0983`。
[再現手順](../guides/development.md#bistro-b5)

<a id="bistro-120-performance"></a>

## Bistro B3の120 FPS目標と高速化

`sashiko-7ft.12`。固定B3の全Bistro、1920×1080、巡回route、2 in-flight、Core i5-14600KF／RTX 3060
（driver 610.88）で、各通常release runのフレーム間隔p99が8.33 ms以下を目標とする。
素材cook、IBL、影、FXAA、定常CPU測定境界を[正式比較](#bistro-b3-performance)から引き継ぐ。
通常性能では詳細timer/queryと追加検証、memory計装を無効にし、Pコア論理CPU 0〜11とHighQoSの
native読戻し後に開始する。3,600 warmup／1,800測定frameを使い、負荷のある収集・buildを直列化する。

### ベースラインと診断

`3d8369d`から通常releaseを再ビルドし、各APIの初回p99はVulkan 8.860 ms、D3D12 9.175 msだった。
同じ実行物の別processで詳細timer/queryを有効にし、600 warmup／600測定frameで影とAAを独立に切り替えた。

| GPU p95（ms、各1 run） | 通常の影・AA | 影のみoff | AAのみoff |
|---|---:|---:|---:|
| Vulkan | 7.414 | 3.012 | 7.350 |
| D3D12 | 7.095 | 2.562 | 6.982 |

影を無効にした診断の差は、CSM描画とPBR内のPCFなどを含むGPU区間全体の差である。
影とAAを有効にした診断のnative record平均はVulkan 0.671 ms、D3D12 3.199 ms、
利用側のpoll呼出しelapsed平均はそれぞれ4.118 ms、0.807 msだった。
GPU完了前のpoll反復も区間に含まれ、CPUのwait・native record・GPU時間を合算しない。
診断の画像条件とタイマー状態は通常性能の合否判定から外す。

### 個別候補の比較

画質設定を揃えた詳細計測の別process（600 warmup／600測定frame）で、2種類の変更を独立に比較した。
CSMの影マップ外のcasterを除外した`8ea44c2`では、GPU p95がVulkan 7.405→6.999 ms、
D3D12 7.072→6.629 msだった。D3D12のRaster読み取り専用入力を暗黙昇格・減衰させた`5f54143`では、
native record平均が3.062→1.203 ms、GPU p95が7.072→7.107 msだった。この条件のD3D12プロセスCPU平均は
7.031 msで、record短縮後もGPU完了までのpollを含む。各候補・APIで、route先頭＋7固定視点のHDR・SDR・
depthと4枚の影を含む56 planeを同APIの変更前と照合し、すべてbyte一致した。

主カメラの視錐台外にあるPBR描画も除外した`14430eb`では、route先頭の描画が1,591→1,189件となった。
CSM変更後との比較でGPU p95はVulkan 6.999→6.938 ms、D3D12 6.629→6.477 msだった。
両APIの各56 planeはbyte一致し、Vulkanの単回frame間隔p99は8.567→9.500 msと変動した。
GPU p95や描画数に加えて、通常版でのフレーム間隔で120 FPS相当を判定する。

回収前にGraphを構築・compileする実験`8b352d2`は、計測器off、600 warmup／600 frameの同一実行物で比較した。
p99はVulkan 10.321→9.138 ms、D3D12 8.650→8.947 msだった。D3D12が悪化し、CPU時間の改善も小さいため、
回収順の変更は統合候補から外した。

主カメラ・CSMのカリングとD3D12の状態遷移変更を合わせた`4ca8435`の初回通常版A/Bでは、
フレーム間隔p99がVulkan 9.317→8.693 ms、D3D12 9.641→7.666 msだった。
同APIの24 plane（route先頭＋7固定視点のHDR・SDR・depth）は両APIでbyte一致した。

Vulkanの最古submissionに対する明示Fence待機`c55b0f5`を、同一実行物の1,200 warmup／1,200 frameで
poll＋yieldと比較した。プロセスCPU平均は6.432→4.297 ms/frame、iteration p99は9.337→12.310 ms。
Fence待機と同期的な退役を含む呼出しの平均は2.699 msだった。p99が悪化したため採用しない。

直射光の係数が厳密にゼロの画素でだけPBRの影samplingを省く`3e74fd1`では、
同じ影・AA設定の600 warmup／600 frameでGPU p95がVulkan 6.922→6.432 ms、D3D12 6.511→5.924 msだった。
有効な直射光のPCFと出力演算を保ち、固定toolでSPIR-VとDXILを再生成した。両APIの各56 planeはbyte一致した。

### 影サンプリング変更までの通常版A/B

`3d8369d`と`3e74fd1`を、通常releaseの二API×変更前後×独立3 process、計12 processで交互に実行した。
各runのフレーム間隔p99と、定常区間のプロセスCPU時間・throughputの3 run中央値は以下のとおり。

| API | 前 p99（ms） | 後 p99（ms） | CPU平均（ms/frame） | throughput（frame/s） |
|---|---|---|---:|---:|
| Vulkan | 10.151 / 9.271 / 9.400 | 8.335 / 9.179 / 9.411 | 7.248 → 6.250 | 137.05 → 158.98 |
| D3D12 | 9.536 / 10.206 / 10.177 | 7.996 / 7.660 / 7.556 | 6.901 → 5.773 | 143.21 → 171.17 |

D3D12は全3 runでp99予算を満たし、Vulkanは最速runも丸め前の8.335234 msで8.33 msを超えた。
変更後6 runのroute先頭＋7固定視点のHDR・SDR・depth計144 planeは、同APIの変更前とbyte一致した。

### 再描画が不要な影マップの再利用

固定B3の各cascadeで、GPUへ渡す行列16要素のbit列とcaster条件が一致する場合にD32を再利用する。
同一実行物`d8821ff`の1,200 warmup／1,800 frame、通常releaseの比較で、iteration p99は
Vulkan 8.354→6.761 ms、D3D12 7.081→6.192 msだった。
両APIでcascade別hitは238／803／1,207／1,575回、合計3,823／7,200回（53.1%）。
CPU平均はVulkan 6.189→4.497 ms/frame、D3D12 5.747→4.071 ms/frameだった。
同じ条件の固定カメラの厳格検証では全cascadeがhitし、両APIのHDR・SDR・depth・4枚の影が
毎frame描画する経路とbyte一致した。再利用を通常経路に選び、`--redraw-shadows`で比較用の毎frame描画を選べる。

同じ全量routeの単回候補では、Graph構築先行がVulkan p99 8.416→8.205 ms、
非ブロッキング回収の試作が7.923 msだった。通常経路には影マップの再利用を採用した。

### 最終通常版の120 FPS判定

影マップ再利用を既定にした`2c85dba`を、同じ機材・素材・画質・route・CPU設定で両API各3 process実行した。
比較前の3 runは上の交互収集で採取した`3d8369d`であり、最終版は別の連続収集である。
最終版の詳細timer/queryはoffで、各runは3,600 warmup／1,800測定frame、2 in-flight。

| API | 変更前 p99 範囲（ms） | 最終版 p99（ms） | 最終版CPU平均の中央値（ms/frame） | 最終版throughput中央値（frame/s） |
|---|---:|---|---:|---:|
| Vulkan | 9.271〜10.151 | 6.666 / 6.690 / 7.085 | 4.462 | 221.10 |
| D3D12 | 9.536〜10.206 | 6.221 / 6.243 / 6.145 | 4.054 | 244.09 |

**両APIで全3 runがフレーム間隔p99 ≤ 8.33 msを満たした。** CPU平均も両APIでGodot基準の4.5 ms/frame以下だった。
最終版の各runで238／804／1,208／1,576回、合計3,826／7,200回（53.1%）のshadow再利用を観測した。
route先頭を再captureした時点では、各runで1枚を描画し3枚を再利用していた。
最終版6 runのHDR・SDR・depth計144 planeは同APIの変更前とbyte一致した。
この比較は固定機材のオフスクリーン描画に限る。実表示は [B5](#bistro-b5-acceptance) で別に測定した。ゲーム処理、他機材や長時間の連続稼働は未計測。
生sample、artifactのSHA-256、CPU policyの読戻しを`.tools/b3-120/formal-default/`へ保管した。

### 厳格検証と通常フレームのメモリ

最初の全量D3D12 strictでは、2 in-flightの24測定frameにRustの確保と解放を各6回（各384 byte）観測した。
同じ実行物で`--redraw-shadows`を指定した対照は各0回だった。
`59a691b`で、D3D12診断履歴の保持先が確定してからメッセージ本文をコピーするようにした。
保持上限で破棄する通知の確保・解放が消え、同じ再現条件で各0回となった。
警告・エラー・callback失敗は0で、変更前後のHDR・SDR・depth・影の56 planeはbyte一致した。
変更は`d3d12-diagnostics`を有効にした構成の診断履歴だけに適用する。

修正後に通常性能版と同じfeature・target先でBistroを再ビルドし、PEの全ロード対象sectionが
`2c85dba`の計測用実行物とbyte一致することを確認した。
厳格構成で再利用と再描画が混在するrouteから1枚再利用・3枚再描画したcaptureを取得し、
両APIで毎frame描画する対照とHDR・SDR・depth・4枚の影がbyte一致した。

全量受入ではstrict／Disabled×二API×独立3 processの計12 runが成功した。
7固定視点・route先頭、影、AA-off、差し替え、同時View、容量不足と回復を含む画像比較1,360件が通過した。
同APIの反復とstrict／Disabledはbyte一致し、両APIの比較は既存のscene profileを適用した。
通常区間のRust・VMAホスト確保／再確保／解放、native資源／メモリの作成／破棄は全runで0。
厳格構成はVulkan Core／SyncVal、D3D12 Debug Layer／GBVの実効と最終解放時の警告・エラー0を確認した。
両構成のrelease workspace試験、Bistro CPU／実GPU試験、owned/custom Raster・深度・一般資源の実GPU試験、
D3D12ウィンドウ・resize・pending終了、fmtとall-target Clippyを実行した。
受入の生report・比較結果は`.tools/b3-120/final-validation-checked/`へ保管した。

<a id="bistro-residency"></a>

## Bistro全素材のメモリ・差し替え受入（B2）

`sashiko-7ft.3.3`。source `b5480f60b4fe1b26b38f404087b3e3d3801c70b7`の最適化releaseで、
Vulkan／D3D12へ同じ全Bistroを載せ、メモリ観測と変更境界の検査を追加した。
[共有データ](assets/bistro-residency.json)はsource／EXE／cook hash、全report、固定profileによる全比較を保持する。
[再現手順](../guides/development.md#bistro-residency)と[観測の意味・保証境界](../design/implementation-policy.md#bistro-residency)を参照する。

Windows 11、Core i5-14600KF、RTX 3060 12 GiB、driver 610.88、Rust 1.99.0。
全1,296 mesh／1,591 primitive／132材質／405画像・3,529 mip／2,832,120三角形と4枚のdefault画像を保持した。
cook manifestは既存の`d74e9863328c238ea4b2a8fc5b617fe28879acf904a46d6b59b4b6874488d4f5`で、
素材の省略、圧縮形式の変更、元alphaのoverrideはない。B2のsun＋定数ambientによるPBRである。

小fixtureと1080p全Bistroを、それぞれ二API×strict／Disabled×独立2 processの計8 run、合計16 runで直列受入した。
全量は通常窓24 frame＋warmup 8、2 in-flight、7固定視点を使う。両構成に独立した`memory-profiling`を追加し、
strictだけRenderer追加検証、Vulkan Core／SyncVal、D3D12 Debug Layer／GBVを要求した。
Disabledは追加検証・専用native診断を除外し、native要求をDisabledとした。
最終native ownerの解放後まで警告・エラー・callback失敗はゼロ。観測用構成の時間を通常release性能とは扱わない。

### 観測した確保量

以下は全量4 run/APIの準備後〜検査後で同じだった値。変更検査用の画像13枠・材質1枠、
同時Viewのcapture/readback容量も含む3,746物理registry枠の予算で、最小の通常描画必要量ではない。
登録済みの論理byteは両APIで5,184,373,768 byte（4.828 GiB）。画像はpacked texel量で、native確保量とは異なる。

| 観測 | Vulkan | D3D12 |
|---|---:|---:|
| native Allocation／committed resource件数 | 3,748 | 3,755 |
| VMA Allocation／committed資源の確保要件 | 5,433,374,144 byte（5.060 GiB） | 5,744,099,328 byte（5.350 GiB） |
| VMA block／committedの暗黙heap件数 | 138 | 3,755 |
| VMA block確保量／committed確保要件合計 | 5,716,431,872 byte（5.324 GiB） | 5,744,099,328 byte（5.350 GiB） |
| OSのdevice-local／local segment使用量 | 5,597,736,960 byte（5.213 GiB） | 5,348,818,944〜5,356,425,216 byte（4.981〜4.989 GiB） |
| 同じ照会の動的budget | 11,890,851,840 byte（11.074 GiB） | 11,890,851,840 byte（11.074 GiB） |

Vulkanはheap別の値を保存し、複数memory typeが参照するheapを重複加算しない。
`bufferImageGranularity`／`nonCoherentAtomSize`も保存した。D3D12の資源alignmentは全て64 KiBだった。
D3D12 DEFAULT／UPLOAD／READBACKの必要量は、それぞれ5,499,977,728／44,957,696／199,163,904 byte。
Vulkanのupload/readback容量は各66,371,584 byte、観測high-waterは22,369,792／66,355,200 byte。
D3D12の準備容量はupload合計44,768,768 byte、readback合計199,090,176 byte。
共通の同時capture予算を各result arenaへ渡す保守的な予約も含む。D3D12 live使用byte/high-waterは未観測で`null`のまま残した。

VMA blockとD3D12のnative確保要件、driverのusage推定・OSのprocess会計値は異なる範囲であり、
差額をそのままdriver overheadやallocatorの性能差にはしない。物理pageごとのVRAM常駐・evictionは測定していない。
budgetは変動する目安で、B3用に予約された余裕でも次の確保成功の保証でもない。
今回の全素材・変更用予算で不足や増加傾向を認めなかったため、VMA既定pool/suballocationとD3D12 committedを維持する。
追加allocatorの導入は不要と判断した範囲をこの条件に限定し、性能上の優越や他GPUでの収容は主張しない。

### 変更・容量・通常frameの確認

- street／material-detailの二つのViewを完了観測前に投入し、HDR／SDR／depthを逐次実行の参照と全byte一致させた。
- 2実行枠を使用中の3件目は`ExecutionSlots`／`ReleaseOwners`の型付き不足。必要件数が未取得の`None`は補完しない。
  一件の結果・owner返却後に同じplanを再試行し、参照画像との一致を確認した。暗黙の増設・GPU待機はない。
- 全素材を保持し、Vespa材質4・画像14の全12 mipと材質bufferを4回差し替えた。
  画像だけの差し替えと、その後の材質変更でHDR／SDRがそれぞれ非ゼロ画素変化し、depthは不変だった。
  旧pending描画は元画像と全byte一致し、古い画像／buffer planは型付きのstale拒否、新しいsnapshotのrefresh後に描画できた。
- 各mipを別Viewからnearest samplingし、全texelのRGBを独立した定数期待値と1 code以内で照合した。
  元画像のalphaは維持し、probe出力alphaは255を確認した。これは全供給画像を変更する試験ではなく、
  全素材が存在する状態で選択画像の全mipを変更する試験である。
- 各回の復元後にHDR／SDR／depthが参照と全byte一致し、native件数・必要byte・block量と論理所有量が横ばいだった。
  回収後の未登録保持byteは0。pendingとは完了が未観測という意味であり、実GPUがその瞬間も実行中という時間仮定を置かない。

同API反復はbit一致、二APIは既存のfixture／scene profileを変更せず全画素・全channelで比較した。
変更中・復元後・容量回復後・同時View・選択mipも含め、fixture 80件、全量224件の比較が全て成功した。
各runの通常窓はGraph build/compile/submit/poll/retire/result返却を含み、Rust 4種・VMA host 3種の
確保／再確保／解放とnative作成／破棄8種が全て0。resetは別計上し、setup／shutdownの正の対照も確認した。
追加scan、OS照会、資源変更、capture、file I/Oはこの窓の外にある。

最適化workspace CPUはstrict 405件、shipping 391件（example・doctestを含む）、Bistro Python 96件成功
（Windows symlink権限による既存CPU試験1件skip）。両API併用のClippy、fmt、通常PBRの材質・alpha／paired geometry、
一般資源のpending更新・履歴・working set再準備も確認した。native OOM／Device lossの注入、
この B2 測定には物理ページの常駐、D3D12 staging の live high-water、[B5 の最終巡回・表示・操作](#bistro-b5-acceptance)を含めていない。
Vulkanの追加metrics単体試験は厳格native検証を前提とし、strictで成功した。
Disabledで呼んだ一回はこの前提のassertで停止したため、shippingの受入に数えていない。
Disabledのメモリ照会・資源変更は、上記の独立したBistro受入で確認し、単体試験の検証条件は緩和していない。

<a id="godot-bistro"></a>

## GodotによるBistroの性能目標の校正

`sashiko-yxz`。Godot 4.7.2 Standardの公式Windows x86_64 release templateを用い、
既存の全量Bistroと固定camera routeを描画する比較用プロジェクトを追加した。
Windows 11 Home 10.0.26200、Core i5-14600KF、RTX 3060 12 GiB、driver 610.88。
Godotの実行version/hashは`4.7.2.stable.official.ed1daf0bf`、実Vulkan APIは1.4.341である。
RendererのVulkan 1.3 baselineと同一のnative機能集合を意味しない。
[再現手順](../guides/development.md#godot-bistro)、[生sampleと集計](renderer/godot-bistro.json)、
[予算の適用範囲](../design/implementation-policy.md#godot-performance-target)を参照する。

### 固定条件と実行identity

計測用sourceは専用ブランチの`36a7a99bde49cf724e4924071cb3bbddb8a05967`。
SHA512確認済みの公式配布物から`--export-release`でEXE/PCKを作成し、全runで同じ組を使った。
EXE SHA256は`d34d36f3be1a6c49c56525ae86469b92e4f417ddf0b43cf00dd80c385c4b0562`、
PCKは`67595e3d5cbbf0ea92c3d92c418a300d593dc0f60142698450cbeea109b7f744`。
editor・template・project source・conditions・全407 glTF/buffer/PNGのhashもJSONへ残した。

1920×1080固定内部viewport、Forward+、明示Vulkan、VSync/FPS上限なし、
LOD/occlusionなし、太陽＋diffuse ambient 0.03、影/IBL/AA/Bloomなし、linear tone mapping/exposure 1とした。
元のalpha、normal/ORM/emissive、両面材質はGodotのglTF取込を使用した。
全1,296 mesh instance、1,591 surface、2,832,120 triangle、132材質、405画像がロードされた。
glTF authoring lightは無効にして固定太陽だけを作成する。

`all`はfrustumを含む全geometry cullingを無効にし、Rendererの現行全primitive描画に近い負荷を与える。
`frustum`はGodotのfrustum cullingを使う。scene資源は両条件とも全量ロードする。
固定60Hzの入力routeをframe番号で進め、warmup 3,600 frame（二周）後に1,800 frameを計測した。
各culling条件×viewport timer/queryの無効/有効×独立3 process、計12 runを順序を回して直列実行した。
他セッションのbuild/GPU試験はユーザーと待機を調整し、計測中にcook/build/画像解析を並行しなかった。
clock/affinity/power設定や一般desktop負荷は固定せず、OS全体のscheduler/stack traceは取得していない。

### CPU・GPU・frame間隔

単位はms/frame。平均列は各runのframe平均を取った後の3 run中央値であり、
p95/p99列は各runの個別frameのpercentileの最小〜最大である。
run平均のpercentileや、CPU/GPU時間を合計したframe時間ではない。

| 条件 | 平均のrun中央値 | 各runのp95範囲 | 各runのp99範囲 |
|---|---:|---:|---:|
| 全量・通常frame間隔 | 4.185 | 4.918〜8.884 | 6.386〜10.630 |
| frustum・通常frame間隔 | 3.870 | 4.567〜6.593 | 5.337〜8.525 |
| 全量・CPU描画（計測有効） | 1.808 | 2.314〜3.130 | 3.350〜4.727 |
| 全量・GPU（計測有効） | 4.020 | 4.718〜4.749 | 4.797〜4.874 |
| frustum・CPU描画（計測有効） | 1.318 | 1.964〜2.107 | 2.748〜3.136 |
| frustum・GPU（計測有効） | 3.767 | 4.449〜4.502 | 4.531〜4.613 |

CPU描画はGodotのglobal setup＋単一viewportのCPU描画時間であり、script/physicsやprocess全体のCPU占有時間を含まない。
GPUは遅れて観測され得るviewport queryで、sample frame番号を厳密なGPU命令のframe番号と解釈しない。
frame間隔は`frame_post_draw`間の単調時計差で、CPU scheduling/pacing等も含む。
実scanoutやinput latencyではなく、headlessのRenderer wall/frameとも直接同一視しない。

全量では全frameが1,706 draw call/2,832,120 primitive、frustumではframe平均1,173.626 draw call/
1,795,236.640 primitiveで、3 runとも同じ分布だった。Godotの統計値とnative call数は区別する。
通常frame間隔の平均を逆数にした値は全量約239、frustum約258 frame/sだが、
全量の3回目はp95 8.884/p99 10.630msであり、安定240 FPSや安定120 FPSの証拠ではない。
このrunは不都合な値として除外せず、原因は未特定のまま保持した。

計測有効/無効のframe平均のrun中央値比は全量+0.87%、frustum -0.35%だった。
独立process間の変動を含む記述値であり、負の差は高速化でなく、query単独の費用や上限を保証しない。
無効runのCPU/GPU値は収録しない。releaseの`static_memory_bytes=0`は利用不能なcounterで、
CPU使用量ゼロを意味しない。Godotのvideo monitorは3,948,388,912 byte、texture 3,804,301,824 byte、
buffer 124,799,072 byteだったが、実VRAM常駐やnative確保event数として扱わない。

### 暫定目標と確認範囲

このB2条件の旧参考値はCPUのsetup＋遅延viewport合成p95 3.5ms、GPU p95 5.0msである。
全量・計測有効の最悪run p95を0.5ms単位で切り上げた過去値であり、CPUの3.5msを
Rendererのbuild/compile/prepare/record/submit/poll/retire/返却全体へ課す根拠にはしない。
現行B3の全process charged CPU/frame平均とは集計範囲も機能条件も分け、
必須同期/寿命/容量/安全性の処理を除かない。

frame間隔の暫定基本目標は**60 FPS（各runのp99 ≤16.67ms）**、追加目標は
**120 FPS（同p99 ≤8.33ms）**とする。通常runの最悪p99 10.630msは前者に約6.04msの余裕を残すが、後者を超える。
このため平均約239 FPSをそのまま目標に採用せず、120 FPSの安定維持は追加調査の対象とする。
これはB2条件の描画基準であり、影・IBL等の追加後、ゲーム処理込み、別機材、実表示の保証ではない。

固定7視点＋route先頭の8画像は全12 run、計96画像で、各視点のPNG hashが条件・反復をまたいで完全一致した。
Godot内の再現性とculling/query設定による画像不変を確認した範囲であり、
Rendererとのpixel一致や全1,800 route frameの画像比較は行っていない。
Godotのmesh形式・base-only材質画像・材質BRDF/depth prepass・表示は、Rendererのworld-space stream/
元DDS mip/clip精度契約とは異なる。GPU差をGraph単体の費用へ帰属しない。

別の短いrelease runは`--gpu-validation`を有効にし、4条件とも120 warmup＋60 frameで成功した。
各logでSDK 1.4.341.1の`VK_LAYER_KHRONOS_validation`がアプリケーションから有効になったことを確認し、
warning/error/VUIDは0。正式版とproject sourceのhashは同じだが、PCK hashは異なるため同一artifact試験とは呼ばない。
SyncValの明示有効化は行っていない。Renderer側の既存Core/SyncVal受入を代替しない。
CPU証拠受入6試験、固定条件検査、実行後のhash・全sample再集計が成功し、
再生成した基本証拠JSONもbyte一致した。最新main取込後のHTMLは17 page・2,369 local link/resource/fragmentを確認した。
既存mdbook-mermaidのmdBook版警告は残るが、生成とリンク確認は成功した。
他GPU/OS、長時間soak、OOM/device loss、GPU利用率・clock・schedulerによる外れ値原因、
この校正では Godot の allocation event 観測、B4 相当の描画と最終表示の受入は未実行である。
このB2校正に含めなかったIBL・影・HDRの確認は[B3 の受入](#bistro-lighting)を参照する。

<a id="bistro-pbr"></a>

## Bistroの実行用cookと二APIのForward PBR

`sashiko-7ft.3.1`／`.3.2`と、実装後レビュー・計測の`sashiko-bj6`。
利用側の`examples/renderer-scenes/pipeline/bistro/cook.py`と`bistro` exampleを公開Graphへ接続した。
Model／scene／材質recipeをRenderer本体へ追加せず、同じcook・camera・shader契約をVulkanとD3D12で実行する。
実行方法は[開発ガイド](../guides/development.md#bistro-pbr)、
現在の境界は[実装方針](../design/implementation-policy.md#bistro-runtime-cook)を参照する。

### 素材・取込の保証

固定Bistro入力の全1,296 mesh、1,591 primitive、132材質、405画像、2,832,120三角形を保持した。
実行用は48 byteのworld-space position／normal／tangent／UVと、primitiveごとのu32 indexである。
MikkTSpaceのper-corner結果を再indexし、非一様変換・反射のnormal／tangent／sign／windingを処理する。
2,900,027頂点、139,201,296 byteの頂点と33,985,440 byteのindexになった。
元の19退化面・27,956退化UV面も削除していない。
有限のゼロ接線486 cornerには理由を記録したfallbackを使い、うち474件は実素材の投影角度重みの消失である。
非有限値やMikk生成失敗をfallback成功に置き換えない。

全405 DDSの供給済み3,529 mipを再サンプルせず復号し、baseは固定PNGと全画像で完全一致した。
raw mip count 0のnormal 20件は全て1×1であり、欠落mipの補完ではない。
色はnative sRGB sampling、normal／ORMはlinear dataとして扱い、BC5の正Z復元とgreen反転は全供給mipへ適用する。
画像のpacked合計は5,011,178,404 byteで、native確保量やVRAM常駐量とは区別する。
alpha分類120 opaque／7 mask／5 blend、glass 12段とlabel 5段の全ゼロalphaを保持した。

独立した全量cook 2回は125.047秒／138.162秒で、manifestと全payload hashが完全一致した。
manifest SHA-256は`d74e9863328c238ea4b2a8fc5b617fe28879acf904a46d6b59b4b6874488d4f5`。
独立レビューでも全mesh／node／primitive／材質／画像／sampler対応に欠落・重複を認めなかった。
Rust側も取込時に範囲・形式・index最大値・basis・hashを確立し、画像を一枚ずつ検査・uploadする。
`GeometryData`の不変要約をGPUへ引き継ぎ、通常drawのためのindex本文保持・再走査を避ける。
元のCPU geometryとupload ownerはGPU完了後、通常frame窓へ入る前に返す。

### PBRと実装後レビュー

B2はGGX metallic-roughness、normal、AO、emissive、両面、MASK／BLENDを実行する。
照明は固定の太陽と明示した定数diffuse ambient 0.03、合成はlinear RGBA16F、
このB2受入のSDRはclampと一度だけのsRGB OETFである。
IBL・影・露出・PBR Neutral・AA は [B3](#bistro-lighting)、Bloom は [B4](#bistro-bloom-fixture) で確認した。
nativeはsRGB・全2D mip chain upload・単一mip／全chain sampling・LinearRepeatを明示準備する。
D3D12の大小bufferと画像は全execution共通の物理class数を指定し、in-flight数で全assetを重複確保しない。
登録資源、記録・GPU・CPU consumerが終わる前に再利用・破棄しない。

レビューで、Vulkanの全mip refresh、D3D12の準備容量縮小、index全量更新の古い最大値、
頂点＋index同時upload容量、実ロードmanifestとidentityの対応、camera入力境界、
fixtureのview照合、Windows拡張pathの包含検査を修正した。
旧D3D12 callerのglobal画像数も、従来の同時実行予算を維持する個数へ移行した。
画像layout検査がbuffer self-copyを拒否する回帰は、既存全lifecycle試験で検出し画像だけへ限定した。

材質のGPU gateは集計depthだけで済ませず、独立したf64参照を持つ17 panelで
metallic・roughness・normal scale・接線回転／符号・UV・sRGB・emissive・正面／裏面・alphaを分けて照合する。
2×2 sRGBのUV probeは、定数UV・swap・V反転・filter後decodeを検出する。
alpha-zeroは同じAPIで独立に描いた空sceneのHDR／SDR／depthと全byteを一致確認する。
float16 clearの変換をCPUの最近接丸めへ固定できないため、対照自体も許される隣接half値・SDR・depthを検査する。
これによって通常材質の数値許容誤差を広げていない。

### 1080pの画像・確保・native受入

Windows 11 x64、Core i5-14600KF、RTX 3060／driver 610.88、Rust 1.99.0。
1920×1080、2 in-flight、変化するroute入力24 frame＋warmup 8と、固定7視点のHDR／SDR／D32Fを確認した。
strictはRenderer追加検証＋Vulkan Core／SyncVal、D3D12 Debug Layer／GBV、
shippingは追加検証・専用診断をコンパイル除外しnative要求をDisabledとした。
Vulkan shippingのcore／sync観測は`None`であり、falseへ補完していない。
両構成で各API独立2 process、計8 runが成功し、最終native所有者破棄後まで警告・エラーはゼロだった。
各runの通常窓はRust 4 event・VMA host 3 event・native作成／破棄8 eventが全て0、resetは別計上した。
setup／shutdownのpositive controlsも確認した。driver内部の未観測確保はRendererの保証へ加えない。

受入前に固定した画像profileは、fixture HDRの絶対＋相対誤差各1/1024・SDR 1 code・depth 2^-20、
scene HDRの絶対0.005＋相対0.01・SDR 3 code・depth 2e-6、超過画素は全画素の0.1%以下である。
全画素・全channelを集計し、輪郭等を除外しない。同API反復はbit一致とする。
7視点×各構成の同API反復／二API比較、計56照合が全て成功した。

実素材のalpha-zero 2材質・24 primitive・222三角形も、全sourceをロードしてから同じ選択で検査した。
strict／shipping各4 runで元の7視点がHDR clear／SDR 118／depth 1を保つことを確認し、
glass／label近景の指定領域ではopaque overrideによってHDR／SDR／depthの全てが変わった。
各構成16件のzero-coverage検査と11件の画像照合が成功した。opaque overrideはこの検査専用で、通常描画は元のalphaを保つ。

最初の1080p比較ではlabel近景のdepth 29,538画素が基準を超え、最大差は2.980232e-6だった。
native viewport／depth／copy／UBOの不一致はなく、clip行列積の積和順序に敏感な近景だった。
頂点のclip座標だけを明示した順序の`precise` FP32積・和へ固定し、生成SPIR-VのNoContractionとDXIL命令も検査した。
camera／ABI／cook／固定条件・比較閾値は維持したまま、近景pilotのdepth差はbit単位で0になり、全視点の再受入も通過した。
FMA機会を失う可能性は記録し、速度向上とは主張しない。

材質／UV／alphaとgeometry容量のGPU gateはstrict／shipping各3件、
既存Compute／custom Raster／汎用資源は各構成3件、WSIは各構成2件が成功した。
shippingの既存全lifecycle確保試験4件も成功した。
release workspace CPUは全feature391件／shipping375件、Bistro Python94件（Windows symlink権限のCPU試験1件skip）、
CPU調査tools 56件、Clippy・fmt・warnings拒否Rustdocを確認した。

### 通常releaseのPBR計測

同じ機材・cookを使い、`9950282`の通常releaseを一度だけbuildし、両APIで同じEXEを使った。
実効featureは`vulkan,d3d12`で、追加検証・Graph診断・memory countersはコンパイル除外し、native検証要求はDisabledとした。
EXE SHA-256は`8fd2ba02c2f1771a6e2837f2c4a7df75e7b7d13c16648f53814b4355ec0119ac`。
PE/PDBのGUID・age、埋込conditionsを含むsource hash、cook・shader identityを保存した。
1920×1080、全1,591 primitive、cullingなし、2 in-flight、固定60Hz入力経路の1,800 frame、warmup 3,600 frame（二周）。
API×内部CPUタイマー＋GPU timestampの無効／有効×独立3 process、計12 runを順番を入れ替えて直列実行した。
build・cook・他のGPU試験・offline画像解析は計測と並行させなかった。ETW収集・管理者実行は使用していない。

以下は各runのframe平均から求めた3 runの中央値、括弧はrun間の最小〜最大で、単位はms/frameである。

| API | 通常process CPU | 通常main thread CPU | 通常wall/frame | GPU平均（計測有効時） |
| --- | ---: | ---: | ---: | ---: |
| Vulkan | 19.583（18.212〜20.148） | 19.462（18.125〜20.061） | 20.081（19.059〜21.214） | 4.906（4.488〜5.024） |
| D3D12 | 32.674（31.241〜33.967） | 32.613（31.207〜33.915） | 33.785（33.014〜35.545） | 8.479（8.158〜8.958） |

process／main CPUはOSのcharged timeである。wall/frameはROI全体のrunner wallをframe数で割り、最後のdrainとresult returnを含む。
保存したQPC窓との整合も検査しているが、読取位置が異なる二つの値を同じ値として扱わない。
ロード・upload・prepare・warmup・最終capture・shutdownはROIへ含めない。
frameごとのbuild開始〜完了観測にはqueue滞在と後続host処理を含むため、上のwall/frameや表示遅延とは異なる。
headlessのyield pollでありVSync／present／表示FPSの測定ではない。GPU値はtimestampを有効にした別processの観測である。

| API | Graph build | compile | submit | poll／retire | result return |
| --- | ---: | ---: | ---: | ---: | ---: |
| Vulkan | 11.759 | 1.680 | 5.807 | 0.825 | 0.005 |
| D3D12 | 11.922 | 1.699 | 19.833 | 0.328 | 0.002 |

この表は通常runの呼出側QPC区間の各中央値で、CPU占有時間や排他的なnative関数費用ではない。
中央値を別々に求めるため合計はwall中央値と厳密一致しない。
このPBR条件ではD3D12のsubmit区間が長く、VulkanのCPU／GPU時間が短い。
driver内部の原因や全workloadでのAPI優劣をこの区間計測だけから断定しない。
両APIでGraph構築も大きいので、後続の最適化はこの負荷で原因を特定してから比較する。
D3D12の計測有効runではnative `record`が18.064〜19.018ms/frame、中央値18.068msだった。
これは命令記録、descriptor設定、barrier、export取得、query終了、Closeまでのhost経過区間である。
Vulkanはdescriptor準備の一部を`prepare`へ計上するため、同名phaseを同じ仕事内容として単純比較しない。
後続の`sashiko-4wl`では、以下のTracy計装でソース区間を調べた。sampled stackの取得や最適化実装は行っていない。

内部CPUタイマーとGPU timestampをまとめて有効にしたprocess CPU中央値はVulkan 20.139ms、D3D12 33.568msだった。
無効時に対する観測差は+2.84%／+2.74%、wallは+5.87%／+2.16%。
独立3 runのばらつきを含む記述値であり、負の差を高速化と解釈したり、単独のquery費用へ帰属したりしない。
無効時のnative phaseとGPU時間は欠測`null`とし、0で補完しない。
全12 runのframe数・実行identity・終了状態が一致し、ROI後に別途描くroute frame 0は、API内で計測有無をまたいでもHDR／SDR／depthがbit一致した。
全1,800 frameの画像を保存・比較したという意味ではない。
先行したwarmup 60 frameの独立12 runも補助記録として保持した。通常process CPU中央値は18.950／33.524msで、API差の傾向は同じだった。
主結果には固定の二周warmupを満たす表の値を使い、両batchを混ぜて集計しない。
独立レビューでも全reportのhash・数値・ROI・同一EXE・画像hashを再照合し、不整合を認めなかった。
ドキュメントは17 HTML page・2,270 local link/resource/fragment、32 diagram instanceを検査し、viewer・theme・mobile・printの表示を確認した。
これは新しいPBR負荷の基準測定であり、PBR未実装時との速度改善率ではない。

<a id="bistro-tracy"></a>

### Tracyによる非管理者のCPU区間計測

以下は最適化前の導入・hotspot調査である。削減実装後の同条件比較と現在の受入は
[Graph・D3D12のCPU処理削減](#bistro-cpu-optimization)を参照する。

`sashiko-4wl`で任意の`tracy` featureを追加し、Graph構築・Bistro利用側・二backendのhost処理を計装した。
通常構成は依存・区間名・計装処理をコンパイル除外する。最適化と追加検証の選択は独立のままである。
`tracy-client 0.19.0`／`tracy-client-sys 0.30.1`に同梱されたTracyは0.14.1で、portableの収集・exportも同版へ固定した。
有効にしたnative機能は`enable,ondemand,only-localhost`だけで、system tracing・sampling・context switch収集は使わない。
配布ZIP・native header・license・EXE/PDB・source・入力・CLIのhashは、
[機械可読データ](renderer/source-review.json)の`tracy_profiling`へ保存する。
導入・収集・exportを含む関係processのWindows `TokenElevation`は全て0で、UAC・driver/service導入・OS設定変更は使用していない。

同じ機材・全量cook・shader・固定routeで、通常版／同じ計装EXEの未接続／接続を各API独立3 process、計18 run実行した。
1920×1080、2 in-flight、warmup 3,600＋測定1,800 frame、release最適化、追加検証と内部CPU/GPU timestamp計測は無効である。
二buildのRust sourceは`ccb20b0fbde461cb440c11007883817bee2d7452`で一致し、feature差は`tracy`だけである。
通常EXEは`e169be1fcd74145b018e5739b934cf48109703160cb7f9f2d14ec077b7a2f2a6`、
計装EXEは`d6c23b77e80597ba36c08a7faa8075dd7d04821208d902649c83bbc1507b98fe`。
通常EXEに代表3区間の文字列がなく、計装EXEには存在することも確認した。
順序を周回ごとに入れ替え、warmup終了後に専用collectorへ接続してから測定を始めた。
収集のflush・画像readback・CSV解析はROI外で、全18 run終了まではbuild・GPU試験・offline解析を並行させなかった。

以下はprocess CPUの3 run中央値（最小〜最大）、単位はms/frameである。

| API | 通常版 | 計装・未接続 | 計装・接続 |
| --- | ---: | ---: | ---: |
| Vulkan | 20.113（17.344〜20.590） | 18.837（17.083〜19.479） | 19.592（19.479〜20.790） |
| D3D12 | 31.892（21.953〜32.231） | 32.083（27.786〜33.932） | 32.352（30.660〜37.300） |

同じROIのrunner wall/frameは次のとおりで、最終drainを含むheadless throughputの分母である。保存QPC窓との整合も確認した。

| API | 通常版 | 計装・未接続 | 計装・接続 |
| --- | ---: | ---: | ---: |
| Vulkan | 20.779（17.843〜21.324） | 19.347（17.763〜20.005） | 19.372（19.088〜20.124） |
| D3D12 | 33.103（22.712〜33.314） | 32.803（28.949〜34.896） | 31.611（29.509〜35.593） |

接続時process CPUの通常版に対する観測差はVulkan -2.59%／D3D12 +1.44%だった。
run間差が大きく、負の差は高速化の証拠ではない。純粋な計装費用や低overheadの上限をこの比較から確定しない。
process CPUにはTracy clientのbackground threadも入り、別processのcollector CPUは含まない。
main thread・呼出側phase・各runの値もJSONへ保持し、通常版と計装版を混ぜて集計していない。
全runの描画identityが一致し、ROI後に描くroute frame 0のHDR／SDR／depthはAPI内で全mode・反復を通してbit一致した。
二API間も既定のscene閾値で成功した。全1,800 frameの画像一致を検査したという意味ではない。

ソース区間の集計には、APIごとに完全な3 trace、計10,800 frameを使った。
各Vulkan traceはROI内5,844,602 zone、D3D12は11,550,602 zoneで、全6本のnonce・閉じたROI・
1,800個のframe・入れ子とself算術・raw inclusive/self exportの対応を検査した。
最初のVulkan 2本目は測定rootの終了を含まず拒否し、同じEXEと入力でその1本だけを再取得した。
元18 runのCPU／画像比較は保持し、再取得したreportをそこへ混ぜず、source trace側だけを置き換えた。

原因はcollectorへ先に停止を要求すると、clientの未送信queueを捨て得ることだった。
正常収集を`DONE → END → 対象の通常終了 → native clientのqueue排出 → collectorの自然終了・保存`へ修正した。
frame markはzoneとは別queueであり、frame数やquery backlog 0だけでは末尾送信の証明にならない。
新手順は二APIの実fixtureでも取得・exportまで確認し、再取得分も全frameと完全ROIを通過した。
traceに入るROI後の画像取得・teardown区間は集計から外した。旧不完全ファイルも失敗の証拠として残している。

次は各runのself総時間を1,800 frameで割った値の3 run中央値（最小〜最大）、ms/frameである。
selfは直接の子zoneを引いたhost経過時間で、待機・descheduling・未計装呼出し・計装費用も含む。
表の各中央値を足して正確なframe内割合にせず、inclusiveとの重複加算も行わない。

| ソース区間 | Vulkan | D3D12 |
| --- | ---: | ---: |
| Graph Rasterのアクセス整理・attachment | 5.664（5.312〜5.741） | 5.204（4.695〜5.712） |
| 常駐資源のGraph import・camera更新 | 4.697（4.430〜4.795） | 4.331（3.975〜4.830） |
| D3D12のpass共通記録 `raster.record` self | 対象外 | 5.706（5.492〜6.569） |
| D3D12のdescriptor構築・root binding | 対象外 | 5.166（4.790〜5.716） |
| D3D12のCOMMONへのbarrier記録 | 対象外 | 4.255（4.078〜5.012） |

共通側のアクセス区間は、使用bufferのソート、attachment登録、全drawのbindingを含むaccess競合整理を含む。
importは常駐vertex／index／材質／画像の登録、検索・ソート済み配列への挿入・metadataコピーとcamera更新である。
これらを再利用・失効の保証とともに減らす調査を`sashiko-ic1`へ登録した。

D3D12の`raster.record` selfはdraw childを除いた4 call/frameで、pass access集約・transition・clear・PSO/state設定を含む。
descriptor区間は1,592 call/frameで、buffer GPUVA／root descriptor・image SRV構築／CreateSRV・table設定をまとめて含む。
COMMON区間はbuffer／scratch／imageの走査と必要なtransitionの記録で、GPUでのbarrier実行時間ではない。
個別native callやdriver内部のCPU費用は未分離であり、細分化・発行数の観測と削減候補の検証を`sashiko-9v5`へ登録した。
この導入時の計測は共通Graph構築とD3D12のhost記録を先に調べる根拠であり、削減実装の速度比較とは分ける。

CPU workspaceは`--all-features`計396 testと`--no-default-features --features vulkan,d3d12`計366 testが成功した。
Tracy有効のstrict／shipping実GPU材質・alpha・geometry容量は各3件、警告・エラー0で成功した。
PythonはTracy 19件、CPU調査58件、Bistro計測11件、Clippy・fmt・warnings拒否Rustdoc・依存監査を確認した。
Windows専用終了処理6件はローカル非管理者で実行した。Linux CIのskipや管理者Windows runnerをその実行証拠とは数えない。
大量解析はdisk-backed SQLiteで、生成1,800 frame・117,002行/exportの回帰ではtracemallocのPython保持peakが16 MiB未満だった。
設定cacheやbatch上限を、全量process RSSやchild・OS file cacheを含む上限とは扱わない。
Vulkan／検証／frame memoryの方針に従い、GPU命令順・同期・寿命・容量・必須検証は維持した。
通常構成の保証と任意Tracyの費用・確保は区別し、vendor最適化の採用や一般推奨からの逸脱はない。
GPU timestamp・sampled stack・scheduler／driver内部の原因・他機材・長時間soakはこのTracy計測で確認していない。

この受入には [素材全量の更新と VRAM の計測](#bistro-residency)、[B3 以降の画質](#bistro-lighting)、他機材、長時間の連続稼働、デバイス喪失を含めていない。
詳細と実行identityは[ソースレビューの証拠](renderer/source-review.json)の`bistro_pbr`へ記録する。

<a id="bistro-cpu-optimization"></a>

### Graph・D3D12のCPU処理削減

`sashiko-ic1`／`sashiko-9v5`で、Tracy調査から指摘した六点を改善した。
`Graph::raster_bindings`がGraph・Programごとの不変bindingを一度検査・所有し、複数drawで再利用する。
同じpassの完全に同一なreadonly footprintだけを集約し、attachmentの競合検査も全体検査で覆う経路では一回にした。
空draw・bindingなし・attachment専用の必要な検査、write hazard、draw順と失敗時rollbackは保つ。
snapshotはprivateなchecked生成境界でdescriptor・初期化範囲を保証し、importでの同じ内容の再走査を除いた。
owner・generation・revisionと重複importの整合性は引き続き検査する。
import登録表も準備済みHashMapへ変え、ソート済みVec挿入によるsuffix移動を除いた。
resource IDは引き続きcallerの登録順であり、表の反復順には依存しない。

D3D12はpass accessを一回走査して用途を合成し、buffer→imageの初出順で適用する。
同じnative画像・typed format・mip範囲のSRVは排他的execution内で共有し、pending中や別frameへ再利用しない。
末尾のCOMMON復帰は必要なtransitionと順序を保った一配列・一native呼出しへ集約した。
いずれも明示準備した容量内で動作し、暗黙の増設・待機へfallbackしない。
同期、GPU／CPU consumerの寿命、COM参照の回収、native失敗処理はshippingにも残す。
詳細な保証・失効・容量は[RenderGraph](../design/rendergraph.md)と[D3D12実装方針](../design/implementation-policy.md)へ反映した。

#### 通常版の変更前後

比較元はclean `62dcec627edd21ccdf4f54016eac8b08dfee9446`、変更後の実行archiveはclean
`d41178d2f985e052697145be216770c03c61398c`である。後続`0248bfc`は検証無効時のtest期待値二箇所だけを修正し、実行binaryを変えない。
同じRust 1.99／release最適化、feature `vulkan,d3d12`、EXE/PDB照合済みの通常版を使った。
RTX 3060／610.88、i5-14600KF、全量cook・shader・条件は変更していない。
1920×1080、2 in-flight、固定route、warmup 3,600＋測定1,800 frameで、
前後×二API×内部計時off/on×独立3 processの計24 runを完了した。
最後のD3D12通常版一回はQPC／wall窓が約3.9%異なり、既定の1%ゲートで拒否した。
元データを保持し、成功済み22 runを再照合した上で最後の前後一組だけを同条件で再取得し、採用24 runとした。
閾値の緩和や、性能値を理由としたrunの除外は行っていない。
前後の隣接pairは反復ごとに順序を替え、API・計時条件の順序も回転した。
主結果は通常Windows hostであり、controllerと全targetの`TokenElevation=0`・`TokenIsAppContainer=0`を実測した。
machineのaffinity・power設定は変えていない。
測定中にbuild・他のGPU受入・画像／CSV解析を並行実行していない。
先に完了したAppContainer内の24 runは別cohortとしてJSONへ保持し、主結果へ混ぜない。
同環境ではTracyのTCP所有確認がaccess deniedとなったため、通常hostで短い二API取得・完全ROI exportを確認後、
主結果の24 runと全量source traceを取得し直した。UAC・管理者実行・OS設定変更は使っていない。

以下は内部CPU timer・GPU queryともoffの通常版。各値は独立3 run中央値（最小〜最大）、ms/frame。
process CPUはWindows charged CPU、wallは最終drain込みROIの経過時間÷1,800である。

| API | CPU 変更前 | CPU 変更後 | 中央値差 | wall 変更前 | wall 変更後 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Vulkan | 15.929（6.693〜16.710） | 10.122（4.184〜11.736） | -36.5% | 16.465（6.886〜17.365） | 10.498（4.265〜12.215） |
| D3D12 | 25.382（20.599〜34.957） | 16.970（8.116〜18.142） | -33.1% | 26.488（21.262〜36.470） | 17.848（8.426〜18.958） |

run間の変動をそのまま範囲へ含めた。この機材・負荷・実行条件の観測値であり、schedulerやCPU配置による変動の内訳は測定していない。

次はnative CPU timer＋GPU timestamp queryを有効にした別条件で、同じく3 run中央値（最小〜最大）、ms/frameである。
native recordはcaller phaseの内部にも含まれるhost経過時間であり、CPUやwallと加算しない。
offとonを混ぜず、queryの純粋な因果的費用とも扱わない。

| API | process CPU 前→後 | native record 前→後 | GPU timestamp 前→後 |
| --- | ---: | ---: | ---: |
| Vulkan | 15.547（12.222〜21.701） → 5.469（4.210〜9.722） | 1.306（1.078〜1.829） → 0.787（0.637〜1.354） | 4.223（3.389〜5.472） → 1.800（1.787〜2.792） |
| D3D12 | 18.707（12.179〜35.477） → 11.693（8.620〜19.410） | 10.654（7.422〜19.722） → 7.412（6.068〜12.261） | 5.353（4.388〜9.238） → 3.234（3.065〜5.102） |

各runのmain-thread CPU・caller phase・native prepare/record/submit/retire・個別frame wall分位点、
全値・範囲・observed差・device/driver・input/helper/EXE/PDB hashを
[機械可読データ](renderer/source-review.json)の`cpu_hotspot_optimization`へ保持した。
採用24 reportは各ファイルの単一byte snapshotからhash・長さ・全metric・identity・runtimeを再計算し、保存recordとの完全一致を公開前gateにした。
全24 runの描画identityが一致し、ROI後のroute frame 0のHDR／SDR／depthはAPI内で前後・計時条件・反復を通してbit一致した。
API間も既定scene閾値で成功した。この値はheadless throughputの条件であり、表示FPSや全測定frameの画像一致を示すものではない。

#### ソース区間とnative発行数

変更後は同じ計装条件の全量traceを各API一processずつ取得した。旧表の独立3 trace中央値と新しい単一traceの観察を分ける。
旧traceのRust sourceは`ccb20b0`、新traceは`d41178d`であり、通常版の24 runとは別cohortである。
新traceも各1,800 frame、nonce・閉じたROI・frame数・入れ子・raw inclusive/self対応を検証した。
追加したnative-call子区間により親selfの意味が変わるため、次表は前後とも同じ親のinclusive、ms/frameで揃える。
host経過時間にはdeschedulingやdriver内部待機、未計装処理も含み、sampled CPU stackや純粋なnative CPU費用ではない。

| 区間 | 旧3 trace中央値（最小〜最大） | 新1 trace |
| --- | ---: | ---: |
| Vulkan Graph構築全体 | 11.564（10.872〜11.741） | 1.695 |
| D3D12 Graph構築全体 | 10.651（9.692〜11.754） | 1.728 |
| Vulkan Rasterアクセス・attachment | 5.664（5.312〜5.741） | 0.403 |
| D3D12 Rasterアクセス・attachment | 5.204（4.695〜5.712） | 0.414 |
| Vulkan Graph import・camera更新 | 4.699（4.432〜4.798） | 0.616 |
| D3D12 Graph import・camera更新 | 4.333（3.977〜4.832） | 0.635 |
| D3D12 pass記録全体 | 12.817（12.102〜14.461） | 4.088 |
| D3D12 descriptor・root binding | 5.166（4.790〜5.716） | 0.530 |
| D3D12 COMMON復帰 | 4.255（4.078〜5.012） | 1.809 |

bindingの一回登録へ移した費用もGraph構築全体と通常版CPUには含む。
アクセス整理の子区間の減少だけを総削減時間とせず、inclusive親子も重複加算しない。
D3D12の実`CreateShaderResourceView`子区間はROI内734,400回、
**408回/frame**だった。旧sourceの6,365回/frame（1,591 draw×画像4枚＋resolve一枚）に対し、
新しいunique view 408件（source 405＋使用fallback 2＋HDR resolve 1）という事前計算と照合した。
旧native回数はsource計算であり、旧traceで個別FFIを計数したという意味ではない。
COMMONのnative子区間は1,800回、**1回/frame**。
必要なtransition数の削減やGPU上のbarrier時間の計測ではない。
改善後にもD3D12のpass記録selfが2.837 ms/frame、COMMONのnative呼出しを囲む子区間が1.598 ms/frame残る。
前者はpass開始時のtransition・clear・PSO/state設定などを含み、後者にもdeschedulingや待機が入り得る。
各一traceのhost経過時間として、Native呼出し回数と細分化、COMMON方針を保つ追加batchの検討を`sashiko-c4y`へ記録した。
pureなdriver CPU時間や原因を確定した値とは扱わない。

#### 回帰・メモリ・描画の受入

最適化済みCPU workspaceはdevelopment `--all-features` 413件、shipping 396件が成功した。
全target Clippy、headlessの診断無効Clippy、fmt、warnings拒否Rustdocも成功した。
新GPU regression三件はstrict／shippingで、view/mipの数値内容、実SRV三回への集約、
COMMON呼出し一回、容量不足後の回復、COM回収、cancelとpending descriptor所有を確認した。
既存Raster／Compute／一般資源／D3D12共有Graph／engineの五gate、材質・alpha・大geometryの三gate、
両APIのresize／cancel／pending shutdownも両構成で成功し、strictのnative警告・エラーは0だった。
検証無効のD3D12 reportでは`teardown_checked=false`が正しいため、新testの期待値をfeatureと一致させた。
最初にtest filterが一致せず0件だったshipping五回は証拠から除き、正しいshipping名で各一件を実行し直した。

全量Bistroもstrict／shipping各4 processで受入し、固定7視点は同API反復・構成間でbit一致、
API間は凍結済みscene閾値のまま、strict 28・shipping 42比較が成功した。
従来の受入済み`92d41de4`画像との28比較も同APIでbit一致した。
全pixel・edge・alphaを含め、閾値を緩和したりidentityを削除して比較したりしていない。
source-alphaは各構成4 processで、元材質二件の24 primitive／222 triangleを保持し、
route＋7視点×二APIのゼロ被覆16件、不透明対照の整合16件、glass／labelの感度を含む11比較が成功した。

CPU、両backend buffer、Vulkan engine imageのfull lifecycle四gateに加え、
全量Bistroの両構成・両APIで通常frameのRust／VMA allocation・reallocation・deallocationは各0、
Renderer発行のnative create／destroy・memory alloc／free・descriptor alloc／freeも各0を確認した。
resetは別counterとし、setup／shutdownの正の対照も保持する。driver内部確保はこの保証へ含めない。
`CreateShaderResourceView`は準備済みheapへのdescriptor書込みであり、ここで0と確認したdescriptor heap等のalloc／freeとは別である。
新しいread index・template・scope配列・SRV cacheには明示準備するmetadataが必要であり、
総RSS・VRAMや準備memory全体の削減を主張しない。HashMap clearと保守的なdescriptor容量preflightも残る。

独立レビューでAPI契約、容量、rollback、寿命、COM解放、計測harnessを確認した。
strict／shippingの実GPU正しさ・確保gateは既定のAppContainer実行環境で行い、通常hostの性能値とは区別する。
Vulkan／検証／frame memory方針を適用し、vendor依存最適化やAPI契約からの例外は採用していない。
この比較には他機材、長時間の連続稼働、デバイス喪失の注入、スタックのサンプリング、スケジューラーやドライバー内部の原因調査、B3・B4 の機能を含めていない。

## Bistro計画と現行実装の区別

開発計画を[実装方針のB0〜B5](../design/implementation-policy.md#bistro-roadmap)へ改訂した。
追跡は`sashiko-7ft`。`sashiko-7ft.1.1`では利用者要件を合意し、
[確定要件と素材検証](../design/implementation-policy.md#bistro-requirements)を記録した。
対象は屋外全体、太陽光＋IBL＋影、PBR/HDR/tone mappingと利用側Bloom、基準1920×1080、
自由カメラと固定視点・自動巡回、両APIのWindows表示・操作、初回受入は既存RTX 3060である。
要件の合意を実装・実GPU受入の成功とは扱わない。
B0で維持・改修・置換・外部基盤を比較し、[native上位置換＋低レベル再利用](../design/implementation-policy.md#foundation-selection)を採用した。
旧M4の6/22完了は準備・Device・buffer実行の実績であり、新計画の進捗率へ流用しない。
旧M4の未着手分は後継課題を示して置換し、実装完了とは扱わない。

素材の取得・棚卸し・変換とCPU検証を下記へ記録した。`sashiko-7ft.1.1.1`がこの作業の追跡先である。
全ゼロalphaに加え、最終camera/path/light/IBL/露出と再現・比較手順を下記のとおり固定した。
要求・比較入力の固定に続き、公開APIの利用例と基盤比較・採用・移行範囲を設計し、B0の設計を完了した。
B0の設計確認ではRenderer本体・管理下shader・native経路を変更せず、offline素材検証と実GPU受入を分けた。
B2 では一般 owned Graph・Program・binding に cook と二 API の PBR を接続した。
[画像・alpha・確保・native 受入と性能](#bistro-pbr)に加え、[全素材の常駐と差し替え](#bistro-residency)を確認した。物理ページの常駐量はこの計測からは分からない。
[IBL・影・トーンマッピング](#bistro-lighting)、[外部 Bloom](#bistro-bloom-fixture)を統合し、
[B5](#bistro-b5-acceptance) で Windows の表示・操作と両 API の画像を確認した。

<a id="public-api-comparison"></a>

### 公開APIのUXと拡張契約の比較

`sashiko-7ft.1.2`の[比較と第一案](../design/implementation-policy.md#public-api-comparison)を記録した。
構築時owned命令案Aとframe内借用callback案Bに同じ型付きpass dataを使い、記録時期と依存宣言の軸を分けた。
第一案はA＋binding／attachment由来のアクセスである。理由は実命令の確定境界と所有契約の単純さで、
CPU／GPU速度の優位を実測した判断ではない。基盤選定の`.1.3`でもAを維持した。
一般owned命令は現行Graphへ接続済みで、B2の二API PBR受入も[Bistro の PBR](#bistro-pbr)へ記録した。

[当時のRust試作](https://github.com/tsukushibito/sashiko/blob/3fee62930ed59a01d2fdee902a9a11542fdd6de1/crates/renderer-core/examples/graph_api_comparison.rs)はGPU非依存のCPU意図を比較した。
複数draw、depth-only／color-only、独自Compute、module内の多段Bloom、履歴初回／継続／resize、
このCPU試作で扱ったMRT／mip Viewを同じ入力で書き、ownerだけを正規化した命令とアクセス用途を照合する。
短命なdraw slice終了後のAの命令保持、Bのframe借用と不要callback非実行、
owner／範囲／bindingの不一致と宣言外アクセスの拒否を対象にする。
再現は[開発ガイド](../guides/development.md#public-api-comparison)を参照する。

Windows x64／Rust 1.99.0でworkspaceの既存CPU試験65件と新規9件が成功し、
新規9件はdebug／release双方で確認した。fmt、CPU全target Clippy（`-D warnings`）、release比較実行も成功した。
独立レビューの指摘を反映し、Loadのread用途、Bloomの抽出／blur／無効化、重複writeとcallbackの出力欠落を補った。

| 比較入力 | probeが保持したpass | CPU命令 | 資源用途 | Aのbuild／record callback | Bのbuild／record callback |
|---|---:|---:|---:|---:|---:|
| 履歴初回 | 12 | 22 | 24 | 13／0 | 0／12 |
| 同extentの履歴継続 | 12 | 22 | 25 | 13／0 | 0／12 |
| extent変更によるreset | 12 | 22 | 24 | 13／0 | 0／12 |

各入力で13passを登録し、未使用effectを1pass除去した。両案の命令・用途は各入力で一致した。
Aは除去前のbuild時にenum本文1,840 byteを構築し、Bはその時点で命令を構築しない。
Bにもpass dataとcaptureの保持があり、この値だけで総メモリや速度を比較しない。
文書のUTF-8／fenceと相対link／anchor、`git diff --check`を確認した。

試作の選択処理は画像単位の保守的な後方到達性probeであり、現Rendererのcompilerを実装し直すものではない。
範囲の局所検査と利用コードの一致を確認するが、mip単位のproducer／culling、初期化、
完全なRAW／WAR／WAW、native barrierを検証しない。mesh／programの識別、history import／exportも記号的表現で、
native参照の強い保持、canonicalな予定状態、revision、submit失敗・GPU完了の実証ではない。
件数・enum本文byteは構造的な観測であり、nested Vec、callback capture、allocator、catalog等を含む全保持量ではない。
shader生成・ABI・GPU内容・Windows表示・実GPU性能は今回未実行で、Renderer本体とshaderの実装を変更していない。
Vulkan指針の用途由来同期・記録から完了までの寿命と検証方針を設計へ適用し、API契約からの例外はない。

<a id="foundation-comparison"></a>

### 基盤の比較・採用と小試作

`sashiko-7ft.1.3`の[採用理由・代案・工数・移行範囲](../design/implementation-policy.md#foundation-selection)を記録した。
固定操作の維持は独自パス要件を満たさず、全面native置換、safe wgpu、wgpu-hal直接利用と比較した。
採用はnativeの低レベル所有・同期・退役・WSIの再利用と、上位の一般owned命令／Program/bindingへの置換である。
safe wgpuのnative実装負担の小ささとRenderBundleによる事前検査を認めたうえで、
現AGENTSの保証済み内容の反復検査を製品経路から外す規約を維持する判断とした。
nativeの速度優位や工数実績を証明したものではない。B1〜B5に受入条件・依存を持つ17子課題を作成した。

[当時の独立試作](https://github.com/tsukushibito/sashiko/blob/3fee62930ed59a01d2fdee902a9a11542fdd6de1/tools/foundation-probe/src/main.rs)はwgpu 30.0.2を固定し、独立したruntimeで実行した。
短命draw Vecを即時closureからowned planへ移し、depth-only／color-only各2draw、
利用側WGSL Computeでcolor/depthを読む3passを8×4で記録した。
submit直後にplanと呼出側textureをDropし、実submissionとmap callbackの完了を待って128byteを照合した。
source／lockfile／shader／実行ファイルのSHA-256、原byte、adapter情報と4runを
[共有JSON](renderer/foundation-comparison.json)へ保存した。再現は[開発手順](../guides/development.md#foundation-comparison)を参照する。

| 実行要求（release、二backend逐次） | Vulkan | D3D12 |
|---|---|---|
| native flags空（bits 0） | 全128byte期待値一致 | 同左、Vulkanとも全byte一致 |
| DEBUG＋VALIDATION要求（bits 3） | 全128byte期待値一致 | 同左、Vulkanとも全byte一致 |
| pipelineなしdrawの負の対照 | 両flagsでcore Validation errorを返した。無効命令は未submit | 同左 |

Windows x64、Rust 1.99.0、NVIDIA GeForce RTX 3060、vendor 4318/device 9351、
Vulkan driver 610.88／D3D12 driver 32.0.16.1088を観測した。
vendor/device/nameの一致を確認したが、この試作ではLUIDを照合せず、同型複数adapterの同一性を証明しない。
有効fixtureのwgpu API Validation errorはゼロ。負の対照の期待errorと区別する。
depthの読取りが結果へ反映されるよう、出力blueは描画depth 0.25のUNORM値64を期待する。
depth drawを空にした一時変異ではclear値1.0からblue255となり、内容不一致で失敗することを確認して復元した。
native検証の実効、SyncVal/GBV、最終native解放後のwarning/errorは未観測でJSONのnullとし、
**この小試作を既存の厳格native受入の合格として数えない。**

全`Study::scenario`／多段Bloom、MRT/mip、履歴revision/reset、Windows表示・自由camera・resize/最小化・
pending終了、native失敗注入、HAL単独の安全性、全Bistro実行と性能・メモリは今回未実証である。
全代表入力の比較表はAPI写像の設計判断であり、この3passだけで同期・寿命の全契約を証明しない。
wgpuは独立workspaceの採用実験に限定し、Rendererの依存とnative実装を変更していない。
Vulkan指針の能力照会・用途由来同期・所有と実完了、検証方針の保証境界を選定へ適用した。
API契約・一般推奨・既存GPU受入からの新しい例外、vendor固有最適化、性能主張はない。

統合時にworkspaceのCPU試験65件、API比較9件のdebug/releaseと比較実行、fmt、CPU全target Clippyを確認した。
独立試作のfmt/check/全target Clippy/通常test（実GPU1件はignore）、release buildと上記4実行が成功した。
独立依存のcargo-deny 0.20.2はadvisories/bans/licenses/sourcesが成功。
hashbrown 0.16/0.17とsyn 2/3の重複warningを確認し、advisory除外は追加していない。
foldhash 0.2.0のZlibは独立試作の監査設定だけで個別許可し、Rendererの依存方針を拡張していない。

<a id="bistro-assets"></a>

### Bistro屋外素材の実体検証

入力・tool/function hash、全画像の対応、材質recipe、全meshの誤差とValidator原文は
[機械可読の現在データ](assets/bistro-assets.json)、見た目は[比較画像](assets/bistro-assets-preview.png)、
再現は[開発ガイド](../guides/development.md#bistro-preparation)を参照する。

原本ZIP・検証済み屋外glTF一式・環境HDRと上記比較PNGはGit LFSで共有する。
[素材一覧とライセンス](../../examples/renderer-scenes/assets/bistro/README.md)、[全412ファイルのmanifest](../../examples/renderer-scenes/assets/bistro/manifest.json)で
パス・byte数・SHA-256を固定した。固定条件PNGを含む実体は計1,775,343,744 byteで、既存の検証済み407ファイルもbyte一致する。
重複画像を共有するLFSオブジェクトは210個、計1,601,410,069 byteである。
原本・変換済み素材・従来の比較PNGは今回もbyteを変更していない。
ライセンス・検証JSON・manifestは通常Git、toolや作業中間物は引き続きGit管理外である。
既存410ファイルのLFS共有時には、originへ208/208オブジェクトの送信が成功し、ローカルキャッシュを共有しないdetached checkoutで
全410ポインタと空キャッシュを確認した後、originから全量取得して全ファイルのsize/SHA-256一致を確認した。
元checkoutと取得先の`git lfs fsck --objects --pointers`も成功した。
共有hooksは全6本を実行可能として追跡し、pre-pushのstdin保持・LFS失敗時停止と
`bd hooks install --beads`による全hookのbyte保持を確認した。
manifest・ポインタ・素材の変更時は取得境界で再照合する。Rendererのdraw/submitへ全量走査を追加していない。

| 確認 | 結果 |
|---|---|
| 公式入力 | `Bistro_v5_2.zip` 894,377,473 byte、SHA-256 `0d50e3c724c6c5da19f8eb99ad3f53e36fec37ffa2df9621f9ccf0603f3934e1`。FBXは`471991629c7e35a88338c48f3565390ad19cc5d1d7c7e067fc2a60b4f3b5f195`。同梱README/licenseもhash保存 |
| 独立FBX解析 | 1,296 Geometry/mesh Model、2,832,120三角形、132材質・405画像、欠落参照/名前衝突なし。有限値、index/normal/UV/material slot範囲と接続を確認 |
| 元FBXから取込結果への対応 | 全1,296 Model/Geometryの元float32位置・向き・raw corner normal・両UV・面ごとの材質slotが完全一致。428件の長い名前の短縮も追跡し、衝突なし。world行列の元FBXからの再導出はこの検査に含めず、取込後からglTFへの行列保持を別に確認 |
| 元の面と属性 | normal＋TextureUV/LightMapUV、tangent/colorなし。重複面2,894（逆向き980）、厳密な面積ゼロ19を保持。重複面のうち2,609は法線、765はUVが異なる |
| 変換・材質 | Blender 4.5.16 LTS build 3f6797307da5。通常の面削除とnormal精度低下を避ける限定profileを使用。132材質のfactor/alpha/両面/UV/チャンネル、405画像の変換画素を照合 |
| 独立glTF形状比較 | 全instance・三角形・向き・重複・材質・raw source normal・UV0/UV1を照合して成功。最大world位置差2.60e-5 m、normal成分差3.90e-7、UV差0。float32の絶対/相対許容値はデータに記録 |
| 形式検査 | Khronos Validator 2.0.0-dev.3.10、外部buffer/画像も検査、エラー0。TANGENT consumer生成の警告1,591、保持した未使用LightMapUVのinfo 1,591を抑制せず保存 |
| 再生成 | 元FBXを別Blender processで再取込し、glTF・buffer・全405画像、計407 file / 851,291,697 byteがすべてbyte一致 |
| CPU画像QA | 元FBXから明示PBR recipeを構成したsceneとglTF再importを同じ3視点・固定光・Cycles CPU 8 sample・960×540で比較。形状/材質の大きな欠落は見られず、RGB PSNR 34.8〜39.2 dB。完全一致やruntimeの合否閾値とは扱わない |

raw normalの圧縮表現を使うとBlender内ではゼロ/方向差が生じたため、glTFデータは保存したraw値を直接正規化して出力した。
CPU previewにはBlenderの再符号化・sample noise等の差が残り、屋根等の局所差も画像に残す。
glTF再import後のBlender終了ログには24 byteの未解放block報告が1件あり、tool診断として保持する。
Rendererのnative所有・GPU完了の受入を行った結果ではない。

**確定した素材解釈（`sashiko-7ft.1.1.2`）:** `MASTER_Glass_Dirty_MASKED`は68面/13mesh、
`Paris_LiquorBottle_01_Labels`は154面/11meshで使われる。元alphaを保持し、不透明overrideは加えない。
両材質の面はopacity 0によって不可視で、shadowにも被覆を作らないことを後続実装の受入条件とする。
いずれも非退化面であり、mesh/materialを削除する決定ではない。
原本・glTF・全画像はbyteを変更せず、glassはMASK/cutoff 0.5、labelsはBLENDを維持する。
mask/blendの分類と、ORMのないラベル材質のnonmetal/roughness 0.5も明示した変換方針である。

元DDSのDXT5 alphaを独立に全mip復号し、glassの12段・labelsの5段で全sample 0を確認した。
既存PNGへのbase mip変換もRGBA一致し、labelsはRGBも全0である。不透明化でラベル画は復元されない。
同梱READMEの不透明度規約・屋外pysceneのoverride不在と、Falcor 4.0.1のBC3読込・alpha付きtextureのmask分類・
texture alphaによる除外を照合した。4.0-previewと4.4でも整合を確認したが、配布物はexact Falcor commitを指定していない。
現行labelsのBLENDとFalcorのMASKを一般に等価とは扱わず、固定したalpha 0での被覆0が整合するという判断である。
[確定方針と代替案](../design/implementation-policy.md#bistro-alpha)、[入力・一次ソース・計測](assets/bistro-alpha.json)、
[alpha保持／不透明化／差分／対象coverageの比較画像](assets/bistro-alpha-preview.png)を保存する。
比較は全sceneのmesh・材質を保持し、対象材質だけを変更するCycles CPU診断である。
1,296 mesh・2,832,120面を保持し、32 sample・seed 0・960×540、固定camera/lightで6画像を生成した。
瓶の近景には全条件共通の固定area lightを追加し、暗所での見落としを避けた。
不透明copyの対象coverageは窓97,308／瓶164,497画素で、その領域内のRGB差>2は59,855／126,290画素だった。
値は低sampleのnoise・間接光変化も含む診断結果であり、runtimeの合否閾値へ使わない。
このalpha調査で作者の意図・Falcor実行・Renderer実GPU画像/性能・最終camera/lightの受入は確認していない。
構図・照明入力は下記の CPU プレビューで選んだ。実 GPU での確認は [二 API の PBR](#bistro-pbr) を参照。
取込/cook境界の保証と変更時の再検証に限定し、draw/submitへ検査や診断payloadを追加していない。
alpha追加分を含むPython 41件と既存Node 5件が成功した。Nodeのsymlink試験はsandbox内のEPERM後、
通常権限で5件すべてを再実行して成功した。Rust/native実装変更がないためローカル実GPU試験は今回対象外である。
文書5件のUTF-8/fence・相対link/anchor 107件、全411 payloadのsize/SHA-256、
alpha判断を含む素材reportの再生成と`git diff --check`も成功した。独立レビューの指摘を反映し、
glTFで省略されたMASK cutoffの実効既定値0.5を判断データへ記録した。

元にないTANGENTはこのglTFへ生成収録していない。標準生成を試した別条件ではzero tangent 345個が形式エラーとなったため、
MikkTSpace生成と退化入力fallback・実行用mipをB2の取込/cook要件へ記録した。
PNGはbase mipだけで、元DDSとmip情報は保持する。これらの警告はnative API検証ゼロ方針の例外ではない。
素材はAmazon Lumberyard Bistro / NVIDIA ORCA / [CC-BY 4.0](https://creativecommons.org/licenses/by/4.0/)。
配布元は[公式ページ](https://developer.nvidia.com/orca/amazon-lumberyard-bistro)であり、画像は本検証で変換・描画した。

検証ツールのローカルCPU試験はPython 34件・Node 5件成功。独立レビューで材質検査のAO用UV/transformと
予期しない発光の検出、重複三角形の対応、元FBXから正規化normalへの照合を補強し、回帰試験を追加した。
文書4件のUTF-8/fence・相対link/anchor 79件・既存policyへのbacklinkと`git diff --check`を確認した。
LFS共有追加では文書7件のUTF-8/fence・相対link/anchor 106件も確認した。
通常CIへ小fixtureの`asset-tools`を追加した。ローカルのRust/native GPU再実行はRenderer実装変更がないため対象外とし、
pushした組合せのbuild/testはCIで別に確認する。

<a id="bistro-conditions"></a>

### Bistroの描画・比較条件

`sashiko-7ft.1.1`の固定入力は[conditions.json](../../examples/renderer-scenes/assets/bistro/conditions.json)、
判断と再現条件は[実装方針](../design/implementation-policy.md#bistro-conditions)、
手順は[開発ガイド](../guides/development.md#bistro-conditions)にまとめた。
[機械可読の実行記録](scenes/bistro-conditions.json)と[CPUプレビュー](scenes/bistro-conditions-preview.png)に、
入力/設定/tool/画像のhash、全scene保持、照明候補と未実行の範囲を記録する。

固定7視点（全景・路地・材質・glass・label・巡回中間・折返し）と、
30秒/60 Hz/1800 frameの往復巡回を指定した。基準は1920×1080、near 0.02/far 500 m、
右手Y-up/m・縦FOV・論理上原点の画像・通常Zの0〜1とし、native変換は同じrayを保つ。
cameraの自動露出・jitter・DOF・motion blurは使わない。設定の有限値・参照・視線の補間特異点、
閉路と半開frame列、入力4件のsize/SHA、HDR方向のcardinal/逆yawをCPUで検証した。

同梱HDRの原本を保持し、元texelのRec.709輝度を4へcapして高輝度源を抑え、別太陽を加える。
輝度100超の213 texelが全周の立体角加重輝度積分の44.902%を占め、cap 4で変更するtexelは68,105件だった。
この処理は太陽の完全な分離でも照度の物理校正でもない。未処理IBL＋太陽、IBLのみとの比較を保存する。
cameraに見える背景は一定の線形RGB .18とし、環境内の別建築をBistroのgeometryに見せない。
IBLは照明・反射へ残す。固定露出EV +1、commit固定のKhronos PBR NeutralとsRGB一回で出力する。

CPU画像はBlender 4.5.16 LTS build `3f6797307da5`、Cycles CPU・960×540・32 sample・seed 0、
adaptiveなし、限定したbounce数、CPU OpenImageDenoiseの表示用画像で構図・露出を判断した。
全1,296 mesh・132材質・2,832,120三角形を保持し、元glTF/buffer/textureのbyteは変更していない。
全景は全mesh境界を各辺5%以上の余白でfrustum内へ収めた。巡回のeye経路4 segmentと
全1800 frame×5本のnear-plane rayで侵入0を確認するが、連続したfrustum体積や歩行可能性の証明ではない。
noise除去前/後のscene-linear 32-bit EXRとPNGを生成し、CSM/PBR/IBL前処理/Bloom/AAの実GPU正解画像とは扱わない。
太陽は仰角30度/RGB 1、IBLはcap 4/強度3、露出はEV +1とした。
瓶の近景はfillを追加しておらず暗いため、alpha被覆を色画像だけで受け入れない。

画像閾値は同API反復3回以上・二API差・既知の誤りへの検出感度で受入前に校正する手順とし、
性能はcold準備、1800 frame×2 warm-up＋×3計測、生sampleとphase別p50/p95を記録する手順を固定した。
B2のfixture／scene用数値閾値、既知誤りの検出、alpha 0のcolor／depth被覆0、終了後までの厳格native検証と性能は
[二 API の実 GPU 受入](#bistro-pbr)で確認した。影の被覆、最終画質、性能、メモリ、表示・操作とリサイズは
[常駐と差し替え](#bistro-residency)、[影と HDR](#bistro-lighting)、[B5 の統合受入](#bistro-b5-acceptance)で条件と確認範囲を記録した。
通常 Z（near 0.02、far 500 m）の遠方深度の分解能は、この入力固定時には評価していない。
Python 57件・Node 5件、文書5件のUTF-8/fence・相対link/anchor 124件、全412 payloadのsize/SHA、
固定条件を含む素材reportの再生成とdiff checkを確認した。改行変換による記録hashの不一致を防ぐため、
条件JSONの元byteと新規tool/検証JSONのLFを属性へ固定し、既存alpha reportの参照SHAもGit blobに一致させた。
固定条件のoffline作成時にはRust/native/shaderを変更せず、GPU受入をその作業の成功へ含めなかった。
後続B2の実装・実GPU結果は[Bistro の PBR](#bistro-pbr)に示し、素材の入力走査は取込境界へ置いている。
