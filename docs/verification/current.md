# 現行実装の検証状況

<a id="startup"></a>

## Windows 起動中の応答

[起動ホスト](../design/game-engine.md#startup)の検証（`sashiko-h6pd`）。Windows の実機で
`ec120aef` と変更後を同じ Terrain Lab の渓谷、D3D12、1280 × 720、`--mute` で各 1 回比較した。
`cargo build --locked --release -p terrain-lab --features native` で作った実行ファイルに
`--assets` で同じクック済み素材、`--workspace` で毎回空の作業先を渡した。

| 起動から 16 秒間の観測 | 変更前 | 変更後 |
|---|---:|---:|
| ウィンドウ検出まで | 2.960 秒 | 0.503 秒 |
| 100 ms 以内に応答しなかった回数 / 問い合わせ数 | 55 / 238 | 0 / 428 |
| 14〜16 秒時点の平均プライベートメモリ | 4081 MiB | 4005 MiB |

表示されたプロセスのメインウィンドウに `SendMessageTimeoutW` で `WM_NULL` を送り、毎回 35 ms 待った。
変更後の最長応答時間は 22.53 ms。同じ親ハンドルのまま、起動用の子だけが消えた。
`SASHIKO_STARTUP_TRACE=1` で起動処理開始から初回提示まで 5.900 秒、切り替えまで 5.906 秒、
再描画間隔の最大は 21.80 ms。キャッシュ状態は固定しておらず、読み込み時間やメモリの短縮率は評価していない。

自動計測が演出を通らないことも確認した。同じ地形と幅で
`--frames 361 --profile-warmup 60 --frame-intervals <出力> --cpu-times <出力>` を変更後、前、前、後の順に実行した。
先頭 60 枚を除く提示間隔の中央値は変更前 16.68 / 16.71 ms、変更後 16.72 / 16.72 ms、
95 パーセンタイルは変更前 23.32 / 28.53 ms、変更後 25.41 / 25.89 ms。
これは自動計測経路の結果であり、対話中の入力遅延は測っていない。

Vulkan での Space によるスキップ、消音、ロゴ省略、最小化と復元、読み込み中の終了、
欠損素材のエラー表示を個別に確認した。通常の音声付き起動では音声出力を 0.085 秒で接続し、
初回提示は 2.801 秒、切り替えは 2.905 秒だった。里山の渓流、地形エディター、Terrain Walk、
雨を曳く鹿でも初回提示と終了まで応答のタイムアウトはなかった。

`cargo test --release --locked -p sashiko --no-default-features --features intro --test intro`
で、準備後に 60 分の 1 秒刻みで終端まで描いたときのヒープ操作は 0 件。
動画は 1920 × 1080、60 fps の全 168 枚の提示時刻と音声 48 kHz、134400 サンプル分の長さを復号して確認した。

## 雨を曳く鹿の通しプレイ

渓流と橋の更新後（`a8145c2cc527`）の[通し検査](world.md#同じ地形でのゲーム進行)でも、結末と集落への帰還までの更新回数は変わらなかった。
以下は橋を更新する前の `sashiko-ietd`（基準 `fdfa3390`）の記録。
Windows x64 で[ゲームの手順](../../examples/rainbound-hart/README.md#ソースから起動する)に従い、
[里山の谷](world.md#satoyama-valley)を生成した。地形の版は `14b59c3b7c9e5437883f269e9f45ababb152b7f9e27fe09d34c03ef5a21a63a1`。
同じ取得済み素材からオフラインで再生成した場合も一致した。

- **進行**　`--check` は固定 60 Hz で、通常の移動・注目・攻撃・回避を入力する。弓の練習、山犬二頭、泥人形、木橋、落武者、
  神鹿の追跡、角の三本を順に通過。矢 11 本、太刀 1 回、回避 5 回で 7,799 回目に浄化し、8,159 回目で自動デモの結末、
  11,240 回目に出発地点から 1.5 m 以内へ帰還した。初見での所要時間は未測定。
- **操作**　`cargo test --locked --release -p rainbound-hart --features native,development-validation` の 21 件が成功。
  平面の試験場ではキーの押下・解放から結末まで進めた。別のテストでは各区間で一度ずつやり直し、神鹿の角を一本祓った後も
  直前の戦闘に戻されずに浄化をやり直せた。音声はオフラインで効果音の合成と再生枠の回収を確認。実際の聞こえ方は未評価。
- **固定更新**　`cargo run --release --locked -p rainbound-hart --features memory-profiling -- --assets $assets --check`
  で入力の選択から各更新が戻るまでを合算した。11,240 回の Rust ヒープ確保、ゼロ初期化確保、再確保、解放はいずれも 0 回。
  起動と素材の読み込み、結果出力、描画、音声はこの集計に含めない。プロセス全体の計数器を使うため、単独で実行した。
  素材を指定しない平面の試験でも 11,138 回すべてで 4 項目が 0 回。固定更新の計測に描画用シェーダーは不要で、
  生成済みシェーダーを外した状態で `python -B ci/feature_checks.py clippy vulkan,d3d12,presentation,memory-profiling` を確認した。
- **実機**　RTX 3060、1,280 × 720、D3D12 と Vulkan で、配布版の `--mute --shots <新規出力先>` を実行した。
  各 1,565 画面の描画で 8,159 回更新し、20 場面を保存。太刀、木橋、神鹿を追う雨、角に重なる照準、
  浄化後の空と草原を確認した。両方とも雨量は 36 mm/h に達し、結末での雨粒の接触は 3,375 回だった。
- **画像差**　ウィンドウのイベント処理を変更した前後で、各 API 内の同じ更新番号を照合した。
  `cargo sashiko qa diff <前> <後> <新規出力先> --channel-tolerance 2 --changed-fraction 0.001`
  の探索的な比較で 40 組中 29 組が許容差を超えた。同じバイナリを再実行しても 32 組で超過。
  どちらも各場面の画素ごとの最大チャンネル差の p99.9 は最大 6 階調。前後で最大だった差は木橋を渡る場面の
  右手の草（Vulkan、3,975 回目、座標 1020, 414）で 102 階調。同じ入力でも画素単位の一致は保証しない。
  この比較は家紋の台詞を調整する前に行った。調整後は 3,975 回目に橋で父を思い出し、5,208 回目に正面の落武者の
  家紋に気づく場面を両 API で確認。台詞と撮影時刻を変更した 2 場面を除く各 18 場面でも p99.9 は最大 6 階調だった。
- **通し描画のメモリ**　D3D12 の `cargo run --release --locked -p rainbound-hart --features native,memory-profiling -- --assets $assets --demo --mute` で、最初の 32 画面の回収後から
  8,159 画面目の回収までを集計。イベント処理を含む Rust ヒープの 4 項目と描画オブジェクト、資源、メモリ、記述子の
  作成・確保と破棄・解放はすべて 0 回、再利用のリセットは 39,310 回。起動・終了、撮影、音声、ドライバー内部は対象外。
- **配布**　`cargo sashiko --project examples/rainbound-hart package --assets $assets --output "$taskRun/hart-windows"`
  の一覧にある 1,075 ファイル（約 1.17 GB）の SHA-256 を照合した。`rainbound-hart.exe --check` は素材のパスを指定せず、
  同梱した地形だけで帰還まで再現できた。

旧作「残響の谷」の記録と再現手順は[削除前の版](https://github.com/tsukushibito/sashiko/tree/28a04fb332e61629d6064ec216fc5344fd957517)を参照。

## 確認済みの範囲と制限

- **[初夏の里山の谷](world.md#satoyama-valley)**　1,024 m 四方の谷でアカマツの岸から木橋までに浅瀬、淵、岩を回り込む瀬を作りました。F3 と F4 で[目標図](../design/satoyama.md#stream-reach)の構図を見比べ、[P で約 59 m 下れます](../../verification/scenes/terrain/README.md#satoyama-valley)。RTX 3060・1080p での[渓流と橋の更新時の計測](world.md#ゲームと合わせた後の再計測)は木橋と晴雨の水上移動の 6 条件とも平均 60.00 fps。最初の雨天は 57.88～59.80 fps で、[25 ms を超える表示間隔](world.md#水上移動の追試)がありました。木橋を歩いて往復したときの目標と足元の水平距離は 2 cm 未満です。川は基準水位を保ち、[岩際の波と濡れ跡](world.md#rock-contact)が流れに合わせて変化します。家屋は外形と衝突まで、外周の山は眺望専用です。

- **[岩に当たる流れと水際](world.md#rock-contact)**　雨天の移動と定点を RTX 3060・1080p で計測しました。初回は変更前後の両方に数秒続く遅延があり、原因は未特定です。超過のあった 6 組を再測定すると、変更後の GPU p95 は最大 13.63 ms、増加は最大 0.14 ms でした。急流での水際の位置は D3D12 と Vulkan の各 600 枚で、隣り合うフレームの変化が最大 1 px でした。

- **[渓流と木橋の樹木](vegetation.md#woodland)**　コナラ・アラカシ・スギ・ヤマツツジを 6 段で描画します。主枝の曲がりを LOD 3 まで残し、広葉樹の LOD 2 では 1 本の新梢に元の芽から選んだ葉を 12 枚置きます。4 種と原木の投影面積差は 3 方向で最大 6.3%。[雨の木陰](vegetation.md#wet-canopy)では、瀬で葉の輝度に占める間接鏡面反射の割合が 69% から 39% に下がりました。さらに同じ木の葉や枝の遮蔽を加え、枝の縁の間接鏡面輝度が木橋で 47%、瀬で 54% 下がりました。岩際の波を加える前に RTX 3060・1080p で木橋まで移動中の背景 GPU p95 は D3D12 が 13.19～13.31 ms、Vulkan が 13.10～13.17 ms。この時点で定点と逆順を含む 4,800 フレームで 1/60 秒超が 0 回です。[点光源や人物を加えた試験](vegetation.md#rain-stream-budget)は樹木の反射の変更前に行いました。
- **[草原のアカマツ](vegetation.md#akamatsu-meadow)**　近景は GPU で針葉を復元し、[中景・遠景](vegetation.md#pine-card-quality)は枝に合わせてカードを選び、UV に固定した確率判定で針葉の隙間を残します。正面の被覆率は中景 13.86%、遠景 22.18%。固定閾値と比べ、枝先が細く見える一方で動くと粒状感が増えます。29 本で 71.04 MiB を共有します。[簡易 GPU 針葉との比較](vegetation.md#pine-lod-study)も参照してください。

- **[アカマツ原木の樹皮と接写](vegetation.md#akamatsu-master)**　幹の薄片の面積中央値は 28.97 から 34.23 cm² に増えました。枝・根の付け根を丸め、木目を実際の外周と長さに合わせました。主枝の長さの 20% 地点に対する 80% 地点での模様の幅は、補正前の中央値 37% から 99% になりました。48 本で枝・根の UV に反転はなく、シード 42 の書き出しは 100.68 MB です。

- **[地形パーツとしての花崗岩](world.md#granite-surface)**　原型 12 種と渓谷で節理、粒、濡れ、接地を検査しました。雨天 DDGI・草なし・1080p で GPU p95 が D3D12 は 12.12 → 11.43 ms、Vulkan は 12.02 → 11.43 ms。渓谷の構図と植生は変更していません。

- **[岩棚と水際の編集](world.md#rock-authoring)**　6,097 個を配置し、固定、除外、再生成と再公開を確認しました。静止後の岩の網目を解消し、雨天・草なし周回で GPU p95 は D3D12 が 12.18 ms、Vulkan が 12.03 ms。最初の岩の準備には約 1.8 秒かかります。
- **[広域地形と岩壁の配信](world.md#terrain-atlas)**　4,096 m 四方まで近傍を 50 cm 格子で配信しました。同じ渓谷の一括版から GPU 中央値が 0.58〜0.75 ms、登録量が約 107 MiB 減りました。雨天・草なし・RTX 3060・1080p で両 API とも平均約 60 fps。D3D12 の 4 km 瞬間移動では 4 回中 2 回、提示間隔の p99 が 18 ms を超えました。

- **[草の LOD と林道の影](vegetation.md#grass-transitions)**　草の投影が切れていた 4.5 m の前後で、カメラを 2 mm 動かして 20 階調を超えて変わった路面の面積は 24.02% → 0.037%。夏秋の雨天移動は RTX 3060・1080p で平均 84.47〜92.89 fps、60 fps 上限では両 API とも平均 60.00 fps でした。影全体の GPU 時間の p95 は最大 0.111 ms 増えました。

- **[花崗岩の試験場](world.md#岩の試験場と実写の比較)**　12 原型の 3 段階の形状、鉱物、風化、水膜を両 API で検査しました。接地と粒を調整し、実写に見られる岩棚の連続性と水際を渓谷での確認項目にしています。

- **[渓谷の断面と描画基準](world.md#granite-ravine)**　岩壁追加前の林道終点には 50 cm で 9.02 m 落ちる断面があります。草なしの雨天 DDGI、1080p、前面表示で両 API とも平均 60 fps。移動と停止を含む提示間隔の p99 は D3D12 が 19.26 ms、Vulkan が 16.83 ms でした。

- **[草の株元と逆光の穂](vegetation.md#grass-lighting)**　同じ照明と露出で、夏の茎と土を含む領域の平均は 62.14 から 57.99 に下がり、手前の裸地は 80.04 のままでした。秋の逆光で穂を含む領域の明るさの p90 は 191.96 から 220.31 に上がりました。いずれも 0〜255 の画像上の値です。夏の中景に残る暗い点は面積の 0.025% で、変更前の 0.006% より少し増えています。

- **[Vulkan の提示モードと FPS 上限](world.md#vulkan-frame-pacing)**　RTX 3060 で Terrain Lab を歩行したとき、IMMEDIATE の GPU 時間が 16.67 ms を超えたのは上限なしで 27 / 1,261 枚、75 FPS 上限で 0 / 1,021 枚でした。60 Hz では FIFO の提示間隔が最も安定しました。いずれも非フォーカス時の結果です。
- **[地表 VT の移動負荷と瞬間移動](world.md#ground-motion)**　草なしの車両走行（24 m/s）で地表 VT の GPU 平均と転送量は約半分になり、GPU 合計の中央値は D3D12 で 0.122 ms、Vulkan で 0.110 ms 短縮しました。歩行と旋回ではほぼ同じです。1,024 m 四方で瞬間移動後の近景が落ち着くまで、両 API とも 48 → 44 描画でした。
- **[遠景の葉幅と被覆](vegetation.md#blade-width)**　ススキの LOD 4 の葉幅中央値は 111.45 → 31.62 mm、4 m 四方に残した葉は 899 → 1,758 枚。Terrain Lab の曲がり角で夏の緑を維持し、秋は草なしとの色差が出た画素が 2.65 ポイント減りました。RTX 3060・1080p の雨天移動は平均 82.67〜92.47 fps。草の GPU 時間の p95 が 0.18〜0.21 ms 増え、全 3,840 区間中 Vulkan の 33 区間で 16.67 ms を超えました。
- **[草の群生と地表への移行](vegetation.md#meadow-transition)**　Terrain Lab の対岸で目立っていた升目が弱まり、短草部分の上下 4 画素の明暗差は夏秋とも約半分になりました。
- **[土と砂利の反復模様を抑制](world.md#ground-stripes)**　Terrain Lab の 1,024 m 四方の同じ斜面で、80 cm 周期に対応する明暗の振幅が停止直前に約 97%、停止 120 枚後に約 96% 減りました。3 地形・2 API で GPU 合計の中央値の変化は −0.029〜+0.021 ms です。
- **[全域 VT 960 の区画配信を軽量化](world.md#ground-inputs)**　50 cm 格子、384 m 四方の往復で、GPU 合計の中央値は旧配信版から D3D12 で 0.242 ms、Vulkan で 0.276 ms 短縮しました。移動中は細かいページの要求を抑え、転送量を約 69% 減らしました。[4,096 m 四方](world.md#wide-terrain)の実機確認は 8 m 格子です。起動時の全域展開とメッシュの制限は残ります。
- **[DDGI 受光・太陽の影・AO と SSR](world.md#terrain-lighting)**　Terrain Lab の雨天・草なし、全域 VT 960、RTX 3060、1080p で、GPU 合計の中央値は D3D12 で 0.264 ms、Vulkan で 0.165 ms 短縮しました。両 API とも差が最も大きい処理は AO と SSR です。Vulkan では垂直同期を切ったときに不透明描画が連続して遅くなる場合があり、原因は未特定です。
- **[ススキの夏と秋](vegetation.md#susuki)**　同じ配置で青葉と穂を切り替え、両 API で 212 枚の編集検査を通過。配布ゲームは指定した季節だけを読み込みます。
- **[草の遠景](vegetation.md#grass-tufts)**　標準の 1080p では約 11〜20 m でノシバを地表に移し、チガヤの立体を残します。Terrain Lab の晴天の対岸で、周囲より極端に暗い画素が 7.06% から 0.11% に減りました。

- **[土・砂利の法線補間](world.md#ground-bed)**　全域 VT 960 の下地法線をまとめて補間し、GPU 合計の中央値が D3D12 で 0.059 ms、Vulkan で 0.070 ms 短縮しました。Terrain Lab の雨天・草なし、RTX 3060、1080p で測定しました。D3D12 の不透明描画の p95 は 0.012 ms 増えています。
- **[Terrain Lab の API 間の時間差](world.md#ground-api)**　下地の変更前、両 API の提示間隔が 10 ms 未満の 944 組で、Vulkan の GPU 合計は平均 0.665 ms 長く、うち不透明描画が 0.247 ms、画面空間の遮蔽・反射が 0.132 ms、地表 VT の更新が 0.016 ms でした。ドライバーや GPU 内部の要因の特定は残っています。

- **[全域 VT 960 の最適化](world.md#ground-vt-960)**　Terrain Lab の雨天・草なしの移動試験で、ページの生成数と転送量が約 23% 減りました。変更前の全域 VT 960 と比べ、GPU 合計の中央値は D3D12 で 0.078 ms、Vulkan で 0.033 ms 短縮しました。移動中は最詳細の要求を遅らせ、停止後は通常の範囲に戻します。
- **[最近景の直接合成と VT の併用](world.md#ground-hybrid)**　先読み変更前の Terrain Lab の 210 枚目で、左下の細部コントラストは直接版比で全域 VT が 59%、480 テクセル/m の併用版が 96% でした。併用版の GPU 合計の中央値は直接版比で Vulkan 0.173 ms、D3D12 0.052 ms 短縮しました。全域 VT の方が軽く、どちらも固定地形向けの任意設定です。

- **[地表被覆の GPU 合成](world.md#ground-pages)**　Terrain Lab の草なし・雨天 DDGI、RTX 3060、1080p で、移動時の不透明描画の中央値が Vulkan で 0.405 ms、D3D12 で 0.318 ms 短縮しました。生成・転送・表示を含む GPU 時間の短縮はそれぞれ 0.256 ms、0.211 ms です。近景のぼけが残るため、固定地形での任意選択です。

- **[地形の不透明描画](world.md#terrain-opaque)**　[材質の比較版](../guides/profiling.md#material-diagnostics)で受光や材質の処理を切り分けました。RTX 3060、1080p、雨天 DDGI で地形のみの不透明描画は中央値 2.57〜2.72 ms。地表被覆の省略で 0.83〜0.85 ms、DDGI 受光の省略で 0.95〜0.98 ms 短縮しました。どちらも外観が変わる診断用の比較です。

- **[Terrain Lab](world.md#terrain-lab)**　[制作画面](../guides/terrain-lab.md)で地上 40 cm から[川底の透過、水際、轍の貯水](../design/water.md)を確認できます。晴れた 22 時の満月は水平面で 0.065 lx。月の有無で自動露出の上限は共通です。D3D12・Vulkan の通常版と開発検証版で固定検査 4,192 枚が合格しました。[雨筋と飛沫](world.md#雨筋と着弾の比較)は 0〜90 mm/h の 6 段階で比較しました。RTX 3060、1080p、濡れ連動 DDGI で平均は全景 97.51〜103.15 fps、近接 149.90〜158.40 fps。新版の 14 回で水と雨の CPU p95 は最大 0.827 ms。地形のみの GPU p95 は 2 ms を超えました。草地のある渓谷での[編集時間](world.md#terrain-editing)は DDGI 使用時の p95 で同じ筆跡の再適用が 120〜176 ms、毎回位置を変える盛り土が 229〜261 ms です。D3D12 では[ビルドと重なったときの塗装の遅延](world.md#terrain-edit-stalls)を再現しました。

- **地形の移行**　[谷の基準](world.md#terrain-baseline)で共有頂点の当たり判定を修正し、変更前後で 5 地点の標高、通しプレイの記録、固定フレームの画像が一致しました。[区画の差分生成と配布](world.md#terrain-layers)、[地質と侵食](world.md#terrain-generation)、[雨水の収支](world.md#terrain-water)を CPU で照合しました。単独 CPU 試験では水系更新の p95 が 4 回中 3 回で 1 ms を超えました。

現在の描画方式は Forward+ と Visibility Buffer です。各検証記録で Forward 単独と Deferred を挙げている箇所は、廃止前にそれらの方式で得た測定値です。

- **水彩**　[画面更新の共通化後](renderer.md#browser-host-results)も、Chrome と Edge で水彩単独の 20 枚、PBR 比較ありの 23 枚が変更前と一致しました。RTX 3060 の Chrome でフル HD・FXAA 有効の水彩を各 3,000 枚再生し、ローカル配信では毎秒 57.22 回の更新に対して 57.05 枚、単一 HTML では 57.62 回に対して 57.58 枚を提出しました。[外部ループからの駆動](renderer.md#自動更新と外部ループ)では毎秒 59.995〜60.002 枚を提出しました。モニターでの表示時刻は未測定です。

- **合成材質**　[固定視点の色・深度と事前クック](renderer.md#合成材質の評価)を Vulkan、D3D12、Chrome の WebGPU で確認しました。ネイティブの両方式は移行前後で 128 ファイルが一致しました。ブラウザーは Forward+ で塗装材質の画像と値を差し替え、CPU 参照と照合しています。

- **[昼夜と夜空](runtime.md#env-scene)**　軽量シーンの9経路を D3D12 と Vulkan で各585枚収録。欠落・FAIL はなく、各97件の REVIEW を記録。月なしの自動露出、二つの月、星の点像、天の川と DDGI を確認しました。谷の実機調整は別作業です。[操作](../guides/examples.md#env-scene)

- **[雨と水面・環境音](runtime.md#rain-scene)**　[軽量シーン](../guides/examples.md#rain-scene)で D3D12・Vulkan 各 241 枚、欠落・FAIL は 0、REVIEW は各 49 件。雨粒・飛沫、地面・岩・葉・草の濡れ、反射と波紋、乾燥を確認した。雨音と風音はオフラインミキサーで測定。[DDGI の濡れ連動](runtime.md#rain-gi)では、日照固定時の白い板の間接光が固定版比で約 3.4〜3.5% 暗くなり、乾燥後は差が 0.1% 未満に戻った。谷での確認は別作業。

- **機能別の描画検査**　[物体の移動、カメラカット、LOD、影](runtime.md#frame-scene)をゲーム素材なしで D3D12・Vulkan の通常版と開発検証版で実行した。カットの準備から集計まで 7.08 秒、移動のフレーム計測は 18.15 秒（D3D12、ビルドと共通シェーダー生成済み）。[目的ごとの操作](../guides/examples.md#frame-scene)

- **谷の描画準備**　[主スレッドを含む 1・2・4・8 本の比較](runtime.md#valley-render-jobs)では、区画ごとの LOD、カメラと影の可視判定、描画順の決定を分担し、合流までの経過時間を D3D12・Vulkan で測った。[起動引数](https://github.com/tsukushibito/sashiko/blob/28a04fb332e61629d6064ec216fc5344fd957517/examples/echoes-of-the-valley/docs/play.md)

- **ゲーム制作ツール**　[プロジェクトの発見・素材変換・実機操作](runtime.md#project-tools)で、独立した Cargo プロジェクト、配布先からの起動、谷の前後比較、D3D12・Vulkan の QA とフレーム計測、Tracy 解析を確認した。[SDK の独立配布](../design/sdk.md)は設計段階。

- **Windows のゲームスレッド**　[OS 自動・HighQoS・CPU Sets の比較](runtime.md#frame-thread)では、Core i5-14600KF で谷と森林飛行をリモートから無音で自動走行した。提示間隔が 25 ms を超えたのは各 10,080 枚中 1,486 / 1 / 5 枚。[設定と適用範囲](../design/game-engine.md#frame-thread)
- **描画品質の検査**　[「残響の谷」での実機確認](runtime.md#visual-qa)で、可視画素からの配置と LOD の特定、影と TAA 履歴の収録、区間の再生を Vulkan・D3D12 で確認した。[変更前後の比較方針](../development/testing.md#image-regression)と [1 回の歩行で下見する方法](../guides/visual-qa.md)
- **フレーム計測**　[通常権限での収録と CPU・GPU の同期](runtime.md#frame-profiling)を「残響の谷」と広域森林の高速飛行で確認した。[CLI とタイムライン画像](../guides/profiling.md#frame-profiling)に加え、Terrain Lab の [Vulkan パス内計測](world.md#vulkan-pass-split)で不透明描画と時間合成の一時的な遅延が先頭バリア後の区間に現れることを確認した。ドライバー内部の処理は未特定。
- **時刻・天候・風**　[「残響の谷」の一日と費用](world.md#valley-weather)で 7,201 枚を収録し、指定時刻からの再現と Vulkan・D3D12 の風による動きを確認した。[共通 CPU の固定 1,000 地点](runtime.md#prepared-wind)は照会の p95 中央値が 314.95 → 83.45 µs。谷の森林更新での効果は未計測。
- **処理別の容量管理**　[「残響の谷」と UI の計測](world.md#capacity-policy)で準備済みの反復更新と構成変更を分けた。Vulkan・D3D12 の通しプレイは変更前後とも完走し、配信予約の残量は 0 B。区画移動中の確保と一般 UI の再配置費用は残る。[規約と保証範囲](../design/memory.md)
- **クレート間の統合**　[制作機能の分離と比較結果](runtime.md#crate-integration)。独立ゲームを実行し、谷の通常版・計測版には制作クレートが入らないことを確認した。再編前後の操作記録と両 API のカメラ切り替え画像が一致。固定キャンプの定常 240 枚ではヒープ操作と描画資源の生成・破棄が 0 回。Vulkan 起動時の大きなメモリ使用量は別に調査中。
- **描画と表示**　[Bistro の入力](bistro.md#bistro-assets)を検査し、[標準昼景](scenes.md#standard-daylight)では晴天の照度とグレー板の輝度を照合した。
- **提示間隔**　[「残響の谷」の提示間隔](world.md#valley-pacing)はアプリが提示要求の受理を確認した時刻から求めた。モニターの表示時刻は未計測。[Vulkan の表示試験](backends.md#windows-display)で一度起きた長時間停止の原因は未特定（`sashiko-1ji`）。
- **メモリ**　[Renderer の定常フレーム](rendergraph.md#通常フレームのメモリ規約と実装)では、準備した容量内で Rust のヒープ操作と Renderer によるネイティブ資源の生成・破棄が各 0 回の区間を確認した。[区画の読み込みと表示を含むゲーム全体](world.md#capacity-policy)には CPU ヒープ操作が残る。[WebGPU の水彩](renderer.md#watercolor-webgpu-results)は再利用する GPU 資源の作り直しが 0 回。提出と完了通知を含む Rust の確保と解放は各 16 回、各 264 B/枚で、ゼロ目標は未達（`sashiko-vnr6`）。

各節の件数・性能・未実施項目は、記載した版、入力、機材、構成、計測区間に限る。過去の比較値を使うときはその条件を揃える。
実行方法は [開発ガイド](../development/workflow.md)、設計上の保証と制約は [文書索引](../README.md)から参照できる。

## 分野別の検証結果

| 分野 | 主な比較・再現条件 |
|---|---|
| [広域描画とワールド編集](world.md) | [地表 VT の移動負荷と復帰](world.md#ground-motion)、区画の先読み、地形の造成、提案の採否、通しプレイ、[残響の谷の DDGI と林床の受光・負荷](world.md#valley-ddgi)、[木陰の霧](world.md#valley-fog)、時間的 AA |
| [森林 LOD](forest.md) | 谷の樹木の連続性、2 km 四方の配信と実機負荷 |
| [樹木・草花・森林](vegetation.md) | [草の風・接触・雨](vegetation.md#grass-interaction)、[ノシバとチガヤの接写・GPU 再構築・草原 LOD](vegetation.md#grass-gpu)、[立体草の配置・配布と GPU 負荷](world.md#terrain-meadow)、葉群カード、深度プリパス、VSM、体積霧、林床 |
| [シーンの表示](scenes.md) | Bistro と Sponza の昼景、Namaqualand の歩行 |
| [ゲームの統合・操作・音声](gameplay.md) | 制作 API、HUD、ライブインスペクタ、音声の合成 |
| [アニメーション](animation.md) | 接地、動作検索、ポーズ評価、スキニング |
| [物理](physics.md) | 剛体、並列処理、再生の一致、CPU と GPU の切り替え |
| [アセット](assets.md) | [広域の仮想テクスチャと配信方式の比較](assets.md#vt-evaluation)、worktree 間の共有、変換・公開・配信 |
| [加速構造と静的ライトマップ](lightmaps.md) | BLAS と TLAS、容量指定、UV とミップ、Cycles との比較 |
| [光源・プローブと反射](lighting.md) | 配置と遮蔽、測光、間接影、反射モデル |
| [動的 GI](ddgi.md) | バックエンド間の一致、距離場、追跡の負荷 |
| [DDGI と ADGI の比較](adgi.md) | 更新予算、履歴、点消灯への応答、静止時の安定性 |
| [標準描画と画面効果](renderer.md) | [共通レンダラーと PBR の分離](renderer.md#renderer-separation)、[Watercolor Lab](renderer.md#watercolor-lab)、ビュー、PBR、[材質の UV 勾配](renderer.md#material-uv-gradients)、[Forward+ の二段階 Hi-Z](renderer.md#two-pass-occlusion)、[合成材質の静止画・光輸送](renderer.md#合成材質の評価)、[Visibility Buffer](renderer.md#visibility-measurements)、[材質 LOD と画素差](renderer.md#material-lod-measurements)、シェーダー、露出、VFX |
| [実行基盤と開発ツール](runtime.md) | クレート間の統合、組み込み、CPU ジョブ、並列記録、計測環境 |
| [RenderGraph](rendergraph.md) | 構築時間、容量、公開 API、同期、フレームメモリ |
| [Vulkan・D3D12](backends.md) | 表示、Raster と Compute、更新と退役 |
| [Bistro の素材と表示条件](bistro.md) | 素材の完全性、クック、照明条件 |

<a id="verification-layout"></a>

## 検証ファイルの配置

現行の結論・主要な数値・再現手順を分野別に更新する。再生成できる出力は[課題完了時に回収](../development/workflow.md#task-outputs)する。

検証を再実行する場合は、各節の入力と設定を揃え、[変更に応じた検証](../development/testing.md)と[検証資料を Git に残す基準](../development/workflow.md#verification-retention)を確認する。
固定入力と検査プログラムは、各クレートのテスト、サンプルのレシピ、[クレート横断の検証](../../verification/README.md)で管理する。
