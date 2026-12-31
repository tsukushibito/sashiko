# 標準描画・シェーダーと画面効果の検証

標準描画の拡張では [材質テンプレート](#material-shader-verification)、[実行時のシェーダー読込](#runtime-shader-verification)、[肌と眼球](#character-rendering-lab)を検証した。
表示結果は [ポスト処理](#camera-post)、[VFX](#game-vfx)、[自動露出と AgX](#camera-display)を参照。

<a id="watercolor-lab"></a>

## Watercolor Lab

`sashiko-92w9`、`sashiko-vrsp`。[独立した水彩パイプライン](../design/renderer-pipelines.md#watercolor)と
[花の静物](../guides/watercolor.md)を Windows x64、Core i5-14600KF、GeForce RTX 3060 12 GB、
ドライバー 610.88 で検証した。PBR との比較には同じメッシュ、ポーズ、光の向き、カメラを使った。

<a id="watercolor-dither"></a>

### 個体ごとのディザ抜き

`sashiko-o8my`。[まとめ描きの被覆率](../guides/watercolor.md#watercolor-dither)を
[二枚の板を使った試験](../../verification/scenes/watercolor/src/studio/tests/views/reflected.rs)で確認した。
Vulkan と D3D12 は開発検証を有効にし、終了時まで検証エラーはなかった。
WebGPU は Playwright 1.65.0 で Chrome 159.0.8154.108 と Edge 159.0.4402.78 を起動し、
両方で NVIDIA Ampere アダプターを使った。

- 192×96 の下塗りで被覆率を 1 から 0.5 に変更した。板の内側の 32×24 画素で、
  座標の和が偶数の 384 画素だけが残った。板を移動しても同じ位置が残り、隣の板の標本値は不変だった。
  1 に戻したときは下塗りの赤成分が全画素で元に戻った。
- 被覆率 0 とカメラだけに非表示の個体で、反射と投影した影の赤成分がそれぞれ一致した。
  反射元から除外した場合と影を落とさない場合には差が出た。
- `19ea4478` と比べ、既存 21 段の SPIR-V、DXIL、WGSL は全 63 ファイルの SHA-256 が一致した。
  [取り込み試験](../../crates/sashiko-renderer-watercolor/src/tests.rs)では未登録時に追加の段を読まず、
  通常、近くの影、照明検査のいずれも登録前後で Graph の予約量が一致した。
  登録時は被覆率の取得と書き込みがある。処理時間の差は測っていない。
- PBR 比較を含まない Lab の通常配布は共通の 3 段を含めて WGSL が 24 段で、
  ディザ用の段は含まない。開発検証時だけ画素試験用に 2 段を加えた。
  Chrome で両構成の描画結果 20 枚が PNG ファイル単位で一致した（操作画面全体の画像を除く）。

再現には `cargo xtask shaders watercolor --backend all --with-output` と、同じ引数に
`--verify` を付けた照合を行う。ネイティブは[実機試験](../guides/watercolor.md#watercolor-measure)の
`instance_tint_and_transform_cross_a_page`、ブラウザーは[開発検証付きの画素試験](../guides/watercolor.md#watercolor-webgpu)を使う。
取り込みと予約量は `cargo test --locked --lib -p sashiko-renderer-watercolor --features webgpu -- --include-ignored` で調べる。

### 輪郭とにじみの回帰試験

基準は `eec13ee6`。[手順](../guides/watercolor.md#watercolor-measure)の実機試験に
[折り目と細線の検査](../../verification/scenes/watercolor/src/studio/tests/views/strokes.rs)を含めた。
表示変換前の RGBA16F から線形の赤成分を読み、関係のない効果を切った。
修正前は Vulkan で再現し、修正後の表の値は Vulkan と D3D12 で一致した。

| 条件 | 修正前 | 修正後 |
| --- | ---: | ---: |
| 別の法線・接線を持つ 2 面の折り目。中央 16×48 画素で深度がクリア値の画素数、揺らぎ 0／1／2 | 0／22／48 | 0／0／0 |
| 平行投影で視点の X を 0 から −2 に移し、同じ面の同一点を追跡 | 0.750 → 0.292 | 0.750 → 0.750 |
| 湿り気 0.24 の黒い 1 画素線を白地で 1 画素移動、線の中心 | 0 → 0.217 | 0.223 → 0.223 |
| 同じ線を湿り気 1 で移動 | 0 → 0.909 | 0.915 → 0.915 |
| 乾いた黒い前景と濡れた白い背景。奥行き 259.06／259.10、許容差 0.025、前景の端 | 0.250 | 0 |
| 手前の黒の湿り気を 0 から 1/255 に増やしたときの白い背景 | 1 → 0.563 | 1 → 0.998 |

折り目と横移動は 256×64。細線と境界は修正後に 257×65 でも確認し、縦線と横線で
同じ結果を得た。奥行き 70,000 と 70,002 の乾いた境界でも黒と白を維持した。
同じ面の乾いた部分と濡れた部分の境界を 2×2 の区画内と区画間に置いたとき、
乾いた黒はどちらも 0、濡れた黒はそれぞれ 0.521、0.507 になった。

揺らぎと歪みをともに 1 または 2 にして、乾いた黒の 1 画素線を縦横それぞれ
16〜47 画素目まで移動した。細線の変位を制限する前は、両方を 2 にすると
横線に直交する幅 17 画素を探しても赤が 0.95 を下回らない箇所が各寸法で 31 あった。
制限後は線の中心の赤が最大 0.500 で、欠けは 0 箇所だった。

[姿勢の予約試験](../../crates/sashiko-renderer/src/pipeline/scene_pairs.rs)では別々に準備した
2 組の `Meshes` に 3 姿勢ずつを持たせる。修正前は 4 件目で容量超過、修正後は
自動予約でも `reserve_frame_poses(6)` でも同じ Graph に 6 件を記録できた。
[水彩の上限超過](../../verification/scenes/watercolor/src/studio/tests/views.rs)は
`Draws`、上限 2、必要数 3 を返し、次のフレームで登録済みの 2 ビューを描けた。

### 発色と動き

- 1920×1080、既定の視点と時刻、FXAA ありで `--compare` を両 API で実行した。
  `cargo sashiko qa diff` で sRGB の各チャンネルの許容差を 2、変化率の上限を 0.5% とすると、
  Vulkan と D3D12 の差が 2 を超えたのは 2,073,600 画素中、水彩 230 画素（最大差 34、修正前は 658 画素で最大差 36）、
  PBR 413 画素（最大差 93）。Vulkan で `--write-control` の出力を読み直した 4 秒後の水彩は
  0 秒の水彩と全画素一致した。`--sequence DIR --tour` の 240 枚でも先頭は同じ絵になった。
- 1280×720、Vulkan、`--no-fxaa` で、にじみ、縁の濃淡、粒状感、紙の凹凸、歪み、輪郭の揺らぎをそれぞれ単独で切ると、
  通常の水彩との最大チャンネル差が 2 を超えた画素数は順に 381,904、35,013、360,107、37,994、146,869、85,449。
  6 項目をすべて切ると下塗りと一致した。`--view paper` は時刻と視点を変えても全画素一致した。
  両 API で 1×1、1×127、127×1 の画像も読み戻せた。
- [実機試験](../../verification/scenes/watercolor/src/studio/tests/captures.rs)は平面を重ね、
  濡れた背景から乾いた前景への混入を調べる。256×144 と 257×145 で境界をまたぐ横 48 画素の
  最大差はともに 0。手前も濡らすと境界から 3 画素内側と外側の差はどちらの寸法でも 115 と 40。
  縁の濃淡だけを有効にすると乾いた側だけが暗くなった。結果は両 API 共通。
- RGBA の 1 成分ずつを変えたマップで、制御画面の R、G、B がそれぞれ歪み、粒状感、湿り気に対応することを確認した。
  A が 0、128、255 の下塗りは、両 API で順に sRGB `[254,252,248]`、`[217,29,40]`、`[185,0,2]`。
  紙色を残す A = 0 でも手前の深度が保たれた。別の試験でスキニングの動き、紙の固定、
  描画方式を交互に切り替えたときの同一姿勢の再現を確認した。
- 比較機能を外した水彩単体の PNG は、各 API で比較機能ありとファイル全体が一致した。
  Vulkan の固定視点 640×360、240 枚で、左上の壁（左から 13%、上から 56% の範囲）と
  布（横 17〜38%、縦 79〜100% の範囲）は最後から先頭を含む隣接フレーム間の最大差が 0。
  [2 ビューの試験](../../verification/scenes/watercolor/src/studio/tests/views.rs)では不正な材質と
  再準備前の差し替えを拒否し、準備後は同じ Graph 内で赤と青の紙が混ざらず、非表示にすると紙だけが残った。
- 動く細い茎には低解像度で明暗の変化が残る。640×360 の 240 枚を循環させ、同じ位置で前後の
  RGB 差が各 8 以下、かつ中間フレームのいずれかの成分が前後の範囲を 64 より大きく外れた画素を数えた。
  1 フレーム平均で固定視点は修正前 0.27 から修正後 0.42、周回は 0.73 から 1.17 になった。
  この集計には細い形状が 1 フレームだけ画素を通過した場合も含む。

### 1080p のフレーム時間

`release`、比較機能を外した既定の水彩で、1 フレームずつ完了を待つ。
縮小の追加で 67 描画から 68 描画になった。追加で予約する半解像度の RGBA16F 画像は
1 ビューあたり 2 枚、画素データだけで約 7.91 MiB。実際のドライバー割り当て量とは異なる。
各回の最初の 120 枚を除き、3,000 枚を 3 回、API と修正前後の順を交互に入れ替えて測った。
CPU は姿勢の更新、グラフ構築・コンパイル、準備、記録、提出、回収の計測区間の合計。
経過時間は更新開始から GPU 完了待ちと資源の回収までで、GPU 時間を別に足す必要はない。

単位は ms。各パーセンタイルは 3 回の中央値、括弧内は 3 回の最小〜最大、最長は各条件の全 9,000 枚の最大値。

| API | 版 | CPU p95 | GPU p50 | GPU p95 | 経過 p95 | 経過 p99 | 最長 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Vulkan | 修正前 | 3.822 | 1.429 | 1.451（1.450〜1.452） | 5.385（4.955〜5.761） | 7.676 | 11.189 |
| Vulkan | 修正後 | 3.416 | 1.238 | 1.246（1.240〜1.371） | 4.729（3.323〜5.302） | 6.076 | 10.400 |
| D3D12 | 修正前 | 4.714 | 1.380 | 1.384（1.384〜1.507） | 6.400（5.405〜6.761） | 8.530 | 11.315 |
| D3D12 | 修正後 | 4.542 | 1.398 | 1.401（1.400〜1.486） | 6.262（5.958〜7.142） | 8.191 | 11.557 |

この静物では修正前後とも両 API 合計 18,000 枚すべてが 60 Hz の目標 16.67 ms 以内だった。
画面表示、読み戻し、PNG 保存は測定外。
[計測方法](../guides/watercolor.md#watercolor-measure)に従い、別の `memory-profiling` ビルドで
各 API 3,000 枚を検査した。準備済み容量内で、計測対象の Rust ヒープ操作、VMA ホスト操作、
ネイティブ資源の生成・破棄は各 0 回。切り替え試験では読み戻しを含めて 20 枚中、最初の 4 枚を除いて同じ条件を満たした。
ドライバー内部の未計測の確保は対象外。

Windows で `--window --smoke --size 960x540 --snapshots DIR` を実行し、両 API でそれぞれ
18 フレームを表示に渡した。PBR と水彩の切り替え、一時停止、中間結果、パラメーター変更、リセット、
851×479 へのサイズ変更とその前後の PNG 保存を確認した。開発検証版では終了処理まで
Vulkan のコア・同期検証と D3D12 のデバッグレイヤー・GPU 検証のエラーはなかった。
既存の `view_pipelines` の実機試験 8 件と `independent_toon` の両 API 各 12 枚も合格した。

<a id="watercolor-webgpu-results"></a>

### ブラウザーでの水彩

`sashiko-w5tu`、`sashiko-n59y`。[ブラウザー用の手順](../guides/watercolor.md#watercolor-webgpu)で
上記と同じ Windows 機を使った。Chrome 159.0.8154.108 と Edge 159.0.4402.78 で
Lab が取得したアダプターはどちらも NVIDIA Ampere で、フォールバックは無効だった。
当時の水彩の 7 段は既存の SPIR-V 変換と Naga の検査を通った。
WebGPU 専用の変換規則を追加せず、ネイティブ 14 段の承認値を維持した。
当時配布した WGSL は共通の SDR 出力 2 段とスキニング 1 段を含め水彩単独で 10 段、
Forward+ 比較ありで 33 段。

#### 画素の一致と許容差

1920×1080、FXAA、時刻 0 の `flowers.png` と `flowers-pbr.png` を
`cargo sashiko qa diff` で比較した。表は全 2,073,600 画素のうち sRGB の RGBA 各成分で
最大の差が 2/255 を超えた画素数と、括弧内に最大差を 8 bit 値で示す。
いずれも上限の 0.5% 以内だった。

| 比較 | 水彩 | PBR |
| --- | ---: | ---: |
| Vulkan と D3D12 | 230（34） | 413（93） |
| Vulkan と Chrome | 279（34） | 353（93） |
| D3D12 と Chrome | 255（30） | 228（46） |
| Chrome の CPU 変形（`09368b12`）と GPU 変形 | 45（24） | 36（46） |

801×451、FXAA なし、時刻 1.25 秒、`--orbit 0.17,0.23,7.5` で 8 種類の表示を調べた。
Chrome と Vulkan で差が 2 を超えた画素は、仕上がり 23、下塗り 7、制御 3、深度 0、
にじみ 22、縁 52、紙 0、影 9。時刻を 4 秒進めた静物と、PBR に切り替えて戻した静物は、
それぞれ同じ構成での切り替え前の PNG と一致した。
Chrome と Edge は水彩単独、PBR 比較ありの両方を配布構成と開発検証構成で試した。
読み戻した同名の PNG は、水彩単独の 20 枚と比較ありの 23 枚で、ブラウザー間でも
検証の有無でもバイト単位で一致した。1×1、1×127、127×1 も含む。
固定姿勢ではブラウザーが合成する前に表示用 Canvas を複製し、読み戻し専用の
Graph で描き直した PNG と全画素が一致した。旧版との比較では水彩単独の 20 枚と
比較ありの 23 枚すべてが同じ許容範囲に収まった。GPU 変形で提出の上限だけを
1 枚から 2 枚に変えたときは、水彩の 20 枚がバイト単位で一致した。
幅 390、866、1440 のブラウザーで操作欄の横幅を確認し、不正な PNG を選んだ後に
有効な制御マップを読み直し、FXAA の切り替えとリセットまで操作できた。
`--single-file` で作った HTML は Playwright でネットワークを無効にして直接開いた。
Chrome、Edge ともに、操作中に保存した水彩単独の 3 枚と比較ありの 5 枚が
ローカルサーバーで配信した場合とバイト単位で一致した。

[線形色の試験](../../verification/scenes/watercolor/src/studio/tests/views/strokes.rs)は
WebGPU、Vulkan、D3D12 で同じメッシュと条件を使う。256×64 と 257×65 の細線の
赤成分は湿り気 0.24 で 0.223、湿り気 1 で 0.915。縦横とも 1 画素ずらしても変わらなかった。
乾いた線の赤の最大は 0.500。折り目の欠けは揺らぎ 0、1、2 ともに 0 画素で、
平行投影で同じ位置を追跡した赤成分も 0.750 を保った。

#### 花の変形と描画待ち

同じ実機で、水彩単独の `09368b12` と `98470ca9` を比較した。
比較には 1920×1080、FXAA 有効、花が動く既定の構図を用いた。解像度、影、にじみ、
紙の処理は同じ。ネイティブ版の測定は画面表示を省いているので、ブラウザーの
再生頻度とは分けて扱う。

- Chrome の CPU プロファイルでは、旧版の `draw` のスタックを含む 1,485 サンプル中
  976 件（65.7%）が `Still::animate` を通り、966 件が `set_joint_transforms` を通った。
  子のサンプルは親にも含まれる。プロファイル中の時間は性能比較に使っていない。
- ブラウザーでは共通の `ComputeSkinProgram` を使って花の頂点を変形する。
  以前は 17 メッシュの変形済み 24,133 頂点を毎回送っていた。姿勢用のデータは
  1,158,384 B から 208,896 B（17 組 × 128 関節分 × 96 B）になった。
  ほかのデータも含めた `GPUQueue.writeBuffer` の実測は 1 枚あたり 1,174,640 B から
  225,152 B に減った（約 81% 減）。変形前の頂点とウェイトも含む初回のメッシュ転送は 5,817,264 B で、
  起動時に実際のストリームのサイズから容量を求める。
- 1 枚だけ提出できる条件で、Chrome の通常 UI に計測を追加して各 240 枚を 2 回測った。
  `getCurrentTexture` から戻ってコマンドエンコーダーを作り始めるまでの p95 は
  CPU で変形した場合が 12.5 / 12.5 ms、GPU で変形した場合が 0.8 / 0.7 ms。
  別に `timestamp-query` で最初のパスの開始から Canvas 表示パス終了までを測ると、
  p95 はそれぞれ 7.27 / 8.52 ms、6.68 / 6.62 ms だった。後者には 17 回分の
  スキニングの計算も含む。GPU のクロックやブラウザーの負荷は固定していない。

次に計測用のプロファイラーを外し、同じ Chrome プロセスでオフラインの単一 HTML を
旧版、新版、新版、旧版の順に再生した。各回 120 枚を除き 720 枚を測った。
更新コールバックは毎秒 59.97〜60.00 回。表の見送りはコールバックが来たのに
提出できなかった回数。

| 順序 | 姿勢の計算 | 未完了の上限 | 提出枚数/秒 | 見送り | 提出間隔 p95 | 25 ms 超 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 1 | CPU | 1 | 44.27 | 255 | 36.5 ms | 251 |
| 2 | GPU | 2 | 59.99 | 0 | 17.9 ms | 0 |
| 3 | GPU | 2 | 60.00 | 0 | 18.2 ms | 0 |
| 4 | CPU | 1 | 35.59 | 493 | 42.5 ms | 453 |

GPU で変形して上限だけを 1、2、2、1 枚の順に変えた別の 720 枚ずつの試験では、
見送りは 9、0、0、0 回。先に行った 420 枚ずつの試験（上限 2、1、1、2 枚）では
0、5、6、0 回だった。このとき更新自体が毎秒 56〜57 回で、2 枚まで提出しても
毎秒 56.56、57.12 枚にとどまった。上限 2 枚で待ちの影響を減らす代わりに、
フル HD で準備時に作ったバッファーとテクスチャの指定サイズの合計は
GPU 変形で 1 枚分を準備した場合の約 162.1 MiB から 246.5 MiB に増えた。
差は 88,527,104 B。CPU 変形の旧版では 158.6 MiB。画像は画素数と形式から
計算しており、Canvas、ドライバー内の配置や実際の常駐量は含めていない。

#### 再生中の提出頻度

この節はホスト共通化前の GPU スキニングと 2 枚並行の効果を調べたもの。
共通化した版の計測は[画面更新と未完了フレームの管理](#browser-host-results)を参照。

[再生計測](../../verification/scenes/watercolor/web/playback.js)では
Playwright 1.65.0 のヘッドレスブラウザーを `--enable-gpu` で起動し、ローカル配信した
配布版の再生ボタンを押した。追加のキュー待ちや読み戻しはない。
各回 120 枚の予熱後に 3,000 枚を計測し、最初と最後の提出時刻の差を使って
2,999 区間の提出頻度を計算した。間隔の単位は ms。物理画面の表示頻度は未測定。

| ブラウザー | 提出枚数/秒 | 見送り | 間隔 p50 | p95 | p99 | 最長 | 25 ms 超 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Chrome 1 | 59.998 | 0 | 16.7 | 18.4 | 19.3 | 22.3 | 0 |
| Chrome 2 | 60.004 | 0 | 16.7 | 18.1 | 18.9 | 26.0 | 1 |
| Chrome 3 | 59.996 | 0 | 16.7 | 18.2 | 19.2 | 29.2 | 1 |
| Edge 1 | 57.899 | 11 | 17.4 | 19.5 | 20.5 | 86.7 | 4 |

このときの更新頻度は Chrome が毎秒 60.00 回前後、Edge が毎秒 58.11 回だった。
見送りの集計にはコールバックが届かない時間が含まれない。

`--playback --single-file` を指定し、単一 HTML をオフラインでも測った。
旧版はその時点のコードで `site/` を用意し、新版の計測ツールに同じ出力先と
`--no-build` を指定した。
各回 120 枚の予熱後に 3,000 枚を記録した。比較版は水彩を選んで再生した。
このときの Chrome の更新頻度は毎秒 56.50〜56.69 回だった。

| 測定順 | 構成 | 更新回数/秒 | 提出枚数/秒 | 見送り | 提出間隔 p95 | 25 ms 超 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 1 | 新版・水彩 | 56.56 | 56.52 | 2 | 19.4 ms | 0 |
| 2 | 旧版・水彩 | 56.50 | 29.17 | 2,810 | 51.5 ms | 2,458 |
| 3 | 新版・PBR 比較あり | 56.69 | 56.64 | 3 | 19.5 ms | 0 |

新版の水彩単独で計測区間を 6,000 枚に延ばした別の回では、更新は毎秒 57.00 回、
提出は毎秒 56.57 枚で 45 回見送った。提出間隔は p95 が 19.7 ms、p99 が 20.9 ms、
最長が 52.3 ms。25 ms を超えたのは 10 回だった。

配信方法を切り分けるため、Chrome の同じタブで、単一 HTML、ローカル配信、
ローカル配信、単一 HTML の順に各 900 枚を再生した。各回とも直前の空ページと
再生前後の一時停止中は 180 区間ずつ計測し、更新頻度は毎秒 60.00 回前後だった。
提出頻度は順に 60.00、59.99、59.94、60.00 枚/秒、見送りは 0、0、1、0 回。
単一 HTML でも 60 Hz の更新に追従できた。別の回で更新自体が遅くなった原因は未特定。

Chrome で単一 HTML を開き、合成についても再生とは別の試行で調べた。
DevTools の `Tracing.start` で `blink.user_timing`、`disabled-by-default-devtools.timeline.frame`、
`disabled-by-default-display.framedisplayed` を有効にし、予熱後の最初と最後の提出に
`performance.mark` を置いた。1,200 枚のこの区間（19.983 秒）には
[表示の通知](https://chromium.googlesource.com/chromium/src/+/HEAD/components/viz/service/display/display.cc)
`Display::FrameDisplayed` が 1,199 回あり、毎秒 60.00 回、間隔の p95 は 16.78 ms、
最長は 17.56 ms だった。
[合成フレームの判定](https://chromium.googlesource.com/chromium/src/+/HEAD/cc/metrics/compositor_frame_reporter.cc)
`PipelineReporter` は 1,199 件すべてが `STATE_PRESENTED_ALL`。
一方、`benchmark` を含めて広く記録した別の 360 枚の試行では、毎秒 56.30 枚の提出で
`STATE_DROPPED` が 1 件あった。合成側の通知は操作欄を含むページ全体のものなので、
水彩の更新回数は別途キュー提出で確認する。

#### WebGPU のフレーム時間

別の計測では、配布構成で水彩単独の花の時刻を毎回 1/60 秒進め、1 枚ずつ回収した。
解像度、FXAA、予熱、計測枚数は再生時と同じ。姿勢の設定開始から、描画要求が戻るまでが「提出」、
キューの完了通知を待って回収するまでが「完了」。完了には提出が含まれる。
「開始間隔」は連続する描画開始時刻の差で、ブラウザーのスケジューリングも含む。

単位は ms。パーセンタイルは各 3 回の中央値、括弧内は範囲。最長と 16.67 ms 超の枚数は
9,000 枚の集計。旧版は同じ手順で取得した `sashiko-w5tu` の計測値を再掲した。

| ブラウザー | 提出 p95 | 完了 p50 | 完了 p95 | 完了 p99 | 完了の最長 | 16.67 ms 超 | 開始間隔 p95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Chrome 旧版 | 16.4 | 25.5 | 30.4（30.1〜31.7） | 35.7 | 61.4 | 7,807 | 34.8 |
| Chrome 新版 | 3.1 | 10.4 | 14.5（14.5〜14.6） | 15.9 | 49.3 | 73 | 17.0 |
| Edge 旧版 | 16.6 | 22.4 | 30.8（30.0〜31.5） | 35.9 | 43.7 | 6,257 | 35.5 |
| Edge 新版 | 3.5 | 11.8 | 15.9（15.9〜16.1） | 16.8 | 41.7 | 105 | 18.5 |

新版で初回の設定、801×451・FXAA なしへの変更、元の設定への復帰にかかった時間の中央値は、
Chrome が 788.7、378.8、174.5 ms、Edge が 847.4、413.9、396.1 ms。
いずれもキューの完了待ちを含む。ダウンロードとデバイスの取得は含まない。

#### Canvas への提出と資源の回収

[Runtime の試験](../../crates/sashiko-renderer-core/tests/webgpu_runtime/canvas.rs)では、
出力未選択、寸法不一致、異なるデバイスを拒否した後、画像 1 枚分の容量で続けて描画できた。
受理票の画像を手放しても、完了前には再利用できなかった。後から提示する API でも描画できた。
この共通経路は `sashiko-w5tu` で Chrome、Edge、CI 用の Chromium 158.0.8127.18
（SwiftShader）を使って確認した。

今回の [Lab の試験](../../verification/scenes/watercolor/web_check.py)では、同じターンに
異なる姿勢を 2 枚提出して 3 枚目が見送られること、Canvas と保存画像が最後の姿勢に
一致することを確認した。2 枚とも未回収の状態から寸法変更と終了も試した。

水彩単独の `memory-profiling` ビルドで、120 枚の予熱後に 600 枚を 1 枚ずつ回収した。
[計測コード](../../verification/scenes/watercolor/web/measure.js)は `GPUDevice.create*`、
テクスチャのビュー生成、バッファーとテクスチャの明示的な破棄を監視する。
JavaScript の GC とドライバー内部の確保は未計測。Chrome と Edge の計数は一致した。
表は線形メモリの大きさを除いて 1 枚あたりの値。

| 測定項目 | 変更前（`09368b12`） | 変更後 |
| --- | ---: | ---: |
| コマンドエンコーダー作成 / キュー提出 | 1 / 1 | 1 / 1 |
| Canvas のテクスチャ取得 / そのビュー作成 | 1 / 1 | 1 / 1 |
| 再利用する GPU 資源の生成 / 明示的な破棄 | 0 / 0 | 0 / 0 |
| Rust の確保 / ゼロ初期化確保 / 再確保 / 解放 | 16 / 0 / 0 / 16 | 16 / 0 / 0 / 16 |
| Rust の確保量 / 解放量 | 264 B / 264 B | 264 B / 264 B |
| Wasm 線形メモリの大きさ（計測前後で変化なし） | 29,425,664 B | 27,328,512 B |

Rust の計数には Wasm の呼び出しをまたぐ完了通知も含む。
表示先の取得、Graph の組み立てとコンパイル、完了の回収はそれぞれ 0 回だった。
提出と完了通知を含む **Rust ヒープ操作ゼロは未達**。共通の WebGPU Runtime
（`wgpu` 30.0.2）の課題を `sashiko-vnr6` で追跡する。

別に同じターンで 2 枚提出し、`ready()` が成立するまで回収する試験を行った。
32 組の予熱後に 300 組を測定した。水彩単独で Rust の確保と解放は各 9,600 回、
各 158,400 B。比較版で毎組水彩から PBR に切り替えると、各 8,700 回、各 150,000 B。
Wasm はそれぞれ 27,328,512 B、34,996,224 B から増えなかった。
各構成でエンコーダー作成とキュー提出は各 600 回、それ以外の
`GPUDevice.create*` は 0 回だった。

#### ネイティブ版の確認

ネイティブ版では初回のメッシュ転送容量の計算を変更した。
Vulkan・D3D12 を有効にした水彩の実機試験は、配布、開発検証、
PBR 比較とメモリ計測の 3 構成でそれぞれ 6 件とも合格した。
Vulkan のコア・同期検証と D3D12 のデバッグレイヤー・GPU 検証は終了まで異常なし。
各 API の水彩単独でも 120 枚の予熱後、68 描画で 3,000 枚ずつ計測し、
Rust の 4 操作と再利用する GPU 資源の生成・破棄の検査に合格した。

このメモリ計測中に、完了待ちを含めた時間が 16.67 ms を超えたのは Vulkan で 7 枚、
D3D12 で 79 枚。D3D12 の最長は 112.68 ms で、CPU の提出区間が 97.94 ms、
GPU での Graph 実行は 2.51 ms だった。時間の比較はメモリ計測を外して別に行った。

同じ水彩シェーダーで、配布用の水彩単独版を各 120 枚予熱後に 1,800 枚ずつ 2 回測った。
Vulkan 旧→新、D3D12 新→旧、D3D12 旧→新、Vulkan 新→旧の順。
表の p95 は 2 回の値（ms）。16.67 ms 超は 3,600 枚での合計。

| API | 版 | Graph 構築 p95 | GPU p95 | 完了までの p95 | 16.67 ms 超 |
| --- | --- | ---: | ---: | ---: | ---: |
| Vulkan | 旧 | 11.52 / 10.48 | 5.66 / 5.56 | 18.85 / 17.98 | 943 |
| Vulkan | 新 | 10.54 / 10.19 | 3.29 / 2.75 | 15.36 / 14.30 | 44 |
| D3D12 | 旧 | 12.95 / 10.31 | 5.83 / 5.40 | 20.83 / 17.72 | 647 |
| D3D12 | 新 | 12.70 / 10.40 | 5.66 / 5.15 | 19.49 / 16.22 | 376 |

両版ともネイティブの変形は CPU で行う。今回の再計測では旧版でも
以前の 1080p 計測より長く、同じ版でも CPU と GPU の時間に振れがあった。
各組で新版の完了 p95 は短かったが、差をブラウザー用の変更による効果とは判断できない。

<a id="browser-host-results"></a>

## 画面更新と未完了フレームの管理

`sashiko-xjei`。Windows、GeForce RTX 3060 で、`e856cd65` と `d8dfd0cb` を比較し、
[`BrowserHost`](../design/game-engine.md#browser-host) と
[`FramesInFlight`](../design/renderer-pipelines.md#frames-in-flight) の導入を確認した。
水彩単独の Wasm の依存関係に `sashiko-renderer-pbr` は含まれない。

[時刻を指定する試験](../../crates/sashiko/web/browser-host.test.mjs)は Node.js で 8 件合格。
自動実行と外部駆動の引き継ぎ、見送り後の再試行、停止中の編集と回収、タブ復帰、
更新頻度の制限、再入と誤った戻り値の拒否、例外時の停止を確認した。

### Chrome と Edge

[ブラウザーでの検証と計測](../guides/watercolor.md#ブラウザーでの検証と計測)と同じ
Playwright 1.65.0 で Chrome 159.0.8154.108 と Edge 159.0.4402.78 を起動した。
どちらも NVIDIA Ampere を使い、フォールバックは無効だった。

- 配布構成と `development-validation` の両方で、ローカル配信では水彩単独 20 枚、
  PBR 比較あり 23 枚、単一 HTML のオフライン試験ではそれぞれ 3 枚、5 枚の PNG が
  共通化前の Chrome の出力とバイト単位で一致した。表示変換前の画素検査も通過した。
- [外部駆動](../../verification/scenes/watercolor/web/external.js)では表示幅 0 と
  サイズ不一致による提出失敗から復帰し、同じターンに 2 枚を提出できた。
  続く 1 枚は 2 度見送って一時停止後に提出した。更新は計 3 回で、最後に未完了の描画は残らなかった。
- [操作試験](../../verification/scenes/watercolor/web_check.py)ではページをキャッシュする場合と、
  サイズ変更中にページを閉じる場合の `pagehide` を再現した。後者では処理の終了を待って
  デバイスを 1 回だけ破棄した。

#### 再生頻度

再生は 1920×1080、FXAA 有効、花が動く既定の構図で、毎回 120 枚を予熱した。
測定対象はブラウザーの更新コールバックと Canvas への提出で、物理画面の表示時刻は未測定。

配布版の再生ボタンを使い、`--playback --warmup 120 --frames 3000` で各 3,000 枚を測った。
比較版でも水彩を選んだ。提出間隔は ms。ローカル配信、単一 HTML とも更新コールバックの
99.7% 以上で提出した。いずれの回も更新通知が毎秒 60 回に届かず、提出も 60 枚/秒を下回った。

| ブラウザーと配布方法 | 更新回数/秒 | 提出枚数/秒 | 見送り | p50 | p95 | p99 | 最長 | 25 ms 超 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Chrome ローカル配信 | 57.22 | 57.05 | 9 | 17.8 | 19.9 | 21.0 | 36.6 | 4 |
| Chrome 単一 HTML | 57.62 | 57.58 | 2 | 17.7 | 19.9 | 20.8 | 35.1 | 1 |
| Chrome 単一 HTML・比較版 | 57.49 | 57.45 | 2 | 17.7 | 19.8 | 21.0 | 25.8 | 1 |
| Edge ローカル配信 | 57.10 | 57.08 | 1 | 17.7 | 19.6 | 20.9 | 24.1 | 0 |

共通化だけの影響を調べるため、Chrome の同じタブで水彩単独の単一 HTML を交互に開いた。
ネットワークを無効にし、毎回空ページと一時停止中で 120 区間ずつ更新頻度を測ってから、
[再生計測](../../verification/scenes/watercolor/web/playback.js)で各 900 枚を記録した。
見送りは更新コールバックが来ても提出しなかった回数を指す。

| 順序 | 版 | 停止中の更新/秒 | 再生中の更新/秒 | 提出枚数/秒 | 見送り | 提出間隔 p95 | 25 ms 超 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 変更前 | 57.11 | 57.24 | 57.12 | 2 | 20.4 ms | 1 |
| 2 | 共通化後 | 57.19 | 56.83 | 56.83 | 0 | 19.9 ms | 1 |
| 3 | 共通化後 | 56.40 | 56.17 | 56.17 | 0 | 19.4 ms | 0 |
| 4 | 変更前 | 57.92 | 56.09 | 56.09 | 0 | 19.5 ms | 0 |

この 4 回は更新自体が毎秒 60 回に届かなかった。共通化後は 2 回とも全更新で提出でき、
提出間隔の p95 に繰り返し 1 ms 以上の悪化は見られなかった。

#### 自動更新と外部ループ

Chrome の同じタブで水彩単独の公開 API を直接使い、UI の更新を省いた。
同じ 1920×1080、FXAA 有効のシーンで `update` から経過秒数で花の姿勢を進め、
`draw` と `ready` は Lab の同名の関数を呼んだ。予熱 120 枚の後に各 1,800 枚を計測した。
自動実行は `BrowserHost.run()` を使った。外部駆動では `setTimeout` で
次の期限まで待ち、実際の `performance.now()` を `frame` に渡した。
期限は 1,000 / 60 ms ずつ進め、1 周期以上遅れたら現在時刻から設定し直した。
両方式で `requestAnimationFrame` を別に数え、終了時に更新回数と提出枚数が一致し、
一時停止して回収した後は `needsFrame` が偽になることを確かめた。

| 順序 | 駆動 | ブラウザーの更新通知/秒 | 描画呼び出し/秒 | 提出枚数/秒 | 見送り | 提出間隔 p95 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 1 | 自動 | 57.096 | 57.096 | 57.033 | 2 | 19.6 ms |
| 2 | 外部 | 57.027 | 59.995 | 59.995 | 0 | 18.8 ms |
| 3 | 外部 | 56.567 | 60.002 | 60.002 | 0 | 18.2 ms |
| 4 | 自動 | 57.537 | 57.537 | 57.441 | 3 | 19.6 ms |

外部駆動では毎秒約 60 枚を提出できた。ブラウザーの更新通知よりも多く提出したため、
すべてが個別に表示されたとはいえない。Lab の通常再生は引き続き自動更新を使う。

#### 1 枚ずつ回収したときの時間

時刻を変えて測った `memory-profiling` 構成で、姿勢指定から提出までの p95 が
変更前 0.9 ms、変更後 3.9 ms だったため、同じ Chrome プロセスで順序を入れ替えた。
ローカル配信した水彩単独を [`measure.js`](../../verification/scenes/watercolor/web/measure.js)
で各 120 枚予熱し、600 枚ずつ測定した。表は各試行の p95（ms）を実行順に示す。
完了は姿勢指定からキューの完了通知を受け取り、結果を回収するまでの時間。

| 構成 | 測定順 | 提出まで | 完了まで |
| --- | --- | --- | --- |
| 配布 | 旧 → 新 → 新 → 旧 | 3.3 / 3.6 / 3.6 / 3.8 | 15.5 / 16.1 / 16.0 / 15.5 |
| `memory-profiling` | 新 → 旧 → 旧 → 新 | 3.4 / 3.4 / 3.3 / 3.6 | 15.9 / 15.6 / 16.2 / 13.7 |

同じ構成で隣り合う新旧の提出時間の差は最大 0.3 ms で、最初の 3.0 ms の差は再現しなかった。

#### 未完了フレームとメモリ

水彩単独を `memory-profiling` でビルドし、Chrome と Edge で 120 枚の予熱後に
600 枚を 1 枚ずつ回収した。別に Chrome で共通化前後の両方を、
[同じ計数方法](../../verification/scenes/watercolor/web/measure.js)で次のように測った。
同じターンで姿勢を変えて 2 枚提出し、3 回目の `draw()` と `ready()` が偽になることを確認して
キューの完了後に全件を回収する。32 組の予熱後に 300 組、計 600 枚を測定した。
2 枚を提出して 3 回目を見送るまでの p95 は両版とも 5.1 ms だった。

いずれもテクスチャ取得、表示用ビューの作成、コマンドエンコーダーの作成、キューへの提出は
各 600 回。再利用する GPU 資源の生成・破棄は 0 回。Wasm の線形メモリは
27,328,512 B から増えなかった。表示先の取得、Graph 構築、回収での Rust ヒープ操作は 0 回。
提出と完了通知を含むと確保と解放が各 9,600 回、各 158,400 B で、従来の
1 枚あたり各 16 回、各 264 B が残った（`sashiko-vnr6`）。

### Vulkan と D3D12

[共通キューの実機試験](../../crates/sashiko-renderer/tests/frames.rs)は
[フレーム管理の手順](../development/testing.md#フレーム管理)で両 API の配布、
`development-validation`、`memory-profiling` の各構成を確認した。
同じ Runtime に別の利用者が提出した読み戻しを残し、2 枚分を予約、提出、順に回収した。
満杯時には追加の予約ができず、別の利用者も自分の結果を受け取れた。
各 API で 4 組の予熱後に 32 組、計 96 提出の記録から回収まで Rust のヒープ操作は 0 回。

`cargo xtask shaders cook` と `cargo xtask shaders materials --project renderer` の後、
`sashiko-renderer-pbr` の [`window_capture`](../../crates/sashiko-renderer-pbr/tests/window_capture.rs)
で、未提示の画像の再試行、サイズ変更をまたぐ読み戻し、深度の配置を両 API で確認した。
`--release --no-default-features --features vulkan,d3d12,presentation,window-capture` と、
さらに `development-validation,quality-capture,frame-profiling` を有効にした構成を使った。
[`window_lifecycle`](../../crates/sashiko-renderer-pbr/tests/window_lifecycle.rs)では
中断、復帰とリサイズ前後の提示を確認した。両構成とも `--ignored --test-threads=1` で
計 3 件に合格し、開発検証では Vulkan のコア・同期検証と D3D12 のデバッグレイヤー・
GPU 検証に終了時まで異常はなかった。

<a id="renderer-separation"></a>

## 共通レンダラーと PBR の分離

`sashiko-9o8a`。Windows、GeForce RTX 3060 で [分離手順](../design/renderer-pipelines.md)
の前後を比較した。基準は `487ea086`。旧版の `sashiko-renderer` の標準描画を、
新版では `sashiko-renderer-pbr` から呼び出す。

- `pbr_forward` は Vulkan と D3D12 の Forward+ と Visibility Buffer の計 4 通りで
  分離前後の PPM が全バイト一致した。SHA-256 は
  `f80131b88776e2db249e2138e8e8090f12caa5a4ffc3234193d5a8ee4ecb7ece`、
  中央の SDR は `[199, 21, 2, 255]`、深度は `0.976431`。
- `toon_views` の被覆画素数は 2 カメラで 722 / 200 から 98 / 32 に変わり、
  `mixed_post` は 934 のまま。中央の RGBA も各フレームで旧版と一致した。
- [独立した Toon](../development/renderer-examples.md#independent-toon) は
  標準材質と PBR のクレートを含めずにビルドした。別のワークスペースでも
  `sashiko-renderer` だけを直接の依存先にし、[Toon のパス](../../crates/sashiko-renderer/examples/support/toon_pipeline.rs)
  を組み込んで `cargo check` と `cargo tree` で確認した。各 API のフラグメント 1 ファイルだけを
  配置し、12 フレームを描画。64² と 32² の被覆画素数は 722 と 200 のまま、
  材質更新で全被覆画素が赤から緑になった。準備後 8 フレームは回収までヒープ操作と
  ネイティブ資源の作成・破棄がゼロ。改変したシェーダーは両 API で読み込み時に拒否した。
- 既存の移動遮蔽試験に必要な片面カットアウトと局所光の組を検証用プロファイルに追加した。
  各 API で従来の 309 段は同じハッシュ。追加の Forward+ 2 段と Visibility Buffer 1 段を
  照合し、`cargo xtask shaders materials --project renderer` で各 312 段を検証した。

[専用の合成材質](../development/shaders.md#sample-cook)は承認時の `173248b4` のシェーダーで
3 形式の旧リストを再現した。`487ea086` と移動直後の `059710d7` の HLSL ツリーは同一。
地形の変形に対応した入力では Vulkan と D3D12 は各 50 段中 18 段、WebGPU は
22 段中 6 段が変わる。固定版のコンパイラーで再生成し、Vulkan のリフレクション、
DXIL のシグネチャと資源、WGSL のバインドを比較。ネイティブの仮想影用頂点シェーダー
各 6 段が親地形の高さを読む UV0（位置 3）を追加で使い、描画側の属性と一致する。
試験用の承認リストだけを更新し、配布先での照合手順は維持した。

### 複数の方式と資源の寿命

[実機を専有](../development/testing.md#shared-gpu)して、次のコマンドを実行した。
`$features` は `vulkan,d3d12,memory-profiling` と、これに
`development-validation,graph-diagnostics` を加えた 2 通り。

```powershell
cargo xtask test --release -p sashiko-renderer -p sashiko-renderer-pbr --no-default-features --features $features `
  --test canvas --test camera_exposure --test host_output --test mesh_streaming --test pbr_gpu `
  --test pbr_material --test renderer_setup --test shadow_history --test standard_motion `
  --test view_pipelines --test world_scene -- --ignored --test-threads=1 --nocapture
```

いずれも 75 件合格。`view_pipelines` では一つの Graph に標準と Toon のビューを記録し、
1 回の提出で両方の更新を確定した。各方式に独立した材質表を渡したときと、
共通の標準シーンを使ったときの 2 枚の出力画像はそれぞれ全画素一致した。
`mesh_streaming` では転送途中の公開を拒否し、破棄後も旧版が有効なことを確認した。

`SASHIKO_MATERIAL_FIXTURE` に[専用の材質出力](../development/shaders.md#sample-cook)を設定し、
上の 2 構成で `material_graph` の 6 件と `sashiko-ui-renderer` の `targets` の 4 件も合格した。
合成材質の静止画・動きと、描画先やフォントの再配置を確認し、各構成で `view_pipelines` の
8 件をもう一度実行した。

### WebGPU の生成物とブラウザーでの確認

`cargo xtask shaders cook --backend webgpu` で標準 149 本を準備し、
`cargo xtask shaders webgpu` で Core を含む 159 本を再生成した。標準の各モジュールの
承認値は分離前と同じだった。入力 322 個と出力 159 個を旧パスで集計すると従来の
値と一致し、移動後のパスで集計した 2 項目だけを更新した。
`cargo xtask shaders webgpu --validate-packaged` でも全 159 本が合格した。

Chrome 159.0.8154.108 で NVIDIA Ampere の実機アダプターを使い、通常と
`--development-validation` 付きの両構成で以下を実行した。各構成でランタイム 4 件、
Forward+ の合成材質 1 件が合格した。`$out` は[合成材質の出力先](../development/shaders.md#sample-cook)。

```powershell
cargo xtask verify webgpu --channel chrome
cargo xtask verify webgpu --channel chrome --material-fixture $out
```

### 同じシーンでの時間と定常メモリ

両版とも各版の検証済みシェーダーで `standard_scene_scaling` を使った。
新しい版の実行例を示す。D3D12 は `--api d3d12` に替える。

```powershell
cargo build --locked --release -p sashiko-renderer-pbr --no-default-features --features vulkan,d3d12 --example standard_scene_scaling
target/release/examples/standard_scene_scaling.exe --api vulkan --objects 10000 --visible 50 --warmup 120 --frames 600 --report "$out/vulkan.json"
```

`$out` は[タスクの出力先](../development/workflow.md#task-outputs)とする。
512²、物体 1 万個、可視率 50%、同時進行 2 枚、画面提示なし。
120 枚の予熱後に 600 枚を測った。各 API で旧→新、新→旧の順を交互に 12 組実行し、後半の 6 組では API の順序も反転した。
表は 600 枚の経過時間と、フレーム開始間隔 599 個から毎回求めた p95 と p99 の中央値。
最大値は全 12 回で最も長い間隔を示す。単位はすべて ms。画面の提示間隔や GPU 実行時間とは異なる。

| API | 版 | 600 枚 | p95 | p99 | 最大 | 8.33 ms 超過 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Vulkan | 分離前 | 1247.58 | 2.313 | 3.072 | 9.09 | 2 |
| Vulkan | 分離後 | 1254.32 | 2.315 | 2.953 | 10.98 | 1 |
| D3D12 | 分離前 | 1242.92 | 2.318 | 3.161 | 9.24 | 3 |
| D3D12 | 分離後 | 1264.59 | 2.375 | 3.206 | 12.62 | 3 |

当初の分離直後には経過時間が 7.64% / 9.12% 増加した。`--profile` を加えた別の計測で、
Vulkan のメッシュ接続は 174～191 µs から 315～319 µs、可視性分類は 446～449 µs から
487～489 µs に増えていた。半透明の並べ替え位置を必要なときだけ求め、視錐台の内外判定を
呼び出し側のクレートでも最適化できるようにすると、それぞれ 160～165 µs、444～451 µs になった。

修正後の 600 枚の経過時間は Vulkan で +0.54%、D3D12 で +1.74%。
この場面で比較前に定めた調査の目安（経過時間 +5%、p95 +10%、p99 +15%）には達しなかった。
各版・API の 7,188 区間のうち 120 Hz 相当の 8.33 ms を超えた回数は増えなかったが、
両 API で最長間隔が伸びた。

さらに `--frames 3000` で新旧の順番を入れ替えながら 4 組を測った。表の集計方法は同じで、
超過回数の母数は各行 11,996 区間。経過時間の差は Vulkan +0.27%、D3D12 −0.18%。
この長さでは両 API で 8.33 ms 超過が 2 件ずつ増え、最長間隔の増加は Vulkan のみに現れた。
平均的な変化が小さくても長いフレームが減ったとは判断できない。

| API | 版 | 3,000 枚 | p95 | p99 | 最大 | 8.33 ms 超過 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Vulkan | 分離前 | 6250.72 | 2.322 | 3.301 | 9.44 | 2 |
| Vulkan | 分離後 | 6267.36 | 2.350 | 3.367 | 10.92 | 4 |
| D3D12 | 分離前 | 6163.62 | 2.289 | 2.809 | 9.93 | 1 |
| D3D12 | 分離後 | 6152.43 | 2.266 | 2.757 | 9.25 | 3 |

別ビルドで `memory-profiling` を追加し、同条件で 600 枚を回収まで計測した。
新旧とも両 API で Rust と VMA ホストのヒープ操作、ネイティブ資源の作成・破棄はゼロ、
既存領域のリセットは 1,200 回だった。

<a id="material-uv-gradients"></a>

## 材質の UV 勾配

`sashiko-qwho`。変更前の `59c05b2d` と、[ラスタライズ時の UV 勾配](../design/materials.md#テクスチャの勾配)
を `coarse` に統一した版のコンパイル結果を比較した。

固定 SDK 1.4.341.1 の DXC で[標準シェーダーを再生成](../development/shaders.md)した。
310 モジュールのうち SPIR-V は 126 本、DXIL は 15 本のフラグメントシェーダーが変化した。
SPIR-V の変更分はすべて `OpDPdxCoarse` と `OpDPdyCoarse` を含み、リフレクションは変更前と一致した。
`depth_transformed.frag` と `pbr_forward_plus_transformed.frag` の DXIL に差はなかった。
現在の WebGPU 向け出力では、粗い微分命令の組を 98 モジュールで確認した。

Windows、GeForce RTX 3060 で[合成材質の実機試験](../development/shaders.md#合成材質をコンパイルする)
を実行した。Vulkan と D3D12 の描画とモーションは、検証有効構成と製品構成で計 8 件とも成功した。
固定シーンの中央行で x = 2、8、24、48 の深度は順に 1、0.55、0.35、0.35 との差が
`1e-5` 未満だった。切り抜き越しの背景と UV1 による塗装の違いを確認し、各描画方式と
Visibility Buffer の比較対象の色は成分ごとの差が 0.002 以内だった。速度は未計測。

### WGSL 変換の一本化

[クックと検証](../development/shaders.md#webgpu-用-wgsl-の生成と検証)で Naga 30.0.2 を使い、
共通 144、Core 10、DDGI 21、[合成材質の試験](#material-shader-verification) 22、
[材質見本](../../verification/scenes/renderer/docs/viewer.md#material-lod-gallery) 39 の計 236 モジュールを検査した。
調整後の SPIR-V と変換前後のインターフェースを検証し、Chrome 159 の WebGPU（NVIDIA Ampere）で
各 WGSL の `createShaderModule` と `getCompilationInfo` を実行した。エラー、警告ともに 0 件。
64×32 の Forward+ 合成材質試験では深度と HDR の CPU 参照値、濡れと画像の切り替えを確認した。
ネイティブの共通ステージは Vulkan と D3D12 で各 247 件が従来の承認ハッシュと一致した。

<a id="two-pass-occlusion"></a>

## 「残響の谷」の Forward+ と二段階 Hi-Z

`sashiko-oe0c`。Windows、GeForce RTX 3060、610.88、1×、D3D12 と Vulkan。
[標準カメラの判定](../design/rendergraph.md#two-pass-occlusion)を通常の深度プリパスと比較した。
比較用の草への置き換えは使っていない。
大岩の手前で対象の 52 %、通常の往復で約 4 % のインスタンスを省いた。
通常ツアーでは GPU 時間が両 API で 1 % 未満増え、森林飛行では API により増減が分かれた。
今回の測定では経路を通じて安定した高速化は確認できなかった。

### 視錐台内の判定と画素差

[谷の短縮検査](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/qa/quick.toml)の往復を各 100 フレーム再生した。
初回は履歴を作るため、表は 2～100 枚目の延べインスタンス数。
保留分の内訳は同じフレームに復帰した列と、最終的に除外した列の和になる。
判定対象数は解像度による LOD の違いも含む。

| 解像度 | API | 対象 | 先に描画 | 復帰 | 除外 | 除外率 |
|---|---|---:|---:|---:|---:|---:|
| 640×360 | 両 API それぞれ | 90,632 | 86,601 | 544 | 3,487 | 3.85 % |
| 1920×1080 | D3D12 | 170,567 | 163,660 | 614 | 6,293 | 3.69 % |
| 1920×1080 | Vulkan | 170,567 | 163,659 | 614 | 6,294 | 3.69 % |

各組で同じ実行ファイル、アセット、シェーダー、操作列を使った。固定した 1 本の QA ホストで
640×360 は全 100 枚、1920×1080 は帰路の 80～100 枚目を全画素比較した。欠測は 0。
深度、物体 ID、動き、太陽光と影の各面は一致した。640×360 は全記録面が一致した。
1080p の D3D12 は最終色が一致し、中間 HDR に延べ 3 画素、現在と前回の色履歴に各 2 画素の差があった。
Vulkan の最終色は 92、93 枚目で計 26 / 43,545,600 画素が異なり、最大差は 8 bit の 1 段。
別の同条件の組では計 3 画素、最大 1 段だった。固定ホストの比較で中間 HDR の差が出たのは
D3D12 の 3 画素と Vulkan の 8 画素で、すべて `terrain/2/4` 上の FP16 の 1 段以内だった。
無効同士の対照でも両 API で同じ区画の中間色に各 1 画素の差があり、履歴にも差が出た。
この対照の最終色は一致した。有効・無効間の最終色の差の原因は特定していない。

自動検査の失敗は 0。再投影の確認候補は 640×360 で 19 件、1080p で 7 件あり、
各組の有効・無効で同じだった。[QA](../guides/visual-qa.md#camera-occlusion) で
`quick --technique forward-plus --occlusion two-pass` から、同じ実行ファイルを
`--exe` で固定し、`replay` に `--from 1 --frames 100` または
`--from 80 --frames 21 --extent 1920,1080`、`--limit-mib 6144` を指定する。
`--occlusion off` と `--occlusion two-pass` を別の出力先に再生して `compare` する。
件数は両解像度とも `samples.ndjson` の `info.state.occlusion` を合計した。

### 大岩の裏から横へ移動する場面

[大岩の経路](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/qa/occlusion.toml)を 640×360 で再生した。
両 API の 30、31 枚目の件数は一致した。30 枚目は大岩が視界の大半を占めている。
31 枚目はカメラの履歴を保って左へ 3.5 m 移動し、新たに見える物体をそのフレームで描いた。

| フレーム | 対象 | 先に描画 | 復帰 | 除外 | 除外率 |
|---|---:|---:|---:|---:|---:|
| 30 | 550 | 263 | 1 | 286 | 52.00 % |
| 31 | 568 | 281 | 248 | 39 | 6.87 % |

20、36 枚目のカメラカットで判定を休み、次のフレームで再開した。
同じ API の有効・無効で、保存した 19～40 枚目の 22 枚は全記録面が一致した。
40 枚の自動検査の失敗は 0、確認候補はそれぞれ同じ 11 件だった。
[再現手順](../guides/visual-qa.md#camera-occlusion)

### 通常の描画時間

1920×1080、release、フレーム計測、垂直同期待ちなし。通常ツアーは `valley-no-occlusion` と
`valley-tour`、広域の森林は `forest-no-occlusion` と `forest-flight` を使った。
各 API 内で実行ファイルと入力のハッシュを照合し、`profile compare` でプリセット名と
`--no-occlusion` だけが異なることを確認した。どちらも先頭 120 枚を除いた。
単位は ms。各回の中央値と 95 パーセンタイルを設定ごとに算術平均した。
CPU は描画準備の `render_preparation_ms`、GPU は提示を含まない `gpu_ms`。

| 経路 | API | GPU 中央値 無効 → 有効 | GPU 差 | GPU p95 無効 → 有効 | CPU 中央値 無効 → 有効 |
|---|---|---:|---:|---:|---:|
| 通常ツアー | D3D12 | 11.951 → 12.043 | +0.092 | 12.317 → 12.400 | 3.137 → 3.448 |
| 通常ツアー | Vulkan | 13.244 → 13.291 | +0.047 | 17.181 → 17.271 | 3.258 → 3.591 |
| 森林飛行 | D3D12 | 6.742 → 6.863 | +0.121 | 7.580 → 7.683 | 1.827 → 1.975 |
| 森林飛行 | Vulkan | 7.931 → 7.808 | −0.123 | 9.314 → 9.244 | 1.911 → 2.159 |

通常ツアーで `occlusion_*` の合計と `scene_depth_recovered` は D3D12 で
0.087、0.013 ms、Vulkan で 0.081、0.015 ms だった。判定対象を 64 件単位で分けて
深度補完の間接命令も用意するので、結果が 0 インスタンスの命令も含めると、
フレームの `draws` の中央値は両 API で 1,767.5 から 2,144 へ増えた。
境界箱と間接命令の入力も加わり、`upload_bytes` の中央値は 1,366 から 1,488 KiB になった。
各回で GPU、CPU とも対象全フレームの時間を集計でき、計測区間中のウィンドウは常にフォーカスを維持した。

再現には [谷のゲーム資産](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/docs/guides/assets.md#残響の谷)を生成し、[森林負荷試験](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/docs/rendering.md#forest-trial)用の
10 万 2,400 本の配置を `valley-forest` で追加する。以下の通常ツアーの例で API ごとに
無効、有効、有効、無効の順を 2 巡する。森林飛行は上記のプリセットに置き換え、
`--frames 960` で 1 巡する。出力先は毎回変える。

```powershell
$project = "examples/echoes-of-the-valley"
cargo sashiko --project $project --json profile run valley-no-occlusion --assets $game --api d3d12 --mode frame --no-vsync --frames 480 --warmup 120 --output "$taskRun/off"
cargo sashiko --project $project --json profile run valley-tour --assets $game --api d3d12 --mode frame --no-vsync --frames 480 --warmup 120 --output "$taskRun/on"
cargo sashiko --project $project --json profile compare "$taskRun/off" "$taskRun/on"
```

別の収録で `valley-tour` と `forest-flight` の両方に `--memory --frames 480 --warmup 120`
を指定した。両 API の各 360 枚、計 1,440 枚で、Rust ヒープ操作、VMA ホスト操作、
描画資源・メモリ・記述子の作成と解放は各 0 件。既存のプール等のリセットは
経路ごとに D3D12 で 1,440 回、Vulkan で 2,520 回。ドライバー内部は計測対象外。

### 提示ごとに完了を待つ GPU 計測

大岩付近の時間は[レビューの GPU 計測](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/docs/rendering.md#gpu-passes)で調べる。
画面を読み戻さず、画角 58°、1920×1080、`--froxel balanced` のまま、無効、有効、有効、無効の順に計測する。
大岩の手前と左へ移動した位置を 240 枚ずつ維持し、それぞれの先頭 30 枚を除く。
ゲームの QA とは解像度や近面の距離が異なるため、上の除外率をこの計測には当てはめない。

表は各設定 2 回の中央値の平均、単位は ms。Hi-Z 列は `occlusion_*` の合計で、
各フレーム内で縮約、判定、変換表の整列、描画引数の生成を足してから集計した。
別々に求めた中央値を足しても全体の中央値にはならない。

| 視点 | API | GPU 全体 無効 → 有効 | `scene_depth` 無効 → 有効 | `scene_opaque` 無効 → 有効 | Hi-Z | 深度補完 |
|---|---|---:|---:|---:|---:|---:|
| 大岩の手前 | D3D12 | 5.140 → 5.145 | 0.897 → 0.845 | 2.083 → 1.984 | 0.177 | 0.010 |
| 大岩の手前 | Vulkan | 4.751 → 4.769 | 0.828 → 0.791 | 1.868 → 1.790 | 0.156 | 0.013 |
| 左へ移動後 | D3D12 | 6.193 → 6.233 | 0.741 → 0.716 | 2.476 → 2.423 | 0.153 | 0.009 |
| 左へ移動後 | Vulkan | 5.732 → 5.754 | 0.740 → 0.715 | 2.250 → 2.190 | 0.129 | 0.011 |

大岩の手前でも深度と不透明色を描く時間の短縮を、判定と深度補完の費用が相殺した。
無効にするときは以下に `--no-occlusion`、Vulkan は `--vulkan` を追加する。

```powershell
$shots = foreach ($i in 0..479) {
    $x = if ($i -lt 240) {26.5} else {23.0}
    $view = @{eye=@($x,2.65,152.6); yaw=0; pitch=[math]::Atan(-0.11); tick=(30+$i); fov_y=58; extent=@(1920,1080); terrain_only=$false}
    @{viewpoint=$view; after=$false}
}
@{base="$game/world"; output="$taskRun/replay-view"; viewpoint=$shots[0].viewpoint; shots=$shots} |
    ConvertTo-Json -Depth 8 -Compress | Set-Content "$taskRun/route.json" -Encoding utf8NoBOM
cargo build --release --locked -p echoes-of-the-valley --features review --bin echoes-of-the-valley
./target/release/echoes-of-the-valley.exe --assets $game --review-session "$taskRun/route.json" --froxel balanced --gpu-passes
```

林床は `--forest-tour --mute --frames 480 --no-vsync --gpu-passes` に、API に応じて
`--vulkan` を追加した。無効、有効、有効、無効の順で、最初の 120 枚を除いた各 360 枚の
GPU 中央値は D3D12 で 10.087、10.654、10.216、10.081 ms、Vulkan で
10.389、10.511、10.501、10.370 ms だった。通常の提示間隔とは区別する。

### 遮蔽物が動くときの実機試験

[専用の GPU 試験](../../crates/sashiko-renderer-pbr/src/pipeline/occlusion/tests/gpu.rs)は
同じ Graph 内で互いに向かい合う 2 ビューを記録し、129×93 の深度上でアルファマスクの
遮蔽物を移動する。各ビューの 1,032 件の判定結果を照合し、
64 件の処理単位と 1,024 件の変換ページをまたいで、隠れていた面の深度と色が移動したフレームで
復帰することを確認した。反対側のカメラでは一貫して全数を残し、片方だけをカットしても
他方の履歴を維持した。未投入の記録と空シーンも含む。
D3D12 と Vulkan の通常・開発時検証付きの両構成で通過した。

```powershell
cargo xtask test --release -p sashiko-renderer-pbr --no-default-features --features vulkan,d3d12,memory-profiling,development-validation --lib pipeline::occlusion -- --ignored --test-threads=1
```

### 実ゲームと周辺の描画

`capture,development-validation` の release で両 API とも次の 108 枚を完走した。
24 枚目と 72 枚目でウィンドウを 960×540、1280×720 に変更し、内部解像度も
D3D12 で 2 回、Vulkan で 3 回変化した。D3D12 のデバッグレイヤー、GPU 検証、終了時確認、
Vulkan のコア検証と同期検証で警告・エラーは 0 件。検証中の時間は上の速度比較には含めていない。

```powershell
cargo build --locked --release -p echoes-of-the-valley --bin echoes-of-the-valley --features capture,development-validation
./target/release/echoes-of-the-valley.exe --assets $game --user "$taskRun/resize-d3d12" --tour --mute --stride 2 --frames 108 --no-vsync --check-resize --target-gpu-ms 8 --render-scale 83
```

Vulkan では `--vulkan` を追加し、`--user` の出力先を変える。通常構成でも
`--tour --mute --stride 1 --frames 40 --no-vsync --gpu-passes` に
`--no-depth-prepass` を付けて遮蔽判定が省かれること、別の実行で `--world hiz` を
付けて草の処理とカメラの二段階判定が共存することを確認した。

両 API の通常・開発時検証付き構成で、合成材質とモーション、キャラクター、圧縮ライトマップ、
マップのサンプリング、材質の常駐と混在描画の実機試験も通過した。ライトマップの圧縮・展開の比較で
Forward+ の線形 HDR の最大差は両 API とも 0 だった。

<a id="material-shader-verification"></a>

## 合成材質の評価

`sashiko-povk`。GeForce RTX 3060、64×32、1×、RGBA16F と D32。
[手順](../development/shaders.md#合成材質をコンパイルする)に従い、
[塗装面と背景](../../crates/sashiko-renderer-pbr/tests/material_graph.rs)を同じ視点で描いた。
サンプルゲームはこの検査に含めない。

| 実行先 | 材質ステージ数 | 確認した範囲 |
| --- | ---: | --- |
| Vulkan、D3D12 | 各 50 | Forward+ と Visibility Buffer、カスケードと仮想影、局所光なし・点光源・矩形光源 |
| Chrome 159.0.8154.58 の WebGPU | 22 | NVIDIA Ampere のハードウェア、Forward+、局所光なし、切り抜きと塗膜の 2 状態 |

ネイティブの開発検証付きで静止画、速度、描画方式間の比較が両 API とも通った。
画像の差し替えを加えた製品構成では、不透明な仮画像を UV1 を使うマスク付き画像へ更新し、
塗膜の重みと照明を変えて 8 条件を読み戻した。各 API・方式・影の設定で移行前の
`3f89fa9a` と比較し、色と深度の全 128 ファイルがバイト単位で一致した。
仮想影付き Forward+ の比較元は旧 Forward の同じ条件。
この結果は移行前後の比較であり、異なる描画方式の全画素一致を求めたものではない。

各構成で先頭 3 回を除いた計 40 回は、材質を更新してから色と深度を読み戻して回収するまで、
計測対象の Rust と VMA ホストのヒープ操作、ネイティブ資源の生成・破棄が 0 件だった。
照明ベイクの `sashiko-lighting --test gpu` でも CPU 参照と両 API の照合が通った。

[ブラウザー試験](../../crates/sashiko-renderer-pbr/tests/material_webgpu.rs)は実機の WGSL で
6 組の画像とサンプラーを使った。深度の誤差は 4 点で 0.00001 未満、塗膜と摩耗部の色は
CPU 参照に対して各成分が `0.004 × max(参照値, 1)` 以内だった。
同じ材質に局所光を加えたプロファイルは、材質 6、照明など 4、影と参照表 5、タイル 2 の
合計 17 枚になり、上限 16 と削減後の目安 5 枚を示してクック前に拒否した。

<a id="projected-material-test"></a>

### デカールの投影と反射

`sashiko-6u3l`。Windows、GeForce RTX 3060、ドライバー 610.88、Vulkan SDK 1.4.341.1。
[独立した試験](../../crates/sashiko-renderer-pbr/tests/material_graph/decals.rs)を
[クック手順](../development/shaders.md#decal-shaders)に従い、通常構成と開発検証付きで実行した。
Vulkan と D3D12 のそれぞれで Forward+ と Visibility Buffer を使い、同じ平面に投影した。
受け面の選択、背面と箱の外、重なる順序、連番の小数境界、不透明度、消灯を含む各 9 条件で
64 × 32 の RGBA16F と D32 を読み戻した。法線を傾けると拡散光が弱まり、粗さを下げると
正面の反射が強まった。金属度と[無色の膜](current.md#decal-acceptance)の反射も別々に確認した。

`SASHIKO_MATERIAL_CAPTURE` に構成別の出力先を指定した。全 72 枚の色は有限で、深度は全画素で
0.35 からの差が 0.00001 未満。線形 RGB の最大絶対差は通常構成と開発検証付きの 36 組、
通常構成の API 間 18 組、手法間 18 組でいずれも 0 だった。
各 9 回のうち最初の 3 回を除き、材質パラメーターの変更から読み戻しと回収まで、
計測対象の Rust と VMA ホストのヒープ操作、描画資源の生成・破棄は 0 件だった。

既存の塗膜と下地についても、同じクックで Vulkan 50、D3D12 50、WebGPU 22 ステージの
出力と従来の承認一覧を照合した。`SASHIKO_MATERIAL_FIXTURE` と `SASHIKO_DECAL_FIXTURE`
にそれぞれの出力先を指定し、`material_graph` の実機試験をまとめて実行した。
通常と開発検証付きで各 8 件が成功し、塗膜と下地の色、濡れ、矩形光の記録は両構成で一致した。

<a id="trail-debris"></a>

### 路肩の材質と被覆

地形用の Forward+ で、旧版の小物用テクスチャと `boulder`、新版の
[`trail_debris` と専用の 2 枚](../../crates/sashiko/src/landscape/render/textures/trail.rs)を比較した。
Windows x64、RTX 3060、D3D12 と Vulkan。単独の試験面は
[`material_graph`](../../crates/sashiko-renderer-pbr/tests/material_graph.rs) の正射影で、
x、y が −1～1、z が 0.45 + 0.25 y の板にアトラス全域を割り当てた。
太陽の方向を (0.48, 0.36, −0.80)、照度を 3 lx に固定した。512 × 512 の線形 HDR と深度を
`film` が 0、1、0 の順で読み戻した。地形用に承認したシェーダーに Visibility Buffer は含まない。

旧版は深度が 1 未満の画素が 262,144、新版は 158,232。新版で石と木の区画は全域が不透明で、
落ち葉と苔の全 32 区画はそれぞれに通過する画素と残る画素があった。API 間で被覆の異なる画素は 0。
乾湿で新版の被覆内の RGB は平均絶対差 0.03409 だけ変化し、深度の差は 0。
乾燥に戻すと最初の RGB と完全に一致した。色と深度に非有限値はなかった。
実際の形状、影と道に沿った見え方は[里山の接写と三人称の比較](current.md#decal-acceptance)を参照。

### デカールと地形用シェーダーの照合

次表は承認一覧の SHA-256。`cargo xtask shaders materials --project terrain --verify` で
地形のクック計画とファイルを照合した。路肩の小物用に `trail_debris` を加え、
`837f4ad6f` にあった投影対象の地表、鉱物、構造物を含む Vulkan 236、D3D12 232 ステージは
バイト単位で一致した。追加は API ごとにフラグメントシェーダー 16 本。影と深度は既存のマスク用プログラムを共有する。

| 入力 | API | ステージ数 | 一覧の SHA-256 |
| --- | --- | ---: | --- |
| 単一の受け面 | Vulkan | 25 | `2d7c514520f0e69c155a78748499cbcf59a1bf93fff1425fe9516534cf9731aa` |
| 単一の受け面 | D3D12 | 25 | `4dc21bd28315d394da4e168b0181af49162a8adc3b8e1ba5e4f993be7e7c7f3d` |
| 地形 | Vulkan | 252 | `8341b5c6d2fc9d74a129fc887d8f2e74b350517c53b4343cabc529e50042bf0b` |
| 地形 | D3D12 | 248 | `dd8a8bc1f15595b8f14268ad0ff1bb0632395bf5bee04c7cf38b4680ceb2cdb8` |

同じ単一の受け面を `--backend webgpu` でもクックした。出力した 11 本の WGSL に対し、
Chrome 159.0.8154.108 のハードウェアアダプター（NVIDIA Ampere）で `createShaderModule`、
`getCompilationInfo` と検証エラーのスコープを確認した。コンパイルと検証のエラーは 0 件。
このうち `pbr.frag.wgsl` をそのまま WebGPU の描画パイプラインに渡した。
試験用の頂点シェーダーから画面全体に Z = 0.35、法線 (0, 0, −1) の平面を与え、
上記の `atlas()` で作った 256 × 96 の 4 段を線形 RGBA8 に転送した。正射影、光源方向 (0, 0, −1) の白色平行光、
環境光と影なしで、受け面と連番、照明を同じ 9 条件に切り替えた。
RGBA16F の RGB を D3D12 の Forward+ と比べ、全 18,432 画素で一致した。
ブラウザーでの対象は単体のマテリアルで、本編と Visibility Buffer の検証はネイティブ版で行った。

さらに[診断用の手順](../guides/profiling.md#material-diagnostics)で 8 モード × 2 API を生成し、
4,000 ステージのハッシュを検査した。各一覧から追加の 16 本を除くと、`837f4ad6f` の同じモードの承認値と一致した。
路肩の小物では、被覆を切る `no-cover` の 16 本全てが通常構成と一致した。残りの 7 モードでは
各 12 本が変わり、画質検査用の 4 本は一致した。通常構成と診断版を合わせて、追加した SPIR-V 144 本を
`spirv-val` で検証し、DXIL 144 本を `dxc -dumpbin` で読み出した。
[診断版の承認一覧](../../crates/sashiko/src/landscape/render/diagnostics.sha256)は配布用と分けている。

### サンプルの事前クック

[共通ステージとプロファイル](../development/shaders.md#sample-cook)を別に確認した。
生成先を空にして `cargo xtask shaders cook --backend all` を実行した。
試験用を含む共通ステージは `3f89fa9a` の Vulkan 307、D3D12 307、WebGPU 199 から
それぞれ 247、247、144 に減った。描画クレートの `*-shaders/` 直下を再帰的に集計した
サイズは SPIR-V 48,976,444 → 27,600,136、DXIL 19,311,428 → 10,909,052、
WGSL 18,139,182 → 10,186,697 バイト。いずれもプロジェクト固有の材質を含まない。
以下の登録済み材質を別に作るので、配布サイズの差を示す数字ではない。

`cargo xtask shaders materials --verify` で各 API の機能別検証 18、描画試験 307、残響の谷 155、
植生ツール 40 ステージをクック計画と照合した。配布の一覧と配置済みファイルはそれぞれ
498、1,076、772、542 件で一致した。生成物は Git に追加しない。
[機能別シーン](../guides/examples.md#frame-scene)は 256×160 の `cut` で
Vulkan の QA 出力（`--frames 2 --save 1,2 --only`、固定視点の比較で PASS）と
D3D12 の通常出力 1 枚を確認した。カットが起きる前の、材質と出力形式の読み込み確認に限る。
[材質見本](../../verification/scenes/renderer/docs/viewer.md#material-lod-gallery)では
`cargo sashiko` で近景と遠景を含む 6 材質と台座をクックし、材質ステージは Vulkan と D3D12 が
各 56、WebGPU が 39 だった。各結果を `shader material-plan` と SHA-256 で照合した。

### 読み込みと光輸送

[拡張材質のテスト](../../tools/sashiko-asset-cook/tests/materials.rs)の `inputs` と同じ
glTF を作成し、`SASHIKO_TEXTURE_ENCODER=cpu` と
[レシピ](../../tools/sashiko-asset-cook/tests/materials/recipe.json)でクックした。
[標準ビューアー](../../verification/scenes/renderer/docs/viewer.md#material-inventory)に
[プロファイル](../../tools/sashiko-asset-cook/tests/materials/profile.json)と審査済み一覧を設定し、
`scene-viewer --api <api> <scene> front --capture-1080p <png>` で撮影した。
1920×1080 の RGB は同一 API の厳格と製品で全画素一致。Vulkan と D3D12 の差は
2 画素、最大 7/255。これは実装間の比較で、物理的な正解画像との比較は行っていない。

`cargo xtask test --release -p sashiko-lighting --no-default-features --features vulkan,d3d12,memory-profiling --test gpu -- --ignored --test-threads=1`
で CPU 参照と層のある材質のプローブ・反射を照合した。L1/L2 の許容絶対差は 0.0005、
Vulkan ray query の反射は 0.0001。両構成で 3 件ずつ合格。
`sashiko-lightmap-bake` の Vulkan `--lib` で `budget::tests::` の実機試験も各 3 件合格した。
厳格構成では対象クレートの `development-validation` を加え、どちらも[専有実行](../development/testing.md#shared-gpu)した。


<a id="visibility-measurements"></a>

## Visibility Buffer と Forward+ の比較

`sashiko-xs7n.5`。[描画経路](../design/materials.md#visibility-buffer)と
[実行引数](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/docs/rendering.md#標準描画の方式を選ぶ)を参照。
上の比較条件で再クックし、同一ビルド（exe の SHA-256 先頭 16 桁 `65faad879aaf47f4`）、
同一ルートで `valley-tour` と `valley-visibility` を交互に 3 組ずつ測った。
2 巡目は API の順を、各 API の 2 巡目と D3D12 の 3 巡目は方式の順を反転した。
各試行で先頭 120 枚を除く 360 枚が対応。時間は ms、25 ms 超の表示間隔は 3 回の合計、
メモリは初回終了時の B。GPU 時間は転送や後処理を含む Graph 全体。

| API | 方式 | GPU p50 | GPU p95 | CPU 描画準備 p95 | 表示間隔 p95 | 25 ms 超 | キャッシュ | プロセスの GPU ローカル使用量 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| D3D12 | Forward+ | 11.89 / 11.97 / 11.96 | 12.24 / 12.32 / 12.32 | 3.39 / 3.40 / 3.39 | 17.04 / 17.03 / 16.89 | 0 | 558,813,432 | 1,362,599,936 |
| D3D12 | Visibility Buffer | 10.79 / 10.79 / 10.83 | 10.96 / 10.97 / 10.98 | 3.68 / 3.69 / 3.68 | 16.97 / 17.01 / 16.92 | 0 | 646,172,364 | 1,556,332,544 |
| Vulkan | Forward+ | 12.70 / 12.70 / 12.71 | 13.13 / 13.15 / 13.13 | 3.46 / 3.32 / 3.36 | 16.76 / 16.76 / 16.75 | 0 | 550,519,032 | 2,187,096,064 |
| Vulkan | Visibility Buffer | 11.10 / 11.08 / 11.13 | 11.40 / 11.38 / 11.41 | 3.82 / 3.80 / 3.80 | 16.76 / 16.77 / 16.77 | 0 | 637,877,964 | 3,122,819,072 |

GPU p50 の中央値は D3D12 で 1.16 ms、Vulkan で 1.60 ms 短縮した。一方で CPU の描画準備、
常駐量、計測用の予約は増えている。この経路では VSync により表示間隔にほぼ差がなく、
ほかの GPU や材質構成に対する速度の保証には使えない。両 API の全 12 回で定常区間の
Rust 確保・再確保・解放、VMA host の確保・解放と native 作成・破棄は 0。
登録資産は 419,387,488 B。クックしたシェーダーは各 261 ファイル、DXIL 18,090,212 B、
SPIR-V 46,135,504 B で、読み込んだ PSO 数とは異なる。

画素配置のパス区間の p50 は、画素単位の加算時の初回 D3D12 3.72 ms、Vulkan 2.19 ms から
8×8 集計でそれぞれ 0.79 ms、0.78 ms になった。Vulkan の GPU ローカル使用量は
全描画枠で 4,020,400,128 B、反復配置の共有後 3,475,140,608 B、直接実行の記述子を
分けた後 3,122,819,072 B。計測中のリセットやドライバー内部の処理を確保回数に含めていない。

### 画面と材質の照合

`qa quick` の `--technique visibility-buffer` で両 API とも 100 枚、失敗・欠落 0、
深度の再投影 14 件と色の変化 5 件が要確認。集計と予約の変更前後で各 API の代表 5 枚
（16、36、56、76、100 枚目）の表示 RGB は全画素一致。API 間の差は 1,152,000 画素中
40 画素で 8/255 を超えた。各画素の RGB 最大成分差は p95 が 1/255、p99 が 2/255、最大 51/255。
同一 API で `--technique forward-plus` の 5 枚と比べると、D3D12、Vulkan ともに
p95 は 1/255、p99 は 2/255、最大 33/255。8/255 超は順に 220、223 画素で、
Vulkan の最大差は 56 枚目の (312, 61) にあった。これは画面全体の経路比較で、
物理的な参照値や材質 LOD の採否を測る試験とは条件が異なる。

[被覆・材質の実機試験](../../crates/sashiko-renderer-pbr/tests/material_graph.rs)では
Vulkan、D3D12 ごとに同じ塗装と背景を 50 モジュールにクックし、両方式をカスケードと仮想影で比較する。
[端のタイルと衝突の試験](../../crates/sashiko-renderer-pbr/tests/pbr_gpu/classification.rs)では
13×9、65 グループのうち 63 個を隠し、同じタイルで集計先が重なる 2 材質の期待値を全画素で照合する。

<a id="material-lod-measurements"></a>

## 材質 LOD の画質、描画負荷とメモリ

以下の LOD の画素差は方式統合前の `sashiko-xs7n.6` の評価。RTX 3060、1920×1080、
Vulkan と D3D12 で、当時の 4 方式と 3 視点の計 24 ケースを測った。
[比較手順](../../verification/scenes/renderer/docs/viewer.md#material-lod-gallery)では
現在の 2 方式と 3 視点を選べる。計測用の旧ビューアーの SHA-256 先頭 16 桁は `96303d59916a3ddc`。
各 API に生成した 48 モジュールのうち、面の評価は 9 種で、通常・変換付きの
ピクセルシェーダーと Visibility Buffer の計算シェーダーをそれぞれ持つ。
開発時検証を有効にしたビューアー（同 `e552932bdd24b3dd`）でも
`--views transition --samples 9` の 8 ケースが通った。保存した各 3 枚の
線形 RGBA16F は対応する製品構成の結果と全画素、全成分が一致した。

### 簡略化と誤差

サンプル数は面の評価で共有後に読むテクスチャ数。誤差は線形 RGB を
`x/(1+x)` と sRGB で 0〜255 に写したときの最大成分差。クックは参照方向と
UV で 1,792 観測、葉はマスク通過分の 1,064 観測を使った。
実画面は遷移と遠景で `full` と `distant` の差がある画素だけを領域ごとに集計し、
両 API と 4 方式での p95 の最大値と全体の最大値を示す。表の値は丸めている。

| 材質 | 採否 | 元 → 候補 | クック p95 / 最大 | 実画面 p95 / 最大 |
| --- | --- | --- | --- | --- |
| 銅 | 無効 | 2 → なし | — | 変化なし |
| 剝げた塗装 | 手動 | 3 → 1 | — | 1.166 / 6.877 |
| 布 | 自動 | 2 → 1 | 0.147 / 0.163 | 0.060 / 0.229 |
| 水滴のある塗膜 | 誤差超過で棄却 | 1 → 0 | 189.705 / 205.821 | 変化なし |
| 地表 | 自動 | 4 → 3 | 0.049 / 0.118 | 0.066 / 0.099 |
| 葉 | 自動 | 3 → 2 | 0.116 / 0.132 | 0.059 / 0.121 |

手動版にクック時の誤差制限はない。近景で塗装を強制的に遠景版にすると最大 89.32 の
差がある。通常の自動選択は近景では全画素が元の材質、遠景では全画素が採用済みの
遠景版を指定した結果に一致した。遷移では 2,073,600 画素の線形 RGBA16F がそれぞれ
どちらか一方と 4 成分とも一致し、両方の版が見えた。布は遠景で UV1 の参照が消えても
56 B の頂点を読む。[頂点幅の混在試験](../../crates/sashiko-renderer-pbr/tests/material_graph.rs)でも
同じプログラムを使う 48 B と 56 B の描画を切り替えて確認した。



### 遷移中の計測

6 枚の準備後、同一プロセスで元の材質に固定、遠景版に固定、自動の順に 30 周。
時間は ms、各固定の GPU p50 と自動の GPU p50 / p95 / p99、描画準備の CPU p95 を示す。
PSO は終了時に用意したラスタライズ用と計算用の総数。使用量はプロセスの GPU
ローカル使用量で、ピークや材質だけの増分ではない。

| API | 方式 | GPU 元 / 遠景 | GPU 自動 | CPU 自動 | PSO | 使用量 B |
| --- | --- | --- | --- | --- | --- | --- |
| D3D12 | Forward+ | 0.978 / 0.968 | 1.035 / 1.048 / 1.052 | 0.044 | 46 + 0 | 158,990,336 |
| D3D12 | Visibility Buffer | 1.386 / 1.376 | 1.492 / 1.500 / 1.508 | 0.069 | 47 + 14 | 217,260,032 |
| Vulkan | Forward+ | 3.731 / 3.692 | 3.852 / 7.941 / 8.136 | 0.172 | 46 + 0 | 209,235,968 |
| Vulkan | Visibility Buffer | 4.798 / 4.797 | 4.904 / 11.158 / 11.169 | 0.251 | 47 + 14 | 232,173,568 |

旧 24 ケース計 2,160 枚で Rust と VMA ホストのヒープ操作、ネイティブ資源の生成と破棄は 0 回。
固定時の描画は Forward+ が 19 件、Visibility Buffer が 10 件、4 配置の遷移でそれぞれ
8 件、4 件増えた。被覆を共有する影の再描画は発生しなかった。
遷移では両方を描く負荷があり、特に Vulkan は同じ条件内でも時間にばらつきがある。
読み戻し付きの小さな静止シーンからゲーム全体の速度は推定できない。

### D3D12 の初回検証通知

マスクの奥にある面を 48 B と 56 B の頂点で交互に描き、局所光を加えた。
4 枚目に Forward+ で初めて 56 B と局所光が重なる。このとき開発検証版で
Rust の確保 1 回・71 B を 2 度観測した。診断履歴が 245 件から 246 件に増え、
追加された本文は INFO 559（パイプラインの作成）の 71 B。Renderer のネイティブ
オブジェクト生成は 0 回だった。[D3D12 の診断履歴](../design/implementation-policy.md#d3d12-runtime)
に本文を直接保存し、文字列への変換をスナップショット取得時に移した。
同じテストを修正後に再実行した。製品構成と開発検証付きの両方で、各 API 6 条件、
各条件 6 枚の塗装部と摩耗部の読み戻し 72 組が一致し、後半 3 枚ずつ計 36 枚で
ヒープ操作、ネイティブ資源生成と破棄は 0 件だった。判定の開始フレームは変更していない。
D3D12 の起動・終了、外部デバイス、テクスチャ共有、ウィンドウのサイズ変更と
取り消しを両構成で確認し、開発検証付きでは未完了の読み戻しも検査した。

### 谷の経路

[岩の材質を切り替える手順](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/docs/rendering.md#boulder-material)で
`0e34ee2f` の同一ビルド（実行ファイルの SHA-256 先頭 16 桁 `44d09b9134ad6d83`）を使った。
上記の経路、機材、解像度、VSync と同じ。`valley-tour`（Forward+ 自動）、
`valley-visibility`（Visibility Buffer 自動）、`valley-visibility-full`（同じ方式で元の材質に固定）
の 3 条件を各 API で 3 巡した。D3D12 はこの順で始めて巡ごとに先頭を末尾に移し、
Vulkan は各巡で逆順にした。各回 480 枚から先頭 120 枚を除き、360 枚の統計の中央値を
ms で示す。最大値は 3 回の最大。

| API | 方式 | 材質 | GPU p50 / p95 / p99 | 描画準備 p95 | 表示間隔 p95 / p99 / 最大 |
| --- | --- | --- | --- | --- | --- |
| D3D12 | Forward+ | 自動 | 11.959 / 12.358 / 12.471 | 3.379 | 17.018 / 17.400 / 18.571 |
| D3D12 | Visibility Buffer | 固定 | 10.745 / 10.921 / 10.988 | 3.653 | 16.983 / 17.285 / 18.128 |
| D3D12 | Visibility Buffer | 自動 | 10.767 / 10.943 / 11.006 | 3.672 | 17.088 / 17.658 / 30.387 |
| Vulkan | Forward+ | 自動 | 12.764 / 13.148 / 13.326 | 3.391 | 16.767 / 16.874 / 17.227 |
| Vulkan | Visibility Buffer | 固定 | 11.061 / 11.358 / 11.535 | 3.739 | 16.758 / 16.806 / 17.290 |
| Vulkan | Visibility Buffer | 自動 | 11.078 / 11.396 / 11.519 | 3.865 | 16.757 / 16.850 / 17.003 |

`profile compare` の条件差は全 12 組でプリセットとゲーム引数だけだった。
材質を自動にそろえると Visibility Buffer は Forward+ より GPU p50 が D3D12 で
1.19 ms、Vulkan で 1.69 ms 短く、CPU の描画準備 p95 はそれぞれ 0.29 ms、0.47 ms 長かった。
GPU ローカル使用量も増えるため、既定の描画方式は Forward+ を維持する。

岩のクックは 1,792 観測、p95 1.534、最大 5.59 で、サンプル数を 2 から 1 に減らせた。
カメラと影の可視判定前の描画は固定が平均 215.96 件、自動は近景 214.52 件と遠景 2.39 件。
大きな稜線の多くは投影サイズの条件を満たさず、遷移区間では両方を描く。
Visibility Buffer のまま材質を固定から自動へ切り替えると、両 API とも GPU p50 が
約 0.02 ms 増え、この経路での短縮は確認できなかった。

| API | 方式 | 終了時キャッシュ B | プロセスの GPU ローカル使用量 B |
| --- | --- | --- | --- |
| D3D12 | Forward+ | 558,834,936 | 1,362,731,008 |
| D3D12 | Visibility Buffer | 646,209,412 | 1,556,463,616 |
| Vulkan | Forward+ | 550,540,536 | 2,187,096,064 |
| Vulkan | Visibility Buffer | 637,915,012 | 3,127,013,376 |

全 6,480 枚で Rust と VMA host のヒープ操作、Renderer のネイティブ資源生成・破棄は
0 回。再利用のためのリセットは含まない。Visibility Buffer では両方の材質を準備し、
固定と自動で上表の容量は同じだった。

表示間隔が 25 ms を超えたのは 1 回。D3D12 の Visibility Buffer 自動、2 巡目の
131 枚目を `profile slow` と `profile frame` で調べた。130〜132 枚目の表示間隔は
17.259 / 30.387 / 5.419 ms、提示 API 呼び出しは 5.649 / 19.052 / 0.194 ms。
同じ 3 枚の GPU は 10.983 / 11.049 / 10.991 ms、岩の遠景描画はすべて 3 件。
記録では提示に時間がかかった理由までは特定できない。

### 谷の画素と再投影

[QA の比較](../guides/visual-qa.md)は 640×360。`qa quick` を
`--technique visibility-buffer` と `--material-lod auto` または `full` で実行。
両 API とも各 100 枚で失敗・欠測は 0。全 4 回で同じフレームと地形に
深度の再投影 14 件、色の変化 5 件の要確認が出た。

自動の記録を `qa replay` の `--from 1 --frames 100 --limit-mib 6144` で再生した。
そのままの場合と `--material-lod full` に変更した場合を、同一実行ファイル、データ、
シェーダー、操作列で `qa compare` に渡し、`comparison.json` の全 100 件を確認した。
各 API 23,040,000 画素。深度、モーション、4 段の影マップとゲームの状態は一致。
色や日照の変化は時間履歴にも残った。各欄は差があった画素の延べ数。

| API | 一時 ID | 配置表から解決した物体 | 日照面 | シーン色 | 表示色 | 表示 RGB の最大成分差 |
| --- | --- | --- | --- | --- | --- | --- |
| D3D12 | 3,953,399 | 0 | 77 | 36,358 | 7,399 | 3/255 |
| Vulkan | 3,953,398 | 0 | 77 | 36,391 | 7,437 | 3/255 |

描画追加で一時 ID と配置表の対応は変わる。表示の最大差は両 API とも 13 枚目の
(505, 110)。両モードで要確認になったフレーム、理由、代表画素の物体は一致した。

- 色の 5 件は 18〜22 枚目。`inspect --frame 20 --around 2 --crop 150,267,332,50` を
  `--view color` と `--view scene` で見比べると、背景の地面と影が動く上に字幕が固定されている。
  5 件とも再投影時の最大差は白い文字 (262 または 265, 288) と暗い背景の組だった。
- 深度の 14 件は自動選択時の同一物体への再投影で、距離差が
  `max(0.01, 予測深度 × 0.01)` を超えた画素が D3D12 132,335、Vulkan 132,337。
  うち地形は 109,962 と 109,969。参考に、前フレームの投影点を囲む 4 画素がすべて
  同じ物体で有効な場合に限り、最近傍の代わりに線形深度を双線形補間すると、
  90,243 と 90,241 画素は同じ許容内に入る。画素の丸めが影響している。

比較のために QA の判定を変えていない。残る深度差も含め、19 件は要確認のままとする。

## ビューパイプラインの差し替え

`sashiko-jw0`。RTX 3060 の Vulkan と D3D12 で、同一 Runtime に準備した標準描画と外部実装の
Toon 描画が、同じメッシュ・材質・カメラから異なる中心画素を出力した。両実装を同じアプリループで
2 カメラ、材質とメッシュの更新、出力のリサイズまで実行した。準備済みの通常フレームで計測した
CPU 確保・再確保・解放と Renderer による native 資源生成・破棄は各 0 件だった。

未投入フレームの破棄と投入拒否では履歴が進まないこと、投入が受理された後に 2 ビュー目の確定が
失敗しても同じ投入の残りを再試行でき、1 ビュー目を二重に確定しないことを確認した。
Bistro の小規模 fixture は `sashiko-bzs` の記録と比較し、2 API × 2 検証構成 × 6 ケースで
236 キャプチャのバイト列と準備済み資源量が一致した。

## ビュー API と常駐アセット

`sashiko-povk`。Vulkan の小規模な描画試験で、カスタム材質と合成材質の混在、
切り抜き、矩形光の影の再利用、アトラスを使ったままのサイズ変更、常駐材質の更新を確認した。
`sashiko-bzs` の既存の常駐試験では以下も確認している。
100 種の PBR 材質をまとめて準備し、静止時には転送投入がなく、1 件の変更がバッファ 1 個・アップロード
1 パスの容量で収まった。二つのカメラで同じ三角形を描いたサンプルの有色画素数は 722 と 200 だった。
別のサンプルでは 64×64 から 32×32 に変更し、メッシュを縮小して材質を更新した結果、
両 API で有色画素数が 722 から 98 に変わり、中心画素も赤から緑に変わった。

変更前の `dac9e3b` と比較し、Bistro の小規模 fixture は 2 API × 2 検証構成 × 6 ケースで
236 キャプチャのバイト列と準備済み資源量が一致した。通常フレームの観測対象の CPU 確保・再確保・解放と
native 資源生成・破棄は 0 件。全 Bistro 素材を使った速度比較は行っていない。

<a id="character-rendering-lab"></a>

## FaceWorks の肌と眼球

`sashiko-h0nu.7.1` から `sashiko-h0nu.7.7`。Windows x64、GeForce RTX 3060、1920×1080、1×、固定露出。
[取得・撮影と再計測](../../verification/scenes/renderer/docs/faceworks.md#character-rendering-lab)・[材質の設計と適用範囲](../design/asset-pipeline.md#character-materials)・[実機テスト](../../crates/sashiko-renderer-pbr/tests/pbr_gpu/character.rs)

### 同じ照明と構図での比較

NVIDIA FaceWorks `1624b67e` の D3D11 サンプルをローカルで撮影用に変更した。散乱と深部散乱を有効にし、メートルとセンチメートルを変換してカメラ、太陽、一定の環境光と表示変換をそろえた。参照版を再ビルドして撮り直した HDR、PNG 各48枚と条件表の SHA-256 はすべて一致した。モデルや画像は個別に取得・生成する。

Digital Ira 28 枚、Lee Perry-Smith 20 枚。正面、斜め、横顔、耳と会話距離、Ira では眼球の正面と斜めも使い、各構図で主光、側光、逆光、環境光のみを比較した。下表は Sashiko の Vulkan Forward と D3D11 の差。前景はどちらか一方でも背景の灰色から外れた画素。各画像の誤差を線形 RGB と輝度 Y で求め、SSIM は共通の表示変換後の輝度から求めた。いずれも画像ごとの値の単純平均。[集計コードと部位ごとの評価範囲](../../verification/scenes/renderer/pipeline/faceworks/evaluate.py)

| 方式 | 全画面 RGB MAE | 全画面 SSIM | 前景 RGB MAE | 前景 RGB RMSE | 前景 Y MAE | 前景 SSIM |
|---|---:|---:|---:|---:|---:|---:|
| 標準 PBR | 0.01145 | 0.92940 | 0.02348 | 0.05463 | 0.02355 | 0.83425 |
| 基本 | 0.01068 | 0.95146 | 0.02177 | 0.04691 | 0.02184 | 0.88319 |
| 拡張 | 0.01088 | 0.95018 | 0.02201 | 0.04726 | 0.02209 | 0.88154 |

- 基本方式で頬、額、鼻、耳の平均 SSIM が改善した。両モデルの正面と耳接写の耳領域 16 件で 0.86190 から 0.89876 になった。Ira の眼球正面の主光では、角膜の明点のピーク輝度は参照 52.522 に対して標準 PBR 12.004、基本 52.306、拡張 52.275。最も明るい連結領域の輝度重心の誤差は順に 1.302、0.218、0.219 px。
- 参照との一致を調べるときは基本方式を使う。拡張方式は屈折による虹彩の移動と静止したまぶたによる遮蔽を追加する。主光での虹彩 SSIM は基本から拡張への切り替えで正面 0.964 → 0.896、斜め 0.958 → 0.597。参照には同じ視差がなく、SSIM だけでは屈折の正確さを判定できない。目の接写にはまぶたの輪郭や影の差も残る。
- 眉とまつ毛は半透明を既定にした。マスク使用時の前景 SSIM は標準 PBR、基本、拡張の順で 0.83221、0.88122、0.87953。細い毛の縁に差が出る。目の検証は Ira に限定した。
- 実装後の描画キュー、変換、撮影モード、転送予約の整理前後で、同じ半透明設定の 48×3 枚すべての HDR と PNG がバイト単位で一致した。地形の材質変更を統合して撮り直した結果も一致した。さらに `b24fa17a` で撮影側を共通の `PerspectiveView`、`sashiko::math` と `render_transform` に変更した後も、拡張の 48 枚の HDR に差はなかった。

### 描画方式と実機検証

以下の人物比較は方式統合前に行った。現在は両方式とも、人物は不透明面と深度を共有してラスタライズする。

点光源を加えた正面の 6 構成では、開発時検証の有効・無効で HDR が一致した。Vulkan のコア・同期検証と D3D12 のデバッグレイヤー・GPU ベース検証で終了時も含め警告・エラーは 0 件。影なし・まつ毛マスクの斜め眼球接写でも 6 構成を撮影できた。合成シーンでは、左右反転した目の描画、瞳孔の変化、局所光、肌・目と前後の半透明の色と深度を両検証構成で確認した。標準 PBR と独自材質の混在、常駐材質の更新も検証無効のリリースで再確認した。

Vulkan Forward+ と D3D12 Deferred で、操作画面から注視点、瞳孔、カメラ、効果を変更して保存した。撮影設定を再生した PNG、RGBA16F、JSON はそれぞれ保存時と一致した。さらに肌だけ、白目だけ散乱を無効にして各画素の線形 RGB 変化を比較した。眼球の正面・斜めの主光と側光、顔の正面主光の 5 条件で、両方の操作に反応した画素は 0。白目の評価範囲は、まぶたが混ざらないように正面 75×70、斜め 64×77 画素に限定した。

CI は合成データの変換・比較と撮影ツールの CPU テストを実行する。FaceWorks のアセットや実機は CI に要求しない。

### 処理時間と定常フレームのメモリ

以下の表は `64ea7850` の[計測コード](../../verification/scenes/renderer/src/bin/character-rendering-lab/benchmark.rs)と[集計](../../verification/scenes/renderer/pipeline/faceworks/performance.py)を使用。リリース、開発時検証なし、`memory-profiling` あり。フレームを最大 2 個並行して実行した。ドライバーの報告値は Vulkan `2559967232`、D3D12 `9007199255790656`。カスケード影、一定の環境光と動く太陽を使い、カメラ・視線・瞳孔も動かした。局所光なし。Forward+ のタイル内の光源数が増えた場合の負荷は測っていない。同じ GPU 上でアセット変換が並行していた再計測はこの表に含めていない。

API と描画方式の組ごとに 15 条件を 3 周し、各回 120 フレームの慣らしの後に 600 フレームを測定した。各行の値は各条件 1,800 フレームをまとめた分位点で、単位は ms。GPU はタイムスタンプで測定した。接写は顔全体が画面に収まる距離で、眼球単体の拡大ではない。会話距離と 3 人の列は拡張の中央値。

| API・方式 | 接写 PBR p50 | 基本 p50 | 拡張 p50 / p95 / p99 / 最大 | 拡張 − PBR p50 | 会話距離 | 3 人 |
|---|---:|---:|---:|---:|---:|---:|
| Vulkan Forward+ | 0.526 | 0.715 | 0.717 / 1.048 / 1.306 / 1.525 | +0.191 | 0.365 | 0.906 |
| D3D12 Forward+ | 0.553 | 0.738 | 0.739 / 1.084 / 1.342 / 1.831 | +0.186 | 0.391 | 0.943 |

接写の拡張方式から 1 効果ずつ外すと、肌の散乱とその影フィルターを外した場合の GPU 中央値は 0.153～0.177 ms、深部散乱を外した場合は 0.031～0.037 ms 減少した。白目の散乱、第 2 鏡面ローブ、屈折、まぶたの遮蔽は個別に切っても差の絶対値は各 0.005 ms 未満で、繰り返しのばらつきと同程度。この条件では小さな差から優劣を決めない。

接写の拡張方式の CPU は入力更新から送信までとランタイムの完了処理を合計した。開始間隔は直前のフレーム開始からの時間で、空き待ちを含む。実時間は最後の完了待ちまでをフレーム数で割った。画面表示、キャプチャの読み戻し、ファイルへの保存や操作画面の時間は含まない。

| API・方式 | CPU p50 / p95 / p99 / 最大 | 開始間隔 p50 / p95 / p99 / 最大 | 実時間平均 |
|---|---:|---:|---:|
| Vulkan Forward+ | 0.178 / 0.445 / 0.592 / 3.317 | 0.723 / 1.064 / 1.306 / 3.362 | 0.764 |
| D3D12 Forward+ | 0.218 / 0.629 / 0.757 / 1.572 | 0.758 / 1.139 / 1.363 / 1.841 | 0.803 |

- 6 構成の計 162,000 フレームで、Rust の確保・ゼロ初期化付き確保・再確保・解放、VMA ホストの確保・再確保・解放、Renderer が発行するネイティブオブジェクト・資源・メモリ・記述子の生成と解放はすべて 0。カウンターのオーバーフローなし。プールのリセットと再利用を含む。計測対象外のドライバー内部やウィンドウ表示を含めた保証には使わない。
- 接写の拡張方式は Forward+ で 8 パス、13～16 描画、Graph 内への転送 6,608 バイト。3 人でも転送量は同じで、描画数は 33～35 だった。
- 実装時の `d72fa22a` 相当と整理後の `f9813f58` で、半透明の眉・まつ毛を使った同一条件の Forward 接写を比較した。拡張の GPU 中央値は Vulkan 0.716 → 0.717 ms、D3D12 0.739 → 0.733 ms。地形の変更を取り込む前の標準 PBR は Vulkan 0.510 → 0.510 ms、D3D12 0.539 → 0.538 ms。表の統合後の PBR にはこの比較から約 0.013 ms の差がある。実行順や共通シェーダーも異なるため、微小な差を整理の効果とはみなさない。
- 準備時の直列転送で最大のミップ列の領域を再利用した。両 API の転送用予約量は 512.22 → 170.69 MiB、登録済み資源の論理サイズは 321.78 MiB のまま。Forward の Vulkan はホスト領域を含む VMA 合計が 1,460.89 → 779.61 MiB、プロセスのローカルメモリ使用量は 482.17 MiB のまま。D3D12 は既定ヒープへのコミットが 442.56 → 445.94 MiB、ローカル使用量が 459.71 → 461.94 MiB だった。削減できたのは主に転送用の予約領域である。

## メッシュの寿命と標準 PBR の公開 API

`sashiko-lfs`。メッシュ更新後も、取得済みスナップショットは取得時のメッシュ版、Unlit の色と変換を保持する。
頂点ストライドの異なる版に更新した場合、新しい Unlit 入力は取得時に拒否される。
PBR はモデル空間の単体描画、ビューに応じた影の選択、HDR から SDR までの一括・分割出力を検証した。
ワークスペースの CPU テスト、4 通りの feature 構成の Clippy、非公開項目を含む rustdoc が通過した。

RTX 3060 の Vulkan と D3D12 で、製品相当構成と開発検証有効構成の各々で Pipeline の実機テスト 22 件と Bistro の 11 件が通過した。
両構成のフレームメモリ検査で通常フレームの割り当て・再割り当て・解放とネイティブ資源の生成・破棄は 0 件。
<a id="yaml-pipeline-verification"></a>

## YAMLによるRaster／Computeの合成

`sashiko-eek`。Windowsの同一RTX 3060（610.88）で、`yaml_pipeline`がYAMLと選択APIのシェーダーを実ファイルから読み込んだ。
同じアプリとRuntimeで、深度プリパスと本描画で不透明リストを共有する構成、Compute反転から全画面Rasterへつなぐ構成、
同じCompute接続でシェーダーを赤青交換に替えた構成を順に準備した。各構成は外部から渡した9×7の出力画像を使い、
opaqueの候補数を0／1／2件に変え、別queueの候補を除外した。Vulkan／D3D12の全出力画素を参照値と照合した。

`--release`の製品構成と厳格構成（`development-validation`）にそれぞれ`memory-profiling`を追加し、
各API・構成のwarm-up後に通常フレームを24回、合計288回計測した。YAMLの解析とWorkingSetの変更は計測外。
Graph構築・compile、GPU投入と退役、readbackの受取と返却を含む区間で、Rustの確保・ゼロ初期化確保・再確保・解放、
VMA host callbackの確保・再確保・解放、Renderer発行のnative資源・メモリ作成／破棄とdescriptorの確保／解放は0件だった。
既存領域のpool resetは各計測で48回観測した。厳格構成ではVulkan Core／SyncValとD3D12 Debug Layer／GBVが有効で、
終了処理までwarningとerrorは0件だった。表示・複数同時frame・再構成時間はこの計測の対象外。

<a id="runtime-shader-verification"></a>

## 実行時に読み込んだRaster・Compute

`sashiko-6yv`。Windowsの同一RTX 3060（610.88）で、Vulkan／D3D12を含む最適化済みの製品構成と
厳格構成で実GPU回帰を各9件実行した。GPU試験は対象APIのSPIR-VまたはDXILだけを実ファイルから読み込んだ。
外部Rasterと埋め込みindexed描画を同じ区間に混ぜた全画素を照合した。Computeは同じABIで出力の異なる2版を
識別し、反転・色チャンネル交換の全画素を両APIで確認した。呼出元のロード時メタデータとProgramを解放した後も
準備済みの版が実行できた。対象形式が欠けたWorkingSetの置換失敗後は旧版を実行でき、置換成功後は旧版のGraphを拒否した。
Vulkan Core／SyncVal、D3D12 Debug Layer／GBVのwarningとerrorは0件だった。

CPU試験で形式・ステージ・境界が不正なバイナリの拒否と別版へのRaster binding再利用拒否を確認した。
従来のComputeと独自Rasterの`frame_memory`は両API・両構成の8 runで、通常フレームに観測されたRust heap
確保・再確保・解放、VMA host callbackの確保／解放、Rendererのnative作成・破棄がいずれも0だった。
この計測は共通の実行経路を通る埋め込みshader fixtureによる。外部アセットのロード・構成変更の費用と
外部アセット版での独立したフレーム計測は対象外とした。取込時の検査範囲と寿命は
[実装方針](../design/implementation-policy.md#external-shader-assets)を参照する。

<a id="camera-post"></a>

## ポスト処理の画質と負荷

現在の[単独実行手順](../development/renderer-examples.md#effects-scenes)では `effects-scenes` の `post` を使う。分離前後に同じ共通シェーダーを使い、Vulkan と D3D12 で通常・`--sky`・`--off` を撮影した。各 API 内で 3 枚とも PNG が一致し、開発検証を有効にした実機テストでも半精度画素の検査を通過した。

`sashiko-hqs8`。Windows、RTX 3060、1920×1080、release。比較元は `ecd99b7f`。変更後は「残響の谷」の標準設定。昼間の歩行中は時間的 AA、動体速度、大気・雲、VFX、GTAO、ブルーム、色調、自動露出、シャープニングを使用する。[表示設定と検証シーン](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/docs/rendering.md#camera-post)・[描画順](../design/vulkan.md#camera-post)

`capture,editor` で `--tour --stride 2 --frames 360 --mute --gpu-profile`。各 API で新旧を 3 回ずつ実行し、2 回目は順序を反転。毎回先頭 120 枚を除いた計 720 枚ずつの描画 Graph の GPU 時間を集計した。全走行で 720 tick、地形公開 12 回、同じ終点。開発検証、キャプチャー、提示待ちは計測に含まない。

| API | 変更前 中央値 / p95 / p99（ms） | 標準 中央値 / p95 / p99（ms） | 中央値の差（ms） |
|---|---:|---:|---:|
| D3D12 | 4.376 / 4.854 / 5.060 | 4.853 / 5.304 / 5.381 | +0.477 |
| Vulkan | 4.312 / 4.688 / 4.854 | 4.842 / 5.297 / 5.391 | +0.529 |

この経路では両 API とも標準設定の追加中央値 2 ms 以内。ラスタードローの中央値は 585 から 817 に増えた。移動する草木や人物の速度描画も含む。ゲーム中の全場面、高品質設定、他の GPU や CPU の予算を保証する値ではない。

- 実機で開発検証の有効・無効を切り替え、`camera_exposure` と `renderer-scenes` の `post` を実行した。両 API の Forward+ で、黒と白の板を同時に動かしたときの境界、カメラカットと世代交代によるブラーの解除、HUD 画素、露出の応答を確認した。641×359 のチャートでは効果を省いたときの入力一致、全画素の有限性、太陽の方向の赤成分が遮蔽時 0.101、非遮蔽時 1.000 になることを確認した。開発検証の警告・エラーは 0。大気と時間的合成の実機テストも実行した。
- ゲームでは各 API とも `--tour --stride 16 --small` が 971 フレーム、15,460 tick で帰還し、地形公開 41 回、配信エラー 0。低・高画質の 2 回のリサイズ、追加パスなしの起動、高画質での 1080p 撮影、検証有効の短い走行、エディター同梱 ZIP の内容とゲームの両 API 起動も確認した。
- `post-scene,d3d12,memory-profiling` のチャートは 16 枚予熱後 240 枚。事前に作ったデータのアップロード、Graph 記録・コンパイル、投入、完了、読み戻し、結果の返却まで含む。両 API とも Rust 確保・ゼロ初期化確保・再確保・解放、VMA ホスト操作、計測対象のネイティブ生成・破棄・メモリ操作・記述子確保と解放は各 0、リセットは各 480 回。表示を含まない。検証チャート全体の D3D12 キャッシュ論理量は 35,442,844 バイト、Vulkan の VMA 確保量は 58,877,376 バイト。別の指標なので API 間の差を VRAM 節約量として扱わない。
- `--small --frames 360 --post-quality high --mute` のタイトル画面は 120 枚目から終了時までのプロセス全体で、Rust の 4 区分が D3D12 で 0 / 0 / 0 / 12 回、Vulkan で 855 / 3 / 40 / 614 回だった。両者ともネイティブ生成・破棄は 0。この計測は素材配信、画面提示と終了処理を分離しておらず、ゲーム全体の定常時ゼロ確保は未確認。
- SPIR-V、DXIL と ABI のマニフェスト、WGSL 190 モジュールを検証した。WebGPU 実機、個別の Compute スキンの速度、全素材に対する SSR の交点精度、長時間の残像評価、F6・F7 の手動操作は未確認。

<a id="game-vfx"></a>

## GPU VFX の画質・容量・負荷

`sashiko-m4n1`。Windows、RTX 3060、ドライバー 610.88、1920×1080、release。[サンプルと再現手順](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/docs/rendering.md#game-vfx)・[描画設計](../design/vulkan.md#game-vfx)

「残響の谷」の `capture,editor` で `--tour --stride 2 --frames 360 --mute --gpu-profile` を使用した。時間的 AA と体積雲を有効にし、`--no-vfx` の有無を各 3 回比較した。2 組目は起動順を逆にした。各回の先頭 120 枚を除く計 720 枚ずつの描画 Graph の GPU 時間で、提示待ちと画面保存は含まない。開発検証は無効。全実行で 720 tick、地形公開 12 回、同じプレイヤー位置になった。

| API | 無効時 中央値 / p95（ms） | 有効時 中央値 / p95（ms） | 各ペアの中央値の差（ms） |
|---|---:|---:|---:|
| D3D12 | 4.379 / 4.854 | 4.406 / 4.884 | −0.004 ～ +0.064 |
| Vulkan | 4.302 / 4.681 | 4.217 / 4.666 | −0.112 ～ +0.025 |

両方で目標の増分 1 ms 以内。Vulkan の負の差は実行間の変動を含み、VFX による高速化とは解釈しない。足跡が視点の後方に残ると全画面投影が繰り返され、初回比較で D3D12 が +1.032 ms、Vulkan が +0.658 ms だった。描画パスの集約だけでは D3D12 が +1.049 ms。投影範囲全体が眼の後方にある場合の除外を加えた。回帰試験では前方、後方、視野外に投影した 3 個のうち、間接描画に残るのが前方の 1 個だけであることを GPU カウンターで検査する。

### 独立した検証シーン

[現在の実行方法](../development/renderer-examples.md#effects-scenes)で `effects-scenes` への分離前後を比較した。Windows の Vulkan と D3D12 で各 10,000 粒子、正射影と `--screen` の 4 枚をそれぞれ比較したところ、通常ビルドで 1920×1080 のうち 29～35 画素に最大 1 階調の差があった。同じバイナリの反復でも 14～42 画素に最大 1 階調の差があった。開発検証を有効にした実行では分離前の通常ビルドとの差は最大 138 画素、最大 1 階調。いずれも粒子の欠落は 0。以下は分離前の負荷測定。

`renderer-scenes` の `vfx`、開発検証なし、`memory-profiling` 有効、保存なし。正射影は粒子群に加えて壁面デカールとリボンを描く。画面座標は粒子群とリボンを描く。生成要求数には視野外へ動く粒子も含む。計測用に 1 画素の読み戻しと完了待ちを行い、各 Graph の GPU タイムスタンプから先頭 120 枚を除く 240 枚を集計した。

| 発生数 | D3D12 中央値 / p95（ms） | Vulkan 中央値 / p95（ms） | D3D12 キャッシュ論理量（B） | Vulkan VMA 割り当て量（B） |
|---|---:|---:|---:|---:|
| 10,000 | 0.226 / 0.232 | 0.191 / 0.195 | 26,442,424 | 36,490,496 |
| 50,000 | 0.672 / 0.734 | 0.602 / 0.652 | 31,611,064 | 41,659,136 |
| 100,000 | 1.228 / 1.953 | 1.136 / 2.055 | 37,813,432 | 47,861,504 |
| 画面座標 10,000 | 0.167 / 0.175 | 0.116 / 0.119 | 18,148,024 | 27,643,136 |

すべての行で容量超過による取りこぼしは 0。メモリ列はターゲットを含む Runtime 全体の異なる指標で、API 間の直接比較には使えない。計測区間で Rust の確保・ゼロ初期化割り当て・再確保・解放は各 0、観測されたネイティブの生成・破棄、メモリ確保・解放、記述子の確保・解放も各 0。プールのリセットは D3D12 が 480 回、Vulkan が 720 回。ウィンドウ提示、ゲーム全体、ドライバー内部のメモリ動作はこの検査の対象外。

### 動作と検証範囲

- [実機画素テスト](../../crates/sashiko-renderer-pbr/src/vfx/gpu.rs)を Vulkan・D3D12 の release で開発検証あり・なしの両方で実行した。遮蔽、ソフト交差、投影奥行き、軌跡、加算合成、連番、寿命、画面座標とクリップが成功。開発検証付きの実画面は D3D12 の時間的 AA、Vulkan の FXAA で各 245 枚。1280×720 → 960×540 → 1280×720 を往復し、終了まで警告・エラー 0 件。
- オフラインでエディター同梱 ZIP を作り、全ファイルのハッシュと VFX 素材、両 API のシェーダーを照合した。展開した通常版で D3D12 は記録入力 15,460 tick、Vulkan は東回り 15,099 tick を完走。どちらも紋章 3 個、封印 3 個、遺物を持って帰還した。
- WGSL は 107 モジュールの生成とインターフェース検証まで。ブラウザーの実画面、別 GPU での負荷、密に交差する煙の厳密な描画順は未検証。

<a id="camera-display"></a>

## ゲーム表示の自動露出と AgX

方式統合前の測定。Vulkan・D3D12 の Forward・Deferred で標準材質の PreExposure を検証した。262,144 cd/m² の発光面を −20 EV で撮影した中央画素は、0.25 cd/m² を 0 EV で撮影した結果と 8 bit 値で 1 以内だった。`scene-viewer` では Vulkan Forward と D3D12 Deferred で 64×64 の線形 RGBA16F を取得した。[カメラの設定と測光](../development/renderer-examples.md#camera-display)

Namaqualand の視点 A（1920×1080）では自動露出が +2.4297 EV、線形倍率が 5.3878 になった。保存したレシピを Vulkan の固定露出で読み直すと Neutral の全画素が一致した。同じ倍率で比べると AgX は明るい空と岩肌のコントラストが異なる。

Vulkan と D3D12 の実機テストは一様な発光面を使い、18% グレー、明暗両方向の速度、固定と解除、補正、カメラカット、暗転の履歴保持、上下限、HUD の色を確認した。Chrome WebGPU（NVIDIA Ampere）では同じ WGSL の測光・順応・表示パスを実行した。7 色×7 段の HDR 入力に対する AgX の出力を Blender 4.5 設定の OpenColorIO 2.4.2 と照合し、8-bit sRGB の最大誤差は 0.086 階調だった。

30 秒の歩行を 30 fps で記録した。900 時刻の自動露出は Vulkan Forward で −1.17〜+2.89 EV、同じ時刻の D3D12 との差は最大 0.008 EV。岩の前で空を見上げ、足元へ戻す別経路では、1 フレームの変化は −0.1001〜+0.0334 EV の範囲内だった。画面端の小さな発光体を 18% グレーに重ねるテストでも露出を保持し、+1 EV を指定した中央画素は予測どおり sRGB 153（±1）になった。[歩行経路から露出レポートを生成する手順](../../verification/scenes/renderer/docs/namaqualand.md#display-route)

RTX 3060（610.88）で、Neutral と撮影経路を共通にして測光の有無だけを切り替えた。表は歩行経路の 90 姿勢（3 Hz）、先頭 5 サンプルを除いた Graph 全体の GPU 時間（中央値 / p95、ms）。両条件とも画面コピーを含み、露出値の読み戻しは無効。各条件 1 周のため、中央値の小差には周回間のばらつきが含まれる。

| API / 描画 | 固定 EV・Neutral | 自動露出・Neutral |
|---|---:|---:|
| Vulkan Forward | 16.38 / 37.92 | 16.01 / 37.93 |
| Vulkan Deferred | 11.42 / 34.84 | 11.65 / 34.67 |
| D3D12 Forward | 18.91 / 50.36 | 18.79 / 51.37 |
| D3D12 Deferred | 15.65 / 49.04 | 15.80 / 49.09 |
