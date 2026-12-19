# Vulkanバックエンドの設計

現在のVulkan基盤とGraph実行で有効な契約と、その判断理由をまとめる。
全体の構成と判断基準は[実装方針](implementation-policy.md)、
実行コマンドは[開発手順](../development/workflow.md)、
確認済みの環境・結果・制限は[最新の検証状況](../verification/current.md)を参照する。

一般的な実装・レビューの根拠と、M2以降の機能導入時に確認する条件は
[Vulkanベストプラクティス](../development/vulkan-best-practices.md)へまとめる。
同ガイドの後続機能は、この文書の現行実装に追加済みとは扱わない。

## 地表の仮想ページと PBR

[地表用の材質](../../crates/sashiko-renderer/src/material/terrain.rs) は標準の不透明 PBR と同じ
4 枚の画像と 64 バイトの定数を使う。色は sRGB、接空間法線と粗さは UNORM のアトラスで、
残る 2 枚は詳細ページと常駐の最粗ページ。作成時に画像の組合せと UV 変換を検査する。
影響度 8 チャンネルを 2 面に分け、各面の周囲に隣接ページの値を入れる。
陰影計算では分岐前の微分を使い、折り返し前の UV からアトラスの Mip を選ぶ。
詳細ページの端と縮小時には常駐ページへ連続的に移行する。

谷の [SVT と RVT](open-world-action.md#biome) は同じ転送と常駐枠を共有する。
区画と独立に画像を配信する場合は [汎用 VT](#vt-streaming) を選べる。
画像は事前に予約し、細部の読込失敗時には最粗ページを使う。常駐ページは版ごとに準備し、
詳細ページと材質は区画の転送完了後に公開する。失効した要求と差し替え前の世代には
既存の転送取消・描画完了待ちの退役規則を適用する。Graph の読取り宣言と同期、
VMA の方針、必要な Vulkan 機能は従来の PBR と共通で、フレームごとの GPU 待機は加えない。

必要なバッファーのサイズは準備時に区画ごとの最大個体数から決め、比較する版の変更時に
再構成する。ループ展開と常駐ページ読取りの分岐は [D3D12 と Vulkan で比較](../verification/world.md#biome)
した結果、安定した利点が見られなかった。標準の地表シェーダーを共用する。
レビューの UI 転送は地表と同じ Graph プールを使い、枠が戻るまで
[同じ提示を再試行する](gui-framework.md#studio)。描画と提示に必要なスロットの所有期間を短縮せず、
転送済みの内容を再送しない。解像度変更時は UI と地表の転送結果を回収してから再構成する。

<a id="vt-streaming"></a>

## 汎用のテクスチャ配信

[作品の選択とクック](asset-pipeline.md#virtual-textures) は仮想シャドウと独立。
Sparse Residency を必要とせず、Vulkan と D3D12 が同じ Graph を使う。
[要求パス](../../crates/sashiko-renderer/src/passes/vt.rs) は縮小した RGBA8 と D32 を使い、
UV0 または UV2 の微分を画面解像度に合わせる。遮蔽物は所有者 0 を書く。
それ以外は所有者 12、Mip 4、ページ 16 bit。描画側で対象を選び、単一パスでは
手前の 1 資産だけを記録する。同じ座標と寸法を持つマップでは要求を共有できる。
異なる UV や寸法の要求は別パスで取得する。読み戻しは対応する完了通知を受けてから扱う。
フラグメントの書き込み用バッファーや原子的操作を必要としない。

[PBR の参照](../../crates/sashiko-renderer/shaders/material/virtual_texture.hlsli) は
64 バイトの材質定数の法線形式の上位ビットに各スロットの形式とアドレス方式を保持する。
既存の 16 画像を使う組合せを保つため、物理画像の末尾から逆順にページ表を置く。
1 語はスロット番号に 1 を足した値、0 は親へ進む。1 語に独立したテクセルまたは BC ブロックを
使い、sRGB は読取時に転送関数を戻して整数化する。画像のサイズで整数ロードを制限する。
通常画像は従来の勾配、仮想画像は選択した Mip 内で余白を含む線形フィルタを使う。
Mip 間の三線形補間は行わない。マスクの影と受光面で同じ仮想参照を用いる。
UV2 で読む仮想照度は配置番号の最上位ビットで選択する。下位 28 bit は画像内の
ページ表の先頭位置、続く 2 bit は反射と空の遮蔽の有無を表す。複数の照度マップを
1 枚の物理画像に収めても、UV2 と要求番号、最粗ページは各マップ固有のまま。
端数のある画像では最詳細ページの座標を右シフトし、CPU・要求パス・陰影計算で親を一致させる。

[ページ更新](../../crates/sashiko-asset-renderer/src/vt/stream/transfer.rs) は次の規則に従う。

1. 最粗ページを準備してから使用する。資産の版ごとに所有者番号を固定し、
   前の版の結果を別の計画に渡さない。要求が集中したページを優先し、空きがなければ
   直近の使用と要求数で置換を選ぶ。読込だけでは旧スロットを破棄しない。
2. 置換前の表を消す処理とページ本体を同じ転送 Graph に記録する。転送の受理後だけ
   CPU 表を進める。新しい割当ては該当する FrameId の完了後に表の更新を送信して公開する。
   公開する枠を予約したまま、同じ Graph の残りの転送枠で次のページの置換とコピーを進める。
   未受理なら両方の予約を保って再試行する。失効した内容は公開しない。
   同じページの汚れは既存枠に上書きする。読取りと書込みの順序、登録の寿命、状態遷移は
   通常の Graph と Runtime が保持する。録画中に画像の版を更新しない。
3. 各受理後に同じ登録キーと記述の初期化済み画像の版を更新する。フレームの間で
   `update` を呼び、ホストが完了を回収する構成は `observe` で通知する。
   読み戻しや転送が未完了なら次回に回す。通常の空き不足で暗黙に GPU を待たない。
   読込失敗は再要求を遅延させ、取消済みの読込結果では後の版を上書きしない。

準備時に読み込みキュー、ページの作業領域、アトラスと転送上限分の作業領域を確保する。
1 件あたり前回の公開・旧対応の消去・今回の転送の最大 3 つの書き込みを見込み、
Graph ごとに物理画像を一度だけ取り込み、受理後にその版を更新する。
転送中も最粗ページの予約は解放しない。描画時に受信済みの画像全体を走査しない。
[実機での境界と性能の確認](../verification/assets.md#vt-evaluation)

<a id="leaf-cards"></a>

## 樹木の葉群カード

[樹木の法線転写](open-world-action.md#leaf-cards)で作った葉群は`material::LeafCluster::new` で指定する。ブラシ状の草木を描く次節の間接描画とは別の、通常のメッシュ描画である。

- 既存の 64 B 定数の `flags.w` のビット 3 で葉群を選ぶ。拡散モデルのビット 0～1、粗さの上書きのビット 2 と値は保持する。マスク・両面・非金属・XY 法線を必須にする。作成・更新時に[材質](../../crates/sashiko-renderer/src/material.rs)で色と詳細の 2 枚を検査する。転送済みの定数も材質の区別を保持し、常駐資源から取り込んでも詳細に sRGB や 2 成分画像を受け付けない。既存のミップ交換は同じ形式に限る。描画時に画像や頂点の内容を再検査しない。
- [共通サンプリング](../../crates/sashiko-renderer/shaders/material/material_sampling.hlsli)は色スロットの RGB とマスクのほかに、法線スロットで線形 RGBA を 1 回引く。RG は接空間の XY、B は遮蔽、A は太陽光の透過係数。通常の材質にある ORM と発光画像の参照を葉では省く。葉群に限って裏面でも転写した法線を保つ。受光側のバイアスには破棄の前に位置の微分から求めた面を使い、退化時は補間した向きへ戻す。
- Forward+ と Visibility Buffer で同じ[太陽光計算](../../crates/sashiko-renderer/shaders/lighting/pbr_lighting.hlsli)を使う。透過光は光源方向と法線、視線の内積で強さを近似し、反射光と同じ可視性を使う。局所光の透過、多重散乱や厚みの積分は行わない。
- 標準のバインド配置、レンダーターゲット、パス、フレーム用の予約と資源寿命を変えない。影のマスクは従来どおり色画像のアルファを参照する。新しい同期や VMA の設定は不要。実測したコストと検証構成は[葉群の受け入れ結果](../verification/vegetation.md#leaf-cards)を参照。

<a id="world-drawing"></a>

## 広域の可視判定と間接描画

[Visibility Buffer](materials.md#visibility-buffer) は画面上で最前面の三角形を記録する
第 4 の標準描画方式。視錐台や HiZ によるインスタンス選択とは独立している。
Vulkan は対応デバイスで `geometryShader` を有効にし、フラグメントから
`PrimitiveId` を使う。未対応なら当該プログラムの準備時にエラーを返す。
この方式ではまず通常形状の ID と深度を出力し、必要ならその深度を HiZ で読む。
次に草木のカードを同じ ID 画像と深度に描き、材質別の画素リストにまとめて照明を計算する。
草木の位置は[風の分布](environment.md)とカメラから再現する。影、速度、透明描画は既存のパスを使う。

材質のグループごとに 1 回分の間接実行枠を確保する。`GraphRequirements::indirect_only_passes`
は全パス枠のうち間接 Compute に専用の部分。準備では全パス数と残りの直接実行数を別々に
集計し、排他的な候補もそれぞれの最大値を使う。`RuntimeLimits::max_direct_dispatches`
は直接実行の記述子の上限を表し、省略時は全パス数まで許す。
[Vulkan の記述子プール](../../crates/sashiko-renderer-core/src/backends/vulkan/graph/compute.rs)は
Program ごとに実行種別の上限でサイズを求める。通常のポスト処理や分類用のセットには
間接実行の予約分を加えない。直接実行の番号はそのフレームの直接実行だけで連番にし、
総数とともに回収または取消時にリセットする。

[Phase 6 の方針](open-world-action.md#world-drawing)に沿い、標準の単一サンプル HDR シーンに `WorldPrograms` を追加できる。Forward+ は不透明オブジェクトの照明とデカールを終えてから、半透明物を合成する前に草木を描く。Visibility Buffer は草木の ID と深度をシーンの被覆パスで確定し、画素リストから照明を評価する。草木は同じジッター付きカメラ、HDR 色、D32 を使う。前にあるガラスは葉の色と混ざり、後ろにあるガラスは葉の深度で隠れる。新しいキュー、Mesh Shader、間接コマンド数の読み戻し、GPU 待機は必要ない。

- 1 ビューで 4,096 インスタンス、1 件 64 B の常駐ページを使う。配置変更時に有限値、寸法、反射率、範囲を確認し、変更した 256 件単位の版を更新する。初回と 9 ブロック以上の変更は 256 KiB をまとめて転送する。1〜8 ブロックの場合は各 16 KiB と行き先の 16 B だけを転送する。境界は転送量と dispatch 数を有界にする初期設定。最適値の比較は未実施。
- 転送元は一時バッファ。固定長 Compute で常駐先に書き、更新・判定・引数生成・間接読み取りを別パスで宣言する。初回は全域を初期化し、部分更新は既に初期化済みの表だけを read/write する。受理された Graph の export と版を一緒に反映し、記録破棄時は次回に再送する。通常フレームは事前予約した作業域を再利用する。終了時は配置と履歴の常駐キーを Runtime に返す。
- 配置は判定時に読み取り専用とする。GPU の LOD 履歴は独立した 16 KiB のバッファで、初回使用前に全域を初期化する。各スレッドは自分の 32 bit 値だけを読み書きする。配置の一括転送時にも、版が変わったブロックだけを 16 bit のマスクで指定し、視錐台外や遮蔽による早期終了の前に無効化する。初回、カメラカット、ビュー再構成、植生の描画を挟まないフレームの後、CPU と GPU の切り替えでは全履歴を無効化する。GPU 視錐台と Hi-Z は履歴を共有する。CPU 側は前回分と記録中の領域を分け、投入成功時だけ入れ替える。
- 配置とリストの寸法、ビット位置、閾値は `visibility/world_layout.hlsli` に定義し、`build.rs` が Rust の定数を生成する。版と履歴の管理は `world/residency.rs` と `world/history.rs`、CPU 判定は `world/reference.rs`、GPU 判定と描画記録は `world/visibility.rs` と `world/rendering.rs` に置く。入力の保証は `WorldPage` の変更時に確立し、描画時に配置全体を再検証しない。
- 64 スレッド × 64 グループで風による変位を含む箱をクリップ空間に投影する。距離による消失、群と遠景カードの切り替え、投影した半幅による詳細度を決める。草と樹木の詳細・簡略の計 4 リストにそれぞれ 4,096 枠を確保する。1 レーンあたり同じリストへの追加は最大 1 回。カウンターを初期化し、原子的に位置を予約する。インデックスと個数は既存の `IndexedInstanceBatch` で検証済みの範囲に制限する。頂点シェーダーは材質と詳細度、インスタンス番号と配置番号をそれぞれ制限する。CPU 比較モードも同じ間接引数生成と Raster を使う。
- Hi-Z は現在の不透明深度を 4×4、16×16 の順に縮約する。各段は別画像の RGBA16F の R に `min(1-z)` を格納する。奇数端は入力範囲内に制限する。カメラに最も近い箱の深度を 8 頂点から求め、1 px 広げた矩形が覆う全タイルで遮蔽が成立するときだけ除く。半精度の丸めに対して相対 0.3 % と絶対 0.000003 の余裕を持つ。近面をまたぐ箱、4×4 タイルを超える矩形は残す。視界外の判定だけで足りる場合は縮約も実行しない。

標準 PBR の 96 B 変換表は法線行列の空き 2 成分を使う。第 2 行の w は相補被覆の閾値と詳細側・簡略側の区別、第 3 行の w は地形の親への補間量。変換の共有キーに両方を含める。Forward+ と Visibility Buffer は `geometry/lod.hlsli` の共通ディザを使い、影を落とす側を 1 個だけ選ぶ。地形の UV0 は親高と平面 UV 倍率を持ち、カメラと CSM に同じ補間を適用する。地形用の形式は通常の UV と混用しない。VSM 専用の深度・影生成や変形量を含む物体速度はこの形式に未対応。

<a id="camera-depth"></a>

#### カメラの深度プリパス

[標準カメラの描画順と適用範囲](rendergraph.md#standard-depth)に従う。カメラと影では残すサンプルが異なる。[深度専用の頂点シェーダー](../../crates/sashiko-renderer/shaders/shadow/shadow_transformed.vert.hlsl)は同じソースから用途別に生成する。カメラの行列と可視命令列を使い、モデル空間ではインスタンス先頭、ページ、地形の補間、反転の符号、LOD の相補ディザーを色と一致させる。肌と眼の UV は地形の高さに解釈しない。アルファマスクでは色と同じ係数、UV 勾配、サンプラー、閾値で棄却する。両面の葉にも通常の深度テストを行う。[複数段の LOD 選択](../../crates/sashiko-renderer/src/model/lod.rs)を使う場合、CPU 側で距離フェード後の被覆を隣り合う 2 段に分け、既存のインスタンスの閾値と反転フラグに格納する。影を落とす段は個体ごとに 1 つに絞ってから、各カスケードで通常の可視判定を行う。

- [準備時](../../crates/sashiko-renderer/src/techniques/scene/prepare.rs)に追加分の命令、材質とページの組、定数、パイプラインを予約する。影の命令を Graph に記録し終えてから CPU の作業領域をカメラ深度に再利用する。変換転送、カメラ、材質、D32 は色と共有する。GPU が使用中のバッファを書き換えない。
- [深度の保存とロード](../../crates/sashiko-renderer/src/techniques/raster.rs)を Graph に宣言する。色で深度書き込みを省いた面にもテストが必要で、カスタム材質などが混在し得る。Graph の attachment の読み書きと既存の同期を保つ。早期テストの実行やタイル内保持を仮定しない。
- [二段階の遮蔽判定](rendergraph.md#two-pass-occlusion)では、ビューごとに 4×4 と 16×16 の縮約画像と投影行列を保持する。前回の画像を読み終えてから今回の深度で更新し、Graph の投入成功時に組で公開する。各段は通常の草の縮約と同じ `min(1-z)`。準備済みの最大解像度を確保し、実際の深度画像の外側は端の値で埋める。縮約結果の読み書き、間接引数、変換表と深度の再利用をすべて Graph に宣言する。
- [判定シェーダー](../../crates/sashiko-renderer/shaders/visibility/occlusion.comp.hlsl)は 1 px の余白を含めて両辺 16 px 以下なら細かい段を使う。近面をまたぐ箱、境界不明、いずれかの辺が 8 タイルを超える矩形は残す。深度に相対 0.3 % と絶対 0.000003 の余裕を持たせる。64 個のグループ内で同じメッシュの可視インスタンスを元の順に詰め、2 回目は可視数が増えた組だけ深度を補う。GPU が決めるのはインスタンス数と変換表の参照先で、各描画の範囲と上限は `IndexedInstanceBatch` が保持する。
- 重なりの大きい林での効果を[通常描画、プリパスなし、ソートなしの比較](../verification/vegetation.md#forest-density)で確認する。描画量が少ない場面やタイルベース GPU では、再描画と外部メモリへの深度退避が節約を上回り得る。測定対象外の機器に結果を一般化しない。

植生の速度が必要なら `WorldPrograms::with_motion` で専用の頂点・フラグメントシェーダーを準備する。通常描画で作成した 4 組の索引付き間接引数、配置と可視リストを同じ Graph で再利用する。再判定や CPU への読み戻しは行わない。間接引数の読み出し、頂点からの参照、深度 Equal のテストと速度の書き込みを宣言し、順序とバリアは既存の Graph に従う。前回の投影行列と視点は頂点用の 80 バイトの定数。カメラの UBO（352 バイト）には共通の 8 行に続けて今回と前回表示分の風を各 7 行書く。根元から求める頂点変形、投影の演算順、カードの切り抜きと LOD のディザを色と速度で共通化する。時間的合成中だけ被覆率の順位を 17 投入で一巡させる。置き換わった 256 件単位の領域では以前の移動を無効にする。風の履歴を進めるのは表示用の送信が受理されたときだけで、カット後の初回は今回の値を両方に書く。

[比較条件、実測値、受け入れ範囲](../verification/world.md#world-drawing)

<a id="camera-post"></a>

## カメラのポスト処理と補助面

[ゲーム側の設定](game-engine.md#camera-post)を準備時にパスと画像の予約へ変換する。`PostProcessPrograms` は設定に必要なシェーダーだけを読み込み、[標準カーネル](../../crates/sashiko-renderer/shaders/post/post.comp.hlsl)の各バリアントをダイジェストで照合する。パラメーターは 16 バイト × 25 行の UBO。Compute は 8×8、別の RGBA16F 出力の寸法からグループ数を決め、各入力自身の範囲でタップを制限する。奇数寸法は各段で切り上げる。通常フレームでバッファを拡張せず、Graph にアクセスと依存を宣言する。新規のキュー、拡張機能、VMA ポリシーやデバイス待機を必要としない。

- Forward+ は不透明パスに補助面を加える。カメラの深度プリパスは法線を書かない。法線マップの評価は PBR の色描画と共有する。Visibility Buffer は照明済み画素の書き戻しで補助面を出力する。追加のメモリ帯域が代償で、深度と法線を両方先に書く方式との速度優劣は未計測。オフで起動したときは既存の出力数を保つ。4× MSAA は従来の解決済み HDR を使う。
- GTAO は法線・粗さと、材質 AO 適用済みの間接拡散光・AO を読む。半解像度で地平角を両側から求め、可視弧を積分する。奥行きと法線で重み付けして戻し、材質で遮蔽済みの分を除いて間接拡散だけを減らす。標準は 2 方向各側 3 点、高品質は 4 方向各側 5 点。
- SSR はさらに環境鏡面光と反射応答を取得する。線形深度の最小・最大を 1/2、1/4、1/8 に縮約し、半解像度で追跡する。画面外、背面、粗い面や交差が見つからない場所では環境反射を保つ。交差点の放射輝度をスカラーの反射応答で近似するため、有色金属や薄い形状では色や交点が正確にならない場合がある。
- 速度はカメラの再投影を基底に、動体の現在・前回の頂点ストリームから可視画素を深度 Equal で上書きする。現行と同じ順序で座標を変換し、深度は書き換えない。モーション ID ごとの履歴とスキンの 2 面はビューごとに準備する。CPU 変形は受理済みのバイト列を保持して次の Graph でアップロードする。永続バッファへの転送ではインデックス検証用の由来情報が元の Graph を保持し、2 枠とも解放できなくなったためである。Compute 変形は GPU 内のコピー、export と import で次のフレームに渡す。前回の姿勢、画面と履歴の更新は投入成功時のみとし、破棄時は既存の完了追跡に従う。
- 描画面、復元した HDR、最終出力の各寸法を `PostProcessExtents` で区別する。大気と時間的合成の後、演出前に測光する。ブラーはジッター差を除き、深度と速度が不連続な標本の重みを下げる。薄レンズ近似による被写界深度は前景と背景を区別して半解像度で集める。復元後の HDR から描画面の奥行きと速度を読むときは、寸法比と `CameraMotion` の現在のジッターで座標を合わせる。フレア、ワールドの粒子、ブルーム、色調、表示変換と必要な空間拡縮を経て、輪郭の範囲に収めた鮮鋭化、色収差・周辺減光・粒状感、UI の順に処理する。

[実測と検証範囲](../verification/renderer.md#camera-post)

## 時間的 AA の合成

[時間的合成](open-world-action.md#時間的-aa)は任意の Compute パス。固定版 DXC で生成した管理下の SPIR-V をダイジェストと照合する。[カーネルのレイアウト](../../crates/sashiko-renderer/src/passes/temporal/kernels.rs)と [Graph の宣言](../../crates/sashiko-renderer/src/passes/temporal.rs)を合わせる。

| グループ | binding | 内容 |
|---|---|---|
| 0 | 0、1 | 描画寸法の色・事前露出比と移動量・前後の線形奥行き。各 RGBA16F |
| 0 | 2、3 | 履歴寸法の前回色・奥行き RGBA16F と統計 RGBA8 UNORM |
| 0 | 4 | 描画寸法の履歴棄却マスク RGBA8 UNORM |
| 0 | 5 | 160 バイトの UBO。投影のずれ、差、フラグ、品質、露出比、2 枚の再投影行列 |
| 0 | 6 | High で保持する過去の色・奥行き RGBA16F |
| 1 | 0、1 | 書き込み専用の次の色・奥行きと統計 |

グループ 0 の画像は sampled image。履歴やマスクのないときも初期化済みの現在色を読み取り用に束縛し、UBO で参照を無効にする。8×8 の各スレッドは両方の出力範囲を確認し、入力ごとに読み出しを制限する。奇数寸法の端でも出力 1 画素に 1 回だけ書く。形式と寸法は Graph 宣言時、入出力の分離と初期化は Graph の既存の契約で保証する。定数の大きさは `RESOLVE_BYTES` で、予約、binding、転送を一致させる。

近傍の色域と復元には同じ 3×3 の標本を使い、色と統計を 1 回の dispatch で更新する。通常は追加コピーなしでその色を次の工程に渡す。倍密度履歴では各軸を 2 倍に確保し、既存の閾値なしの `bloom_downsample.comp` を 1 回使って HDR のまま縮小する。履歴を持たない大気専用の構成ではこの合成と縮小用の資源を予約しない。

[履歴の所有者](../../crates/sashiko-renderer/src/passes/temporal/history.rs)はビューごとに色と統計を 2 枚ずつ、High では色だけもう 1 枚予約する。割り当ては初回の作成と再利用時の import の片方だけ。過去の色を持ち替えるときは受理後に所有する参照を交換し、GPU コピーを発行しない。履歴は 1 画素あたり High で 32 バイト、他は 24 バイト。出力 1920×1080 で 63.3 / 47.5 MiB、各軸 2 倍なら 253.1 / 189.8 MiB。アライメント、深度、速度、処理途中の画像は別途必要となる。投入失敗時には履歴を進めず、旧画像は既存の import・export と完了追跡に従って解放する。

[内部解像度の選択](../../crates/sashiko-renderer/src/frame/resolution.rs)では、準備時に丸めた描画寸法ごとのパイプライン設定と必要な作業領域を求める。互いに排他的な設定間で同種の資源は最大数を確保し、寸法が異なる画像は別に確保する。選択時は準備した設定を交換する。ビューの状態と表示寸法の履歴は共通。別途明示したシーン寸法やウィンドウの変更は再準備の境界とする。出力やビューが変わる場合は履歴を閉じる。動的切替のための Device 機能、キュー、VMA 設定や待機は加えていない。[実機で確認した範囲](../verification/world.md#taa-stability)

[空、地形の霞](open-world-action.md#大気散乱)と[体積雲](open-world-action.md#体積雲)は既存の奥行き復元用 Compute パス内で処理する。固定長 UBO はカメラ・大気の 10 行、最大 32 個の動体領域各 7 行、雲層、太陽と風、視点と標本位相、上空の入射光と拡散光、降水帯による雲量の補正の計 7 行から成る。各行は 16 バイト。`history::SIZE` を予約、書き込み、binding の最小サイズで共有し、取り込む各モジュールのダイジェストで ABI を固定する。大気と雲の係数は不変型の作成時、風の変位は設定時に検査し、フレーム開始時に指定を解除する。ディスクリプタ、画像のアクセス種別、同期、デバイス機能は従来どおり。FXAA 用に大気だけを選択した場合も同じ 2 出力を予約し、履歴の import、export、時間的合成の dispatch を省く。[両 API の実測](../verification/world.md#echoes)

[ビューの履歴](../../crates/sashiko-renderer/src/frame/history.rs)は最後に受理した表示用の投影とフレーム番号を共有する。大気・雲は記録開始ごとに設定し直す。速度パスの姿勢・統計・色と、霧の格子はそれぞれの利用時だけ準備する。速度パスが使う姿勢はシーン描画時に確定する。`set_motion_volumes` は描画後の変更を拒否し、速度パスがないときは入力を無視する。カメラカットでは前回の投影と姿勢を無効にし、確保した容量は維持する。

ウィンドウ表示と撮影は [同じ送信処理](../../crates/sashiko-renderer/src/frame.rs) で資源を受け取る。記録の破棄や線形フィルム撮影では表示用の投影、時間的合成、霧の参照先、植生の風の履歴を進めない。`begin_linear_frame` は表示用の測光・露出順応・フィードバックの読み戻しも行わず、次の表示までカットを保持する。撮影で使用した常駐バッファと LOD の判定結果、霧の書き込み先は送信成功時に受け取り、次回の資源参照に反映する。

植生は、撮影中に差し替えた区画では前回表示との差分を取れない。撮影で受理した無効化マスクを 16 ビットで保持し、次の更新と合わせて速度パスに渡す。表示を受理したらマスクを消し、カット後は全区画を無効にする。

線形フィルムと HUD が原寸の同じ画像を使う場合、最初の HUD 書き込み直前に撮影用の画素を退避する。画像とコピーの容量はビュー準備時に確保する。縮小描画や専用の UI 合成先がある場合、HUD を描かない場合にはこのコピーは発生しない。シーンを描かず HUD だけを撮影する場合は従来どおり合成結果を返す。

標準フレームの深度復元には、必要な同次倍率の補正とジッターを適用したラスタ行列の[逆行列](../../crates/sashiko-renderer/src/inverse.rs)を使う。仮想影のページ要求、カメラ効果、時間的 AA、霧、ワールド VFX が同一の投影を使う場合は計算結果を共有する。行列を変更すると以前の逆行列は引き継がない。過去画像の照合用の安定した投影と動体ごとの座標変換は別々に求める。部分ピボット選択付きの f64 演算で特異性と f32 変換後の有限性を確認し、列優先の値を転送時にバイト列へ変換する。

標準フレームで有効にした場合は合成に先立ち、[再投影パス](../../crates/sashiko-renderer/src/passes/temporal/history.rs)が深度と HDR を読み、移動量と霞を含む色を別々の RGBA16F へ書き込む。8×8 の各スレッドは両方の出力範囲を確認する。固定サイズの UBO は 3,856 バイトで、姿勢の参照は 32 体積に制限する。データの用意と Graph の資源予約は既存の API に従い、フレーム間の画像の依存と寿命は import と export で表す。フレームを再試行した場合にカメラの位相や姿勢が先行しないよう、投入の受理後にだけ履歴の世代を進める。再構成、カメラ切替時の扱いと精度の制約は[時間的 AA の設計](open-world-action.md#時間的-aa)を参照。

<a id="froxel"></a>

## オプションの体積霧

標準 Forward+ と Visibility Buffer の単一サンプル・透視投影で [Froxel](open-world-action.md#froxel) を選択できる。未指定時には格子の確保、履歴、追加パス、専用の半透明シェーダーを必要としない。新しいネイティブ機能、キュー、VMA 設定、手動バリア、フレーム間の待機は加えない。D3D12 と同じ [Graph の宣言](../../crates/sashiko-renderer/src/passes/froxel/record.rs)を使い、storage 書き込み、compute・fragment の読み取り、アタッチメントへの切替を既存の実行計画で同期する。WebGPU の配布対象には追加しない。

| 資源 | 形式と寿命 |
|---|---|
| ビューと局所霧 | ビューは 20 行 × 16 B、局所領域は 64 個 × 64 B の定数バッファ。ビュー・媒質・太陽・露出の定数を同じ Graph にアップロードする |
| 縮小深度 | XY 格子の RGBA16F の R に線形奥行きを格納。8×8 の群が 9×9 領域の最大値を共有する。部分群の画面外レーンも同期に参加する |
| 媒質・照明・太陽 | RGBA16F の散乱・消散、RGBA16F の露出適用済み放射輝度源、RGBA8 の可視率・履歴の長さ・ページ欠落・標本の有効性。履歴有効時はビューあたり 2 組、無効時は一時画像 1 組 |
| 積算値と合成先 | 格子に RGBA16F の手前からの放射輝度 RGB と透過率。ラスタ寸法の RGBA16F に不透明面と空を合成。いずれも当該 Graph 内だけで使用 |

[準備](../../crates/sashiko-renderer/src/passes/froxel/programs.rs)で表示寸法からタイル数を切り上げ、Z の各断面を横 8 列の 2D アトラスに並べる。既存の 2D 画像の同期・寿命管理を利用できる。断面の境界をまたぐ補間を避けるため XY は画素中心に制限し、Z は隣接断面を明示的に補間する。照明と積算で使う標準モジュールは取り込み時にダイジェストを検査する。局所霧の形状・色・消散・発光も生成時に検査し、フレームでは準備容量を超える入力を拒否する。

[積算](../../crates/sashiko-renderer/shaders/post/froxel/froxel_integrate.comp.hlsl)は既存の縮小深度を t4 に割り当て、その XY 格子を 8×8 のグループで処理する。[Graph の `ImageGrid2d`](rendergraph.md#owned-shader-bindings) が選択された先頭 mip の寸法に対し、出力が横 8 倍、縦が層数 ÷ 8 倍であることを構築時に保証する。シェーダーは両 View の寸法から有効な列と層数を求め、端数を除く各スレッドが 1 列の全断面を書き切る。定数の内容で反復数や書き込み先は変わらない。画質変更時は倍率を含む Program と画像を準備し直す。

1920×1080 ではアトラス全域に起動していたグループ数が Performance で 4,080 から 135、Balanced で 10,880 から 240、High で 32,400 から 510 になる。縮小深度の最後の読み取りは媒質の評価から積算まで延びる。追加の参照 1 件は `reserve_dispatch` が準備時に予約し、画像やパスは増えない。GPU 時間の比較は[検証結果](../verification/vegetation.md#froxel)を参照。

[履歴](../../crates/sashiko-renderer/src/passes/froxel/history.rs)は準備済みの表示寸法を共有する。内部解像度だけを変更したときは格子と直前の表示履歴を保ち、時間的 AA の復元寸法が変わる場合は速度パス側の履歴だけを破棄する。前回の画像を読み、もう一方に書き、export を受理した投入だけが表示の読み出し先を交替する。線形フィルム撮影は書き込み側を使って標本位置を固定し、表示の履歴を進めない。ビュー再構成と終了時は Runtime で解放し、解放済みのキーを再利用しない。時間的 AA とモーションブラーのどちらも使わない場合は、大気を合成済みのため速度生成の dispatch、全画面 2 枚の予約、動体の姿勢の保持を省く。

BLEND のみ、既存の group 2 に b6（ビュー）と t7（積算画像）を加え、環境マップのサンプラーを共有する。標準の 4 組を使う変換付き Forward+ の最大レイアウトは 27 binding。[合成材質](materials.md)は最大 12 組に置換でき、レイアウト全体は 43 binding に収める。ワールド VFX の専用フラグメントは自身のデバイス深度から距離を復元する。投影デカールが積算画像を読むと循環するため通常のレイアウトを使う。[計測と検証](../verification/vegetation.md#froxel)を参照。

<a id="froxel-vsm"></a>

### 体積霧が要求する VSM ページ

[UE の粗いページ](https://dev.epicgames.com/documentation/en-us/unreal-engine/virtual-shadow-maps-in-unreal-engine#coarsepages)と同様に表面以外の影にも粗い深度を用意する。格子は影アトラスから独立させ、深度は共通の VSM から読む。霧用にもう一つ影のアトラスを描画する必要はない。表面のマスクを作った後、物理ページの割当の前に以下を実行する。

- [要求](../../crates/sashiko-renderer/shaders/post/froxel/froxel_demand.comp.hlsl)は空も含めて 64×40 本の視線を走査する。最初の受光面、霧の範囲、影の距離で打ち切り、最も粗いレベル 7 に半ページ幅（2.56 m）刻み、最大 128 標本で印を付ける。候補の 512 ワードは毎回ゼロにし、競合は atomic OR で統合する。疎な標本なので細い隙間などで要求が漏れる場合がある。
- [統合](../../crates/sashiko-renderer/shaders/post/froxel/froxel_budget.comp.hlsl)は受光面が既に要求したページを数から外す。カメラ中心からの正方形の輪の順、同じ輪ではページ順で選ぶ。追加数の上限は指定値（既定 120）と「物理 961 枚から表面のレベル 7 要求数を引いた残数」の小さい方。負の残数は 0 とする。上限 0 では両パスと候補用領域を省く。
- 表面の要求ビットは消さない。既存の割当はレベル 7 を優先するため、全レベル合計が物理容量を超えれば、追加した粗いページの分だけ細かい表面のページが入らないことがある。粗い代替で細部が失われる可能性があり、表面の常駐保証ではない。霧は選択レベルから順に親を試し、最後まで見つからない点だけ直射を可視として欠落を記録する。欠落状態が変化したときは太陽の可視率を再利用しない。影の距離外には欠落を記録しない。

## DDGI のパスとリソース

HWRT と SDF は [更新計画とバッファ配置](ddgi.md#ddgi-plan) を共有する。準備時に各パスのシェーダー、ディスクリプタの種類と範囲、ワークグループ数を決める。Graph にはその契約に従って当該フレームのハンドルを渡す。履歴や配置の読み書き、選別表からレイへの作業領域の再利用は引き続き別パスとして記録し、Graph が依存関係を追跡する。計測用のバインディングは `vulkan-diagnostics` でのみ追加する。準備済みの計画は Graph のハンドルを保持しない。

[再配置](ddgi.md#ddgi-candidates)は両経路とも128スレッドで評価する。ローカルサイズは準備時に照合し、静的な共有配列はパディング込みで16 KiB以内に収める。サブグループ幅には依存しない。要求の有無や候補評価の分岐をグループ全体で揃え、共有メモリの読み書きの間にバリアを置く。配置バッファの各スロットは最初から最後まで同じスレッドが書き込む。候補の採用は従来どおり別パスで行う。

1回の反復にレイの追跡を含む可視判定では、シェーダーにループ展開を抑える指示を付けた。[RTX 3060 の実測](../verification/ddgi.md#ddgi-portable)で特に SDF の負荷が下がった。命令の展開方法と効果はコンパイラーと GPU に依存する。判定や加算の順序はこの指示に依存しない。

## DDGI の非 RT 経路

[距離場による DDGI](ddgi.md#ddgi-sdf) は通常の Vulkan デバイス、Compute、既存の Storage Buffer と公開用の RGBA16F Storage Image を使う。SDF シェーダーは Ray Query 命令、AS ディスクリプタ、デバイスアドレスに依存しない。`supports_compute_layout` はパイプライン作成と同じ判定で記述子数、範囲、ローカルサイズ、Storage Image 形式を準備時に照合する。`PreparedDdgi::supports_layout_on` で公開画像の2次元寸法上限も照合する。別途、実メモリ予算、グラフ容量、プログラムとデバイスの所有を満たす必要がある。非対応とネイティブの失敗を区別する。

材質と距離場、剛体の姿勢表を1個の SSBO にまとめる。既存の world バインドと転送・読取りの依存を活用し、位置変更でリソースやパイプラインを作り直さない。姿勢転送を最初の参照より前に Graph へ記録し、次の使用までエクスポートして完了・世代を追跡する。広域履歴では最大144レイと方向選択の作業域を1点160レコードに収め、23,936点でも単一のレイ用バッファを128 MiB未満に保つ。シェーダーが読む上限は記述子範囲に対して検査し、不正なオフセットを参照しない。診断用カウンターは専用バイナリだけで有効にする。端末別の実測と未検証事項は[検証結果](../verification/ddgi.md#ddgi-sdf)に記載する。

[Sphere Tracing の歩進と交差判定](ddgi.md#ddgi-sdf)は同じワールド用 SSBO で実行する。密なセルの子区画の表は [距離場の生成時](asset-pipeline.md#asset-ddgi-sdf) に作り、ロード時に範囲を検査する。姿勢の転送で変わるのはローカル空間への変換だけで、表は不変。シェーダーは参照前にバッファの残量と子区画の範囲を確認し、不正なら未完了として扱う。全域を細分化すると空のセルの記憶量も増えるため、候補の多いセルに限定した。起動時に転送するバイト数は増えるが、フレーム中の転送、追加のリソース・同期、サブグループ機能は不要。費用と効果は [RTX 3060 の実測](../verification/ddgi.md#ddgi-sdf)を参照。

[SDF の分散更新](ddgi.md#sdf-update-schedule)では広域履歴の準備、領域集計、配置確定の 3 本の SPIR-V を選択する。照明は全方位 32 本と輝度配分 24 本。各段の集計は 1 ワークグループで行い、先頭スレッドが `clockState.zw` に太陽と環境光の前回の最大成分を記録する。初回は以前の値を読まない。追跡と積分は同じ観測フラグに従い、見送る場合は両方で作業領域の参照を省く。[実機検証](../verification/ddgi.md#ddgi-sdf-budget)

SDF の配置判定は各軸の格子点数を2で割って切り上げ、Z にカスケード数を掛けてディスパッチする。128スレッドの共有領域に方向別の交点と表面の可視判定を一時保存する。要求と候補の有無をグループで共有してから一様に分岐し、全員が同じバリアを通る。サブグループ幅に依存しない。配置先の決定と反映は従来の別ディスパッチを維持し、隣の候補を評価中に古いアトラスを書き換えない。分類の照合値はレイ用バッファを経て、積分時に対応する履歴の所有スレッドが書く。既存の Graph 依存関係内で完結し、追加のディスクリプタ、転送、CPU の GPU 完了待ちを必要としない。照明まで一律に再利用すると変化に追従できないため、照明と影の追跡は継続する。

## DDGI Ray Query のシーンと寿命

静的な不透明面の準備では `VulkanRuntime::build_opaque_ray_query_scene` が同じ Device、
キューと VMA を共有する一時的な実行枠に、頂点・連番の索引・1 件の配置を転送する。
有限値と要素数を入口で検査し、通常の Graph と加速構造プールで BLAS と TLAS を構築する。
完了を確認してから両方のハンドルと格納先を保持した `StaticRayQueryScene` を返す。
一時バッファと scratch は構築終了時に解放する。この同期処理はシーンの準備時だけに使う。
継続的な更新は予約済みのプールを用いる。

ウィンドウを伴う場合は `VulkanConfig::window_ray_query` を指定すると、`Runtime::for_window` が表示用に選んだアダプターで同じ拡張と機能を照合する。対応時だけデバイスと VMA のアドレス利用を有効にし、実際の結果を `ray_query_enabled()` で返す。非対応でも GPU の選択順は変えない。[残響の谷](../../examples/echoes-of-the-valley/docs/play.md#valley-ddgi)はこのデバイスで静的な加速構造を構築し、`WindowRenderer::prepare_scene_with_passes` で追加のプログラムと資源を再構成後も保持する。永続バッファの初期転送には `WindowRenderer::upload_buffer` の独立した Graph を使う。インデックスの検証用に転送元が保持されても描画とストリーミングの枠を占有しない。

標準カメラと DDGI を同じ GPU で実行する場合、`Runtime::try_new_vulkan_ray_query` が選択済みアダプターの Ray Query、加速構造、Buffer Device Address を確認して有効化する。対応しない場合には `None` を返す。準備時に同じキューで BLAS と TLAS を構築し、AS書込みから Compute の AS 読取りへバリアを置いて構築を完了する。追跡・再配置・受光のComputeシェーダーはset 0のbinding 15からTLASを読む。`PreparedDdgi::set_scene`は同じDevice・同じ材質レコード数の構築済みTLASを選ぶ。パイプラインはそのまま使う。各Graphパスは追加時のシーンを捕捉し、各dispatchの専有descriptor setにTLASを書き込む。Graphと実行中のdescriptor arenaがTLAS・BLAS・メモリの寿命を保証する。以前のGraphを再投入した場合も、そのGraphが捕捉したシーンを参照する。instance custom indexはメッシュの材質レコード開始位置で、これにBLAS内の三角形番号を加える。シーン作成者はこの和の上限と、構築後のAS書込みが同一キュー上のCompute読取りから可視であることを保証する。[KhronosのAS descriptor規約](https://docs.vulkan.org/refpages/latest/refpages/source/VkWriteDescriptorSetAccelerationStructureKHR.html)

実行時の [AS 管理](rendergraph.md#実行時のレイトレーシング用加速構造) では Ray Query デバイスだけで VMA のデバイスアドレスを有効にし、Graph の頂点・索引・配置バッファに構築入力の usage を付ける。転送やスキニング後の入力読み取りを AS build stage へ同期する。ビルドサイズと scratch のアラインメントを準備時に照会し、単一キューで共有する scratch の再利用、BLAS から TLAS、TLAS から Compute への可視性をメモリバリアで確立する。圧縮サイズは GPU がクエリをリセット、記録、コピーし、完了後にホストが読む。使用中の AS を上書きしない。

TLAS の入力は共有 BLAS でも配置ごとに行列・記録位置・マスク・デバイスアドレスを保つ。配置数の変化は再構築の条件に残す。同じ BLAS への参照は枠ごとに 1 本だけ TLAS が保持し、Graph と実行中の TLAS の最後の参照がなくなるまで BLAS を再利用しない。GPU バリアと完了条件は変えず、[CPU 記録と GPU 区間を分けて計測](../verification/lightmaps.md#as-manager)する。

管理下の DDGI は準備時にデバイスとヒット記録数の契約を保持し、TLAS の参照は記録範囲内でのみプログラムに設定する。準備時に TLAS が未設定でも Vulkan の binding 15 と DXR のルート SRV をレイ用レイアウトに含める。未設定のままの dispatch と異なるデバイス・記録数への切替は製品構成でも拒否する。記録済みの Graph と実行中の参照、AS のバリア、GPU 完了後の枠再利用は従来どおり維持する。破棄時には未確定の世代も取り消す。

固定 1 形状の記録では `ash` のスライス用ヘルパーが確保する一時配列を避ける。生の関数ポインタに有効な範囲構造体 1 個へのポインタを渡し、形状配列と両方をコマンド記録の終了まで保持する。`development-validation` を外した実機検査でも定常処理の確保回数を計測する。[実機検証](../verification/lightmaps.md#as-manager)

計測用の `OpaqueInstanceScenes` は平行移動する不透明メッシュを扱う。準備時に各メッシュのBLAS、最大個数に合わせたTLAS枠、入力・scratchバッファを確保する。一斉出現による個数変化にも対応するため、使用する枠で実数を指定してBUILDする。同じメッシュの全複製が同じ法線・材質レコードを共有する。CPU側のプローブ配置候補は初期形状を基準にする。`build_and_wait` はAS書込→読取バリアを記録し、構築フェンスが完了したシーンを返す計測向けの同期APIである。参照が残る枠への構築要求は即座にエラーを返す。枠数には実行中のフレームに加え、保持するGraphやバッファのアップロード元がGraphを参照する期間を含める。[実機計測](../verification/ddgi.md#ddgi-instance-descriptors)

ヒット材質の粗さ・金属度には既存の2つの vec4 の w 成分を使う。色の解釈は[DDGI の材質 ABI](ddgi.md#ddgi-material-response)に従う。固定・追従の両 compute program で同じ記録を読み、Graph のアクセス、ストライド、レイ予算、資源寿命を共有する。

平行光と局所光は既存のフレームバッファに格納し、太陽方向・照度と局所光の全レコードを収束判定の比較に含める。固定格子と追従格子は同じヘッダーを使う。追跡と受光で影レイを記録するときは、有限の原点、正規化方向、正の有効区間を使う。太陽の影はプローブの探索距離を越えた遮蔽物も対象とする。既存のGraph依存とTLASの寿命を使用する。[光源の入力契約](ddgi.md)

固定格子と追従格子では、再配置の候補評価、採用、照明レイ追跡、積分をGraph上で順に実行する。候補評価は同一世代の TLAS と前回のアトラスを読み、各スロットの提案を書き込む。採用パスが移動した点のタイルを失効させ、隣接点の再評価をアトミックに要求する。読み戻しやキュー待ちを挟まず、移動先で得た観測だけを新しい位置に公開する。配置用バッファはアトラスと同じ寿命を持ち、投入を取り消したGraphは次の更新に影響しない。[配置と資源の準備](ddgi.md#受光面の被覆による再配置)

フレームごとのレイ結果、照度と距離の履歴、受光点はサイズを指定したバッファ binding として Graph に宣言する。追跡後の積分、積分後の受光、公開用 RGBA16F ストレージ画像への書込みとラスターパスでのサンプリング、別 Graph での読み戻し、次フレームの上書きの各依存を既存の lowering が処理する。履歴はゼロ初期化の上で import/export し、投入後の revision を次フレームで取得する。動くシーンの AS 更新や複数キューでの所有権移動には別の資源宣言が必要になる。[評価条件](ddgi.md#lucy-evaluation)

カメラ追従時は、フレーム入力にセルの失効フラグと更新対象の双方向対応表を加える。同一バッファの全体を追跡系の SSBO、ヘッダを受光・公開時の UBO として宣言する。準備パスは履歴 SSBO の失効・配置を書き、追跡が読んでコンパクトなレイ列を書き、積分が選択した物理セルに書き戻す。積分シェーダーは逆引きも照合し、外部から任意のバッファが渡されても複数ワークグループが同じテクセルへ同時に書けないようにしている。各パス間、次フレーム、公開後のラスターパスの同期は Graph に宣言したアクセスから導出する。

[広域履歴](ddgi.md#regional-history)では準備パスが前回の収束状態を読み、レイバッファの先頭に物理スロット当たり8バイトの選択情報を書く。選択パスはその連続領域を読み、収束状態の段別ヘッダを更新する。`clockState` の先頭は経過秒、残る3語はα下限と割当境界に使う。配置確定パスが各スロットに結果を反映し、失効時には履歴ごと消去する。Graphに準備時の書込み、選択時の読取り、追跡時の上書きと収束状態の依存を宣言する。更新プログラム列にもこの順序と追加のSSBO binding計3個を反映する。従来の8パスと同じキューで、CPU待ちや新しいバッファは増やさない。レイバッファは更新枠当たり8192バイトの合計と選択情報の大きい方を確保する。

選択は段ごと、追跡は更新する点ごとに128スレッドのワークグループを使う。サブグループ幅に依存しない。追跡の幅はRTX 3060で96と128を比較し、追加レイが集中する点灯時の時間を優先した。他機種での最適値は未確認。積分の共有ビット集合には整数のアトミック操作とワークグループ内のバリアを使う。タイル境界のコピーは各書込み先を単一のスレッドに割り当て、同じdispatchのSSBO書込みを別スレッドから読み返す必要をなくした。[広域更新の実測](../verification/ddgi.md#ddgi-sunfast)

広域履歴の積分では、照度の方向ごとに既存のレイ走査で重み付き輝度の最大値を求め、RGB積算値から求めた合計輝度と比較する。[局所の履歴更新の補正](../verification/ddgi.md#ddgi-local-history)は同じスレッドで行い、履歴の配置、ディスクリプタ、パス間の同期、共有メモリの容量は変えない。

固定・追従・適応モードの GLSL から `python xtask/shaders/build_ddgi.py` で SPIR-V を再生成・検証し、レビュー済みハッシュと照合する。共通モードでは同時に DXIL と WGSL を生成する。[ツールと手順](../development/testing.md#ddgi-portable)を参照。Ray Query は Vulkan 1.2、配置初期化・積分・公開・収束集約・更新先選択は Vulkan 1.1 の SPIR-V を使う。変更をレビューした後に `--update-manifest` でハッシュを更新する。適応更新は配置後に探索レイ、変化の平滑化、動的領域の集約、静的な連鎖、動的方向の選択と追跡、公開タイルへの変換を別々の Graph dispatch で実行する。同一の方向テクセルを複数レーンが更新できるため、観測数ワードの上位ビットを32ビット比較交換で取得し、同じ観測のFP32成分をまとめて更新する。共有SSBOにはcoherentを指定し、取得後と解放前にバッファのメモリバリアを置く。取得したレーンは再試行の分岐に戻る前に必ずロックを解放する。前回確定したガイド用輝度と公開タイルは追跡中に書き換えない。状態バッファの寿命は照度アトラスに揃え、Graph の read/write 宣言から GPU 内の可視性を確立する。[更新方式と制約](ddgi.md#adaptive-ddgi)・[静的チェーンの測定](../verification/adgi.md#ddgi-static180)

広域履歴で全点を更新できる段はフレーム入力の `nearRing.w` / `farRing.w` に間引き許可を記す。準備パスは選択情報の空きビットに有効点の形状が安定したかを記録する。選択パスは既存の走査で安定点を数え、ワークグループ共有の集計値を1語追加して[段ごとの追加レイ枠](ddgi.md#regional-history)を求める。配置確定時に、各点の `schedule.x` に今回の処理を書く。追跡・積分はワークグループ内で同じ分岐を選ぶ。

| 値 | 追跡と積分 |
|---|---|
| 0 | 再配置・スクロールなどの初回。分類から開始し、照明は通常の56本を使う。 |
| 56、112 | 固定32方向を調べる。従来どおり有効な点は照明も観測し、両タイルを更新する。 |
| −56、−112 | 有効な点の照明だけを観測する。追跡はレイの書込み開始位置を32本分進め、積分は未記入の先頭32本を読まない。分類結果・固定距離・距離タイルは境界を含めて保持する。 |
| −1 | 両パスともレイを参照せず、バリアの前に終了する。 |

`schedule.z` は直近の観測フレームで、照明だけの更新でも進む。無効点は照明の有効フラグを消しておき、前フレームの有効な観測だけを集計する。`schedule.w` は分類時の連続一致回数で、照明だけの更新では進まない。前回観測と今回の間に分類予定のフレームを通過した場合、今回必ず分類する。フレーム番号が飛んでも分類を先送りし続けない。

固定32本の距離は既存の短期平均の先頭32個のw成分に保持する。各距離を読み書きするレーンはその短期平均のRGBを更新するレーンと同じである。固定レイと照度方向の対応は保存場所を共有するためだけに使う。バッファ容量、Graphのアクセス、dispatch数とキュー間同期の要件は変わらない。追加のCPU判定は段ごとの更新枠と点数の比較だけで、フレーム内の新しい確保や読み戻しを必要としない。[点消灯後の更新費用](../verification/ddgi.md#ddgi-sunfast)

<a id="ddgi-rough-reflections"></a>

### DDGIの方向別放射輝度の格納と同期

[粗い鏡面反射](ddgi.md#ddgi-rough-reflections)を選択したときだけ積分と公開のシェーダーを切り替える。永続アトラスの各点の距離タイルは16×16個の FP32 vec4 を持つ。距離モーメントと近接判定に xyz を使い、残る256個の w を RGB の加重和と重みの4面（各64方向）に使う。再配置・スロット再利用時は通常のタイルと共に消去する。設定変更時は準備からやり直し、異なるレイアウトで履歴を共有しない。

積分では物理スロットごとに1ワークグループが旧履歴を読み、64個の vec4 を共有メモリに置く。`memoryBarrierBuffer()` と `barrier()` を全スレッドが通過してから上書きする。距離の内部と折り返し境界の各書込み先には単独の所有者があり、各々が書込み先固有の w を合成する。照明だけを更新する場合は w だけを書き換える。別のワークグループが読むのは後続の公開パスで、既存の Graph の依存と寿命を維持する。

公開先は幅2048の RGBA16F 画像。段数と追従のフラグに、方向別反射なら4、上半球からの天空光なら8を加える。ヘッダと状態に続く照度8×8・距離16×16のタイル群の後に、方向別反射では各点10×10（内部8×8と折り返し境界）の放射輝度を論理順に並べる。1行に204点入り、RGB と有効率を同時に線形補間する。23,936点では高さ3,756から4,936となり、画像1枚の論理容量が18.44 MiB増える。レイ数、永続バッファ容量、Graphのパス数、ディスクリプタ数、CPU待ちの追加はない。

どちらの公開方式も論理プローブごとに8×8の1グループを起動する。格子作成時の制限により、X方向は1段で最大65,535、2段で最大65,534グループ。各スレッドは有効点の照度1個と距離4個を読み、方向別反射では同じ読取りから放射輝度を復元する。無効点は状態を出力し、タイルをゼロにする。方向別反射では有効・無効にかかわらず全スレッドが共有メモリのバリアを通って折り返し境界を埋める。

公開パスは `StorageImageWrite` で画像の全域を定義する。状態領域の末尾、各行の右端、各タイル群の最終行の未使用タイルを別々に全スレッドで分担し、総スレッド数おきにゼロを書く。固定の起動数に対して入力の点数や画像寸法が合わない場合は全域をゼロにする。前フレームの描画と画像を共有する差分更新には、読取りの完了管理と新規・再利用スロットの初期化が必要になるため、現状は毎回全域を書き出す。[測定範囲と残る制約](../verification/ddgi.md#ddgi-rough-reflections)

## オフラインの拡散照明ベイク

表面ベイカーは既存の同期 Ray Query 実行器に専用の拡散輸送カーネルを渡す。不透明三角形の BLAS 順序とシーンバッファのレコード順序を揃え、1ワークグループの読み戻しを直接光と間接光の2レコードに割り当てる。信頼する SPIR-V とシーン ABI の対応はベイカー内部で保証し、GPU 資源とコマンドの寿命は実行器が所有する。[表面ベイクの設計](lightmap-baker.md)・[実機検証](../verification/lightmaps.md#cycles-lightmap-reference)

Ray Query の輸送シーンは structured buffer に格納し、三角形数と不透明三角形数をヘッダー内の uint32 ビット列で渡す。構築前にストレージバッファの範囲、加速構造の上限、各バッファのサイズ制限を照合する。これにより全域の遮蔽物を保って照明を積分できる。テクスチャ経由のソフトウェア探索は従来の浮動小数点ヘッダーを使う。[全域ベイクの時間と画像差](../verification/current.md)。

表面カーネルは拡散光を出力する。空の方向別可視性は `attach-budget` と一括実行の共通処理が、同じ元形状に対する 24 方向の可視性判定から作成する。密度の選択には `SceneBaker` での補間誤差の測定を使える。

反射配置では候補箱内の受光点をバッチ化し、Vulkan Ray Query で受光点からキャプチャまでの遮蔽と角度方向4点の深度を求める。1バッチの先頭レコードはキャプチャ原点で、残りの最大8,191レコードは受光点と法線。各ワークグループは自分の2個の vec4 のみに書き込み、ホストバリアとフェンス完了を経て読み戻す。CPU は深度バイアスと補間重み、候補の利得と採否を従来の順序で評価する。配置中は BLAS・TLAS を再利用し、終了時に検証レポートを確認する。[Sponza の配置と照度グリッドの実測](../verification/lighting.md#sponza-placement-grid-cost)

反射キャプチャは同じ同期 Ray Query 実行器にシーンを一度転送し、全キャプチャで BLAS・TLAS を共有する。1ワークグループが経緯度マップの1画素を担当し、8レーンの放射輝度をサンプル順に加算する。初回ヒット距離はボックス対角長を上限とする。入力は32バイト、出力は32バイトの既存バッチ契約で、先頭の vec4 に RGB と深度を格納する。GPU 書き込みからホスト読み取りへのバリアとフェンス完了を経て読み戻し、CPU で粗さフィルタと BC6H 符号化を行う。クッカーの auto は初期化できない環境で CPU に戻り、GPU 実行中のエラーは呼び出し元に返す。[Sponza 実測](../verification/lighting.md#sponza-reflection-ray-query)

`sashiko-lighting/shaders/` はプローブ L1・L2 と反射・可視性・フィルム用 HLSL、SPIR-V・DXIL と反射情報を所有する。表面の光輸送は `sashiko-lightmap-bake/shaders/` にある Vulkan Ray Query カーネルが担う。[再生成と照合](../development/shaders.md#bake-shaders)

`sashiko-lighting` は両バックエンド共通の管理下 Compute を使用する。読み取り専用のシーン・BVH は完全な RGBA32F 画像ビューに一度アップロードし、各バッチの受光点と出力には範囲指定した別バッファを使う。1 グループが 1 個の受光点と最大 2 条件を処理する。3 条件以上は同じシーン画像を保持して時刻を 2 個ずつ dispatch し、固定長の応答を CPU 側で一つのアトラスに格納する。Graph に upload・dispatch・readback を宣言し、転送と計算の同期を通常の lowering に任せる。CPU が結果を読む前と、アップロードした入力を再利用する前に完了を確認する。ベイク終了時に検証レポートを確認する。これはオフライン処理で、描画中の待機やネイティブ資源作成を追加しない。[標準昼景の測光](../verification/scenes.md#standard-daylight)

プローブの SH 次数をベイク開始時に選び、同じ HLSL から生成した L1・L2 の Compute と、それぞれに対応するバッファ範囲・dispatch 契約を組にする。1 受光点・最大 2 条件の出力は、可視距離を含めて L1 が 160 バイト、L2 が 320 バイト。描画シェーダーはアトラスのタグから係数数を選ぶ。HDR 環境のプローブ輸送は CPU と同じ全球・天空の混合 PDF を使い、各シナリオで実際に追跡した方向に SH を射影する。既存の画像 binding、キュー同期、画像寿命の契約を使う。[形式と補間](implementation-policy.md)・[次数別の検証](../verification/lighting.md#probe-sh-order)

オフライン材質はベース色・ORM・放射輝度の各スロットで個別のサンプラーを指定する。CPU、Compute、Ray Query はベイク入力画像の mip 0 を拡大フィルターでサンプルする。受光面のカットアウトと遮蔽判定も同じベース色の alpha を使う。GPU は既存の読取専用シーンに各マップの U/V アドレスとフィルターを格納し、計算シェーダーで画素を取得する。Bistro cook はベイク入力として最大辺 128 以下になる最初の原本 mip を用意し、この縮小条件を cook レシピへ記録する。

### オフラインのフィルム被覆率

`scene-film` の被覆率撮影は同じベイク用 Vulkan device と同期キューを使う。原形状の頂点・UV・index・線形アルファを転送し、共有メッシュごとに1個の indexed BLAS、全配置を収める1個の TLAS を構築する。各 instance は元の配置変換とプリミティブIDを持つ。マスクを持つ面は候補交点の重心座標で原寸のアルファを補間する。不透明な配置は Vulkan の `FORCE_OPAQUE` を使い、マスクを読む処理を省く。

BLAS のビルド前に入力バッファの転送を同期し、TLAS のビルドと探索で使用する BLAS を完了まで保持する。バッチごとにフェンスを待ち、結果をCPUへ公開する。これは独立したオフライン撮影で、ウィンドウの通常フレームには組み込まない。

静止画の放射輝度を求める場合は、同じ BLAS・TLAS 構築経路に法線、元解像度の物理材質と等面積 HDR 光源を渡す。空の輝度で方向を選ぶサンプルと、材質の反射・透過で方向を選ぶサンプルを、それぞれの立体角に対する確率密度で重み付けする。空の累積分布には原寸のテクセルを使い、ストレージバッファの範囲を超える場合に限り等立体角の区画へ集約する。アルファは一次レイ、影、間接光の候補交点で評価する。材質には RGB の拡散反射・透過、変位による法線、誘電体の反射・屈折、GGX と拡散下地によるコーティング近似を使う。最大散乱回数は5回。

1ワークグループが1画素の最大64個の開口・フィルターサンプルを積算する。区画の原点を元フィルムの画素に戻して乱数とレイを生成するため、クロップしてもサンプリング座標は同じになる。dispatch ごとに計算書き込みからホスト読み出しを同期し、フェンス完了後に部分和を読み戻す。CPU は部分和を倍精度で合算し、ISO と白色点を最後に一度適用する。参照画像は比較ツールだけが読み込む。

## 実装境界

`crates/sashiko-renderer-core`の`vulkan` feature配下に、初期化、診断、VMAによるbuffer／image所有、
単一キューのcopy・Compute・Dynamic Rendering、投入・完了管理、資源再利用を実装する。
ashはVulkanローダーを実行時に読み込み、通常のCPUライブラリビルドへSDK依存を広げない。
CPUのテスト・benchmark用依存が要求するツールは開発手順で分けて管理する。

ネイティブ型を使う公開境界を、ホストDevice・テクスチャを受け渡すVulkan専用APIに限定する。
未使用の公開RHI、汎用encoder、Backend traitを先に固定しない。
公開Graph APIはGPU非依存で、Vulkanの実行は`VulkanRuntime`から明示的に開始する。
管理下Compute、順序付きRasterと深度、表示用のsampled image描画を扱う。
Graphの宣言・producer・範囲・culling・import/exportは[RenderGraphの契約](rendergraph.md)を参照する。
Windows表示は`vulkan,presentation`で追加する。`presentation`単独ではbackendを選ばない。
利用側のレビュー済みCompute shaderは静的descriptorまたはロードしたバイナリとABIのunsafe取込で扱う。
Deviceで機能を有効にしていることと、その機能を使う処理が実装済みであることを区別する。

これは現行実装の境界であり、基盤の維持義務ではない。
[B0の基盤比較](implementation-policy.md#foundation-selection)ではnativeの低レベル所有・同期・退役・WSIを再利用し、
上位の固定Program/Operationを一般ownedパスへ置換する方針を採用した。
B1で資源用途・format・bindingを拡張するときも、同期・GPU寿命・native失敗等の必要な保証と移行時の検証を明示する。
以下は現在の実装済み契約である。レビュー済みRaster/Computeと、未信頼shader/encoderを区別する。

Graphのnative実行は次の責務に分ける。公開APIや汎用backend traitを増やす分割ではない。

| 内部module | 所有する責務 |
|---|---|
| `graph.rs` | 登録・世代・cache、import/export、投入の受理と公開状態 |
| `resources.rs` / `error.rs` | Graphに依存しない物理buffer/image/viewのVMA所有・破棄とnative実行エラー |
| `graph/work.rs` | 不変の準備operand、staging、必要な依存の計画 |
| `graph/work/record.rs` | native記録、投入受理・退役時のpayload処理 |
| `graph/work/diagnostics.rs` | `graph-diagnostics`だけで生成するlowering dump |
| `program.rs` / `program/creation.rs` | 管理下Programとattachment構成の不変pipeline、ABI/能力保証、作成と部分失敗RAII |
| `program/bindings.rs` / `program/record.rs` | inlineの容量付きdescriptor pool/cache/leaseと、分離したnative記録 |
| `presentation/` | native Surface/Swapchain/slot/acquire guard/Program/命令の所有・操作 |
| `graph/presentation/` | canonicalなsource状態とlease、Presenterの公開操作とruntimeの接続 |

記録の子moduleは準備operandへprivateにアクセスする。テストのためだけにfieldを公開せず、
資源の所有者を分散させない。記録から退役までのlease・実Fenceによる完了・失敗時の保持は同じ契約を使う。

<a id="host-textures"></a>

### ホストが所有する画像

すでに Vulkan を初期化したエンジンは `Runtime::from_vulkan_device` に元の instance・physical device・device・queue、
それらを保持する `Arc` と、ホストが同じ queue の操作に使う `Arc<Mutex<()>>` を渡す。
Renderer は同じ device に自身の VMA と実行資源を用意し、最後の GPU 利用者までホストの所有者を保持する。
ホスト側の device・instance の破棄はその所有者が行う。外部画像は Runtime 作成前に確保したものも登録できる。
明示した instance API、timelineSemaphore、synchronization2、dynamicRendering とキューの実能力を照合し、
multiDrawIndirect と textureCompressionBC はホストが有効化を申告した場合だけ使う。Vulkan は論理 device の有効化済み feature を再照会できないため、
実際の作成設定と申告値の対応は unsafe 境界でホストが保証する。

ホストは `sampler_budget` の個数を Renderer 用に確保し、他の allocator と合わせて
`maxMemoryAllocationCount` を守る。初期化・working set の変更では新旧資源が同時に存在する。
queue のロックは CPU の排他制御を担い、画像の GPU アクセスとメモリ可視性は以下の受け渡し契約に従う。
既存 instance の layer 設定と診断 callback はホストが管理する。共通 API の `VulkanConfig.validation` は
`Disabled` に設定し、ホストのログで実効設定と診断数を検証する。診断機能付きビルドは
オブジェクト名とラベルに使う `VK_EXT_debug_utils` を既存 instance に必要とする。
Windows 表示に使う場合は `VulkanHostDevice::presentation_slots` に追加の実行枠を指定し、
同フィールドに記載した WSI 拡張と swapchainMaintenance1 の有効化を保証する。
各ウィンドウの取り付け時には実際の surface と queue の対応を確認する。

`VulkanRuntime::external_device` はInstance・Device・loaderを保持する。`image_create_info(desc)` で、実Device上で必要なformat・tiling・sample数・usageを確認できる。ホストは対応する単一layerの2D画像、bind済みmemory、両方の寿命を保証する `Arc` を渡す。ホストのDropでVulkanを呼ぶ場合、そのownerにもDeviceを保持する。Vulkanは既存のVkImageから作成時の全属性を照会できないため、`register_external_image` のunsafe契約で実際の属性との一致を保証する。Rendererは利用するviewだけを作成・破棄し、ホストの画像をVMAの所有物として解放しない。

初回の `VulkanImageState::DISCARD` は内容を破棄する。既存内容を読むときは全subresourceの現在のlayoutと、全mipのtexelが定義済みであることを伝える。同一queueのhost submissionには `with_queue` を使う。別queueから渡す場合は、先行GPUアクセスの完了・可視性と、必要なqueue family release/acquireをホスト側で確立する。登録・返却はCPUの変更境界で、待機やGPU命令を発行しない。返却後の最初のbarrierは返却されたlayoutと、先行アクセスを覆うALL_COMMANDS / MEMORY_READ | MEMORY_WRITEを起点にする。別Deviceとの共有には外部memory・semaphoreとOSハンドルの専用契約が必要になる。[Vulkanの同期とqueue family ownership](https://docs.vulkan.org/spec/latest/chapters/synchronization.html)

## Instance・Device・キュー

InstanceとVMAが要求するAPIはVulkan 1.3とする。
初期化前にAPI、Layer、extension、物理デバイスの能力を照会する。
取得できた不足条件をまとめ、照会失敗で不明な条件を不足と決めつけない。
エラーには操作と元の原因を残す。
要求extensionはC文字列の内容で重複除去・整列してからFFI用pointerへ変換する。
同名でも保存場所が異なり得るため、pointerの数値を名前の同一性や順序に使わない。

物理デバイスにはAPI variant 0のVulkan 1.3以上、Graphics＋Compute対応キュー、
`timelineSemaphore`、`synchronization2`、`dynamicRendering`を要求する。
対応確認とDevice作成用のfeature構造体を分け、必要な3 featureを有効化する。
Indexed Indirect Drawでは、照会で対応した場合に `multiDrawIndirect` を追加で有効化する。
対応時は実Deviceの `maxDrawIndirectCount`、非対応時は1をコマンド数上限とする。
引数bufferにINDIRECT_BUFFER用途を持たせ、Computeの書き込みからDRAW_INDIRECT／INDIRECT_COMMAND_READへ同期する。
異なるメッシュのインスタンス数をGPUで決める場合、準備済みの `IndexedInstanceBatch` にジオメトリと範囲、インスタンス上限を登録する。Computeが件数を上限に収め、20バイトずつ連続したコマンドを書き込む。各描画は対応するジオメトリとバイトオフセットを一緒に保持する。
初期化で取得した不変な`VkPhysicalDeviceLimits`をDevice所有者に保持し、画像/Program作成でも再利用する。
実際のformat/type/usage/extentの対応確認とnative作成失敗は別に処理する。

オフラインの静的照度ベイクでは専用 Device を用意し、`VK_KHR_acceleration_structure`、`VK_KHR_ray_query`、`VK_KHR_deferred_host_operations` と buffer device address・acceleration structure・ray query の各 feature を確認して有効にする。コンピュートシェーダーから 1 個の TLAS と BLAS を参照する。BLAS 内の不透明面とアルファマスク面は別 geometry とし、マスク面の候補交点で材質テクスチャと cutoff を評価する。影レイは最初の遮蔽物、反射レイは最近接交点を使う。非対応機では Compute BVH を選択できる。

ベイク用バッファは Device を保持する VMA allocator が所有する。ビルド用 scratch のサイズと整列を Device から取得し、ビルド後の依存関係を barrier で表す。キューをロックして submit し、fence の完了後に readback の invalidate、入力の再利用、資源の破棄を行う。タイムスタンプの有効ビットと period は対象キューと Device の値を使う。単一キューの同期投入で Bistro の目標を達成したため、複数バッチの非同期投入は採用していない。[Khronos の Ray Query サンプル](https://docs.vulkan.org/samples/latest/samples/extensions/ray_queries/README.html)

表面ベイクの任意計測では、単一キューの同期投入を保ったまま、GPUタイムスタンプ、ホストの記録・投入、フェンス待ち、受光点の転送を計測する。同じ工程内で前のフェンスから復帰して次の投入を始めるまでの区間はCPU準備を含む。Sponzaの密度選定は予備バッチを最大8,192点とした。Bistro先頭ページで最も長かったCPU側の三角形探索を次の検証対象とする。

適合候補は専用GPU、内蔵GPU、仮想GPU、その他、CPU型の順で自動選択し、同順位は列挙順とする。
CPU型も最後の候補として利用できるが、その選択をログに残す。
実GPU受入試験はCPU型の成功で代替しない。
選択後のDevice作成失敗は、そのデバイスと原因を報告して停止し、別候補へ自動再試行しない。
これにより、能力不足による除外と実行時の作成失敗を混同しない。

最初の適合queue familyからindex 0のキューを1本取得する。
family番号を固定せず、共有Queueのホスト操作はDevice所有のロックで直列化する。
複数キューの割当・同期・所有権移譲・寿命管理を必要になる前に増やさず、
現在の単一キューを基準として後続の実処理を比較する。

Windows表示の初期化はInstance→Win32 Surface→実Surface対応adapter/queue→Deviceの順とする。
同じGraphics＋Compute queueでpresentできる候補だけを採用し、別present familyは対応外として診断する。
Presentationのみswapchain、EXT swapchain maintenance1とその依存拡張・featureを要求する。
固定ashで利用できるEXT版を選び、headlessの必要拡張・featureは増やさない。

作成したnative資源は直ちに所有型へ収め、後続の命名や情報照会が失敗しても解放する。
DeviceはInstanceを所有し、InstanceはEntryと診断状態を維持する。
messengerはInstanceより先に破棄し、Instanceの作成・破棄中もcallbackを受け取れる寿命を保つ。
debug_utilsのDevice用関数テーブルは一度保持し、Queueも作成時に一度だけ命名する。

## 検証と診断

製品・開発・性能・障害調査の分類は[検証方針](../development/validation-policy.md)に従う。
製品構成は既定feature空からbackendだけを選び、Validation Layersと診断拡張へ依存しない。
最適化と独立した`development-validation`は、Graphの追加再検査と`vulkan-diagnostics`を有効にする。

`development-validation`ありの既定`ValidationMode::Required`はValidation Layer、debug_utils、layer_settingsを要求し、
core validationを維持したままSynchronization Validationを追加するよう指定する。
受入試験ではレイヤー起動情報を確認し、外部設定で検証を無効にした成功を受け入れない。

上記featureなしの既定は`ValidationMode::Disabled`で、Layerとlayer_settingsを要求しない。
`vulkan-diagnostics`は単独でも選択でき、native Layer要求とは別にdebug_utils・命名・label・monitorを追加する。
offではそれらの専用構築・保持をコンパイル除外し、明示`Required`は対応できない要求として拒否する。
releaseかどうかでこの選択を変えない。外部loader設定によるLayer注入は別の確認事項であり、
診断を組み込まない実行から「Layerが存在しなかった」と断定しない。
Graph入力の保証・同期・寿命・容量・native失敗は維持する。
[適用と残る保証処理](../development/validation-policy.md#current)を参照する。

`tracing`のsubscriber・出力先・表示レベルは利用側が設定する。
ライブラリはglobal subscriberを設置せず、初期化時の`Dispatch`を保持して別スレッドのcallbackにも使う。
GENERAL／VALIDATION／PERFORMANCEの全重要度を受信し、ログフィルターとは独立してwarning/errorとcallback失敗を数える。
最初のwarning／error 128件を保持し、保持できなかった問題メッセージの件数も示す。
直近64件の全severity履歴と総受信数はprivateな受入観測用としてtest構成だけで保持する。

callbackは文字列を所有データへコピーし、集計ロックを解放してからsubscriberを呼ぶ。
callbackとsubscriberからVulkanへ再入しない。panicはFFI内に封じ、常に`VK_FALSE`を返す。
subscriberがpanicした後は外部ログ転送を停止し、集計を続ける。
破棄時にもpanicし得るpanic payloadは、この異常経路では保持する。

実Vulkan受入試験は終了後までwarning、error、callback内部失敗のゼロを要求する。
例外は個別に根拠を記録した確認済み誤検出だけで、現在の例外はない。
転送ごとの詳細はdebug、初期化情報と異常は通常の診断へ記録し、
object名・command label・Fenceを調査時の対応づけに使う。

公開`ValidationMonitor`は診断状態だけを保持し、Instance・Deviceの寿命は延ばさない。
native所有者を破棄した後にも、警告・エラー・callback失敗と問題原文を確認できる。
Layer起動状態は直近messageとは別にdistinct原文を最大8件保持し、overflowも報告する。
固定SDKの認識できる一貫した起動報告だけからCore／SyncValの実効設定を判断する。
欠落、未知形式、矛盾、切断、overflowは未確認として扱う。
Disabledを要求した際の起動報告の不在から、外部Layer注入が絶対にないとは断定しない。
`is_clean()`の件数ゼロと、実際に検証が有効だった証明も別の条件である。
`device_info()`はadapter・API・driver情報の所有値を返し、vendor固有のdriver versionを
Vulkan API versionの形式として誤decodeしない。

## メモリ所有とCPUアクセス

standaloneなwhole-buffer/image transferとbatchは現在test/性能参照経路である。
その専用資源型・初期化metadata・planは通常libraryへコンパイルしない。
本番Graphの物理資源、共有staging、実行pool、退役・readback所有は引き続き通常経路に残す。
参照batchでもprivate builderの保証済みleaseを再走査する独立診断だけを開発構成へ分け、
正常なFence完了後に初期化範囲のunionを一度移す。native記録後には不要なcopy operandを解放する。

VMAの既定pool・メモリタイプ選択・suballocationを利用する。
物理メモリの割り当てアルゴリズムや、用途のないcustom poolを独自実装しない。
`MemoryOwner`はVMAをDeviceより先に破棄し、Deviceはその後でInstanceを解放する。

buffer／imageとAllocationの組は単独所有し、`Arc<MemoryOwner>`で依存の寿命を保持する。
Allocatorの操作用ハンドルを先に破棄しても資源を無効にしない。
`mem::forget`でも所有者への参照が残り、未解放Allocationの下でVMAだけを破棄しない。
この参照共有自体はGPU完了を保証しない。

通常のbuffer用途は次の3種類である。

| 用途 | Vulkan usage | VMAの選択 | CPUアクセス |
|---|---|---|---|
| Upload | transfer source | AutoPreferHost、sequential write | write |
| DeviceTransfer | transfer source／destination | AutoPreferDevice | 不可 |
| Readback | transfer destination | AutoPreferHost、random access | read／write |

CPU APIは渡されたバイト列をコピーする`write`／`read`とし、mapped pointerを返さない。
bufferの要求sizeを基準に範囲・加算・変換を検証し、Allocationの余白を利用可能領域とみなさない。
転送用・共有staging・GraphのbufferはVulkan 1.3の`maxBufferSize`も照会し、
上限を超えるsizeをVMAへ渡す前に拒否する。CPUアドレス空間の上限やnative OOMとは区別する。
全面ゼロ埋めの代わりに確立済み範囲を追跡し、穴を含むreadを拒否する。
write失敗時に旧内容へ戻る保証は設けない。

成功したmapはguardで管理し、失敗やunwind時もunmapする。
非coherentメモリではwrite後のflushとread前のinvalidateを行い、coherentなら省略する。
VMAへはAllocation先頭からの相対offsetを渡し、cache範囲の丸めを任せる。
invalidate失敗時にCPU出力を書き換えない。

共有Upload bufferはVMAの常時mapを使い、コピーと必要なflushを維持する。
Readbackはscoped map・invalidate・copyとする。
VMAのmap／unmap呼び出しを、毎回必ずnative mappingを作り直す処理とはみなさない。

## 画像とcopyの範囲

論理Graphは`ImageDesc::mip_levels`/`array_layers`とsubresource ViewをCPUで計画する。
native画像の形状と用途は[共通の対応範囲](rendergraph.md#対応範囲と処理の境界)に従う。
owned attachment passとRasterは、実Deviceの上限内でMRT・1×／4×・color resolveをDynamic Renderingへlowerする。
Load/Clear/DiscardとStore/Discardを保持し、未対応なlive構成は記録・投入前に拒否する。
cache keyはbase extent、format、mip数、sample数を区別する。culledな枝の資源は取得しない。

既存の転送試験用`VulkanImage`はRGBA8_UNORM、2D、optimal tiling、mip・layer・sample各1、
transfer source／destination、EXCLUSIVE共有、初期layout UNDEFINEDに限定する。
作成時に実際のformat・type・tiling・usage・flagsで能力を照会し、返された上限を確認する。
optimal imageの必要メモリ量をpacked pixel byte数から推定せず、native作成時のOOMも扱う。

画像転送は全体をR・G・B・A各1 byte、左から右、行順の隙間のない列として扱う。
byte数は`幅 × 高さ × 4`をchecked計算する。色変換やファイル形式への変換は行わない。
バッチは共有buffer内のoffsetを使えるが、画像の部分領域、行間の余白、複数mip・layerは扱わない。

buffer copyは範囲と初期化状態を確認し、同一bufferの重複するsource／destinationを拒否する。
copyのoffsetは4-byte境界、sizeは非ゼロを要求する。
upload-only、readback-only、複数copyの一括投入、同一バッチ内の再書き込みに対応する。
既存の転送payloadは画像のlayoutと初期化状態を記録時に先取りせず、実Fence完了後に確定する。
そのCOPY専用計画と、下記のGraphの予定／完了状態は別の実行契約である。

GraphのRGBA8_UNORM画像はtransfer source／destination、storage、sampled、color attachmentの
固定usage組を持つ。RGBA16Fはtransfer source／destination、storage、sampled、color attachment、
D32_SFLOATはdepth attachment、sampled、transfer source／destinationを持つ。
public GraphのD32 uploadは受け付けず、ここでのusageは実装した同期・転送と再利用の能力条件を表す。
RGBA8 sRGB、RGBA32FとBC1/BC3/BC5/BC6H/BC7画像はsampledとtransfer source／destinationのusageを使う。
Deviceが対応する場合にコアfeatureの [textureCompressionBC](https://docs.vulkan.org/spec/latest/chapters/features.html#features-textureCompressionBC)
を有効化し、BC画像を準備する際にこのfeatureと実format/usageの能力を確認する。
sRGB形式のRGBはfilterの前にnativeでデコードし、alphaはそのまま扱う。
2D・optimal tiling・1 layerとし、実際のusage組の能力とextent、mip数、sample数、
framebuffer／viewport上限を照会する。4×画像はattachment用のusageを選び、Graph画像はallocationとImageViewを一緒に保持する。
固定usageはexport後に対応操作へ再importできるようにするためであり、
usage削減による最適化や、未確認GPUでの対応を主張しない。

mip chain uploadはmip0から順のpacked texel列またはBCブロック列を受け、各levelの論理texel extent・byte offsetを
`VkBufferImageCopy`へ写像する。全chainのbyte数を照合し、copyした全mipを初期化する。
矩形転送は選択したmip・texel offset・extentを `VkBufferImageCopy` と `VkImageCopy` へ渡す。
readbackはmip数1。任意のmipは対応する1-mip画像へ矩形copyして読み戻せる。
同期は画像単位のstate/layoutを保持し、barrierは全chainを対象とする。内容の有効性はmipごとに追跡する。
矩形の周囲を保持する場合はそのmipのproducerを要求し、mip全域の上書きは以前のproducerへの依存を増やさない。
D3D12は矩形のblock行だけを配置する。row pitchを256 byte、開始offsetを512 byteに揃え、`CopyTextureRegion` に位置を渡す。
[画像転送の仕様](https://docs.vulkan.org/spec/latest/chapters/copies.html)・[D3D12の配置条件](https://learn.microsoft.com/en-us/windows/win32/direct3d12/upload-and-readback-of-texture-data)
sampled View は準備時に全連続 mip 範囲を作成する。N 段の画像では N(N+1)/2 個で、1 段なら従来どおり 1 個になる。
部分常駐時に初期化済み範囲の任意の組を通常フレームで選べる。範囲長と先頭レベルから準備済み表を直接参照する。
これは部分範囲の描画に要る機能上の選択で、長い mip chain の準備時間と native View 数が増える。必要範囲を資源クラスの準備引数で列挙する方式は、その費用が問題になる場合の候補である。
Graphは選択範囲の全mipをread footprintへ含め、未初期化levelをfilter設定で隠さない。
linear filteringに必要な実format featureも確認する。

初回のnative画像layout遷移には、先行COPYを待つexecution依存を置く。
未使用画像のUNDEFINEDからの遷移に、Vulkan仕様がこの依存を一律要求するわけではない。
RTX 3060／driver 610.88では、buffer upload→小画像upload→buffer readbackでbuffer内容が
ゼロになる経路を観測し、初回画像遷移のsourceをCOPY、accessをNONEとすると解消した。
修正前の実装でも再現し、Validation無効、transfer-only画像、別の専用Allocationでも再現した。
VMAの配置は実測のbufferImageGranularityを満たしており、原因をaliasing違反と断定しない。

これはdriver内部の原因が未確定の、出力の正しさを保つための保守的な対策である。
全体idleやhost待機を追加せず、既存のwriter可視性も維持する。
同じキューの先行submitも対象にできるため、Graph内だけの初期遷移の前倒しより優先した。
物理画像を初めて使う際に独立したCOPYとの重なりを減らす可能性があり、GPU時間への影響と
別GPU／driverでの比較は未計測である。再利用時の既存layout遷移にはこの追加依存を適用しない。
回帰試験と追跡先は`sashiko-j17`に記録する。

## GraphのShaderと描画

物理フィルムを指定したシーンは、透過黒でクリアした HDR の色と合成後のアルファ、初期化時にアップロードした等面積 RGBA16F の空を fullscreen pass に渡す。空の寄与は残りの透過率で重み付けし、幾何と空に同じ ISO・色順応行列を適用する。最終の sRGB エンコードは既存の表示・キャプチャ経路で一度適用する。Graph に2画像の read と出力 attachment を明示し、空の所有者はシーンに保持する。表示用背景はLOD 0を線形サンプラで読む。等面積マップの外縁半テクセルでは辺の反対側の向きに合わせて4点を再配置して補間する。PBRTの物理光源を使うフィルムは元の1テクセルを読む。2つの読取画像、背景サンプラ、96バイトの定数を使う構成をフィルム描画の準備時に予約する。描画中の画像生成や CPU 読み戻しは不要。Vulkan、DXIL、WGSL の生成には既存の固定ツールチェーンを使う。

フィルムの露光結果は表示変換まで RGBA16F に保持する。ヘッドレスの物理フィルムでは1回の読み戻しにつき8バイト/画素を予約し、同じチケット管理で線形画像または sRGB 画像を取得する。オフライン撮影は開口と画素内の位置を変えて非対称な投影で描き、各サンプルの GPU 完了後に読み戻して倍精度で平均する。

標準表示パスは HLSL から固定版 DXC で SPIR-V を生成する。Core の GLSL とともに生成済み SPIR-V を保持し、通常のRustビルドへshaderコンパイラーを要求しない。
固定SDKでVulkan 1.3をtargetにし、SPIR-V 1.3を明示する。
Deviceで有効にしていない`maintenance4`の`LocalSizeId`へ暗黙に依存しない。
再生成とbinary一致確認は[開発手順](../development/workflow.md)に従う。
Vulkanの準備では、要求した各ProgramがSPIR-Vを持つことをネイティブpipelineの生成前に確認する。
Rasterのfragmentなしは深度専用パスの一形態であり、Vulkan用バイナリ一式の有無と独立に扱う。
通常フレームでは、対応形式を確認した準備済みpipelineを使う。

標準PBRのモデル空間描画は、`SceneLimits::max_transforms`に合わせて64件の小テーブル、または
1,024件のStorageReadページを必要数含むバッファを準備する。Forward+のライトとタイルを含むモデル空間Programは
ローカル鏡面反射と矩形シャドウアトラスの画像を含めて21 bindingを使う。デバイスのdescriptor上限は従来どおりProgram準備で照合する。
ホストは有効な描画と再描画するカスケードから変換の範囲を確定し、変換を参照しないフレームでは
転送を省く。参照があるときは最後に必要なページまでを初期化して転送する。各descriptorの
オフセットはページ先頭、範囲は6 KiBまたは96 KiBで、shaderはその範囲内にインデックスを制限する。
ページをまたぐインスタンス範囲は複数のdrawに分け、インスタンス順と変換の対応を維持する。
両API共通で既存の範囲保証付きshaderを使え、D3D12のroot SRVも本来保持しないバッファ長に依存しない。
間接描画のモデル変換番号はグループのinline定数として渡す。間接引数の`firstInstance`は
常にゼロで、`drawIndirectFirstInstance`を有効にする必要はない。
鏡映の向きは変換作成時に決め、接線の向きと単面材質の表裏判定へ反映する。

圧縮表面ライトマップの Forward+ と Visibility Buffer は、BC6H の照度を set 2 binding 0、チャート表と
24方向の空の可視マスクを set 2 binding 6 から読む。補助画像は RGBA8_UNORM の1テクセルに
リトルエンディアンの32ビット整数を格納する。シェーダーは選択したビューの寸法で読取位置を制限する。
この形式では D3D12 の root SRV に可変長バッファの境界を要求せず、3バックエンドで同じ命令手順を使える。
8×8 タイルのマスクを4点それぞれで復元し、方向別の可視率を求めてから空間補間する。
プログラム準備では深度画像を含めてフラグメント段のサンプル画像を16枚以内とする。
上限に達する間接影とローカルライトの組み合わせには従来形式のレイアウトを使う。
読み込み時に、準備済みの描画プログラムと実機の BC6H のフィルタリング・転送能力、補助画像の
対応寸法を確認する。条件を満たさないページは CPU で RGBA32F に展開し、転送後に作業領域を返す。
より多くの画像を必要とする描画パイプラインへ切り替える際は、その構成でライトマップを再読み込みする。
`ResidentBakedLighting::surface_images` は実際に登録した画像の形式と寸法を返す。

Examplesの画像変換は、各8×8のlocal sizeと型付きRGBA8 storage imageを持つ利用側Programを明示準備し、
`Graph::dispatch`で実行する。端数のinvocationはshader内で除外し、実Deviceのdispatch・descriptor上限を確認する。
等価な画像転送は`copy_image`を使う。表示のためのfullscreen描画は[Windows Presentation](#windows-presentation)を参照する。

pipeline・layoutはProgramごとに明示準備し、成功した不変のProgramをruntimeで保持する。
samplerは利用するdescriptorを明示準備し、同じDevice上のProgram間で共有する。
Computeは指定したProgram集合を準備する。Rasterの初期既定meshは1× RGBA8とD32の組がある場合に準備する。
RasterのD32 depth対応を含む形式・ABI上限を、その種類のnative作成前に検査する。
通常frame中に新しい種類を遅延作成しない。種類や容量の追加は、既存consumerを返却した準備境界で行う。
作成に失敗したProgramをキャッシュせず、部分作成分を解放して再試行可能な状態を維持する。
descriptor arenaは同時実行数とGraph内binding数に上限を持ち、
必要なlayoutとsetを準備境界でまとめて作成する。GPU完了または未投入キャンセルを確認してから
既存setの内容を更新して再利用し、通常frameでsetのallocate/freeやpool resetによる暗黙freeを行わない。
Raster は `RasterPipelineRequest::binding_sets` に1実行で使う空でない不変 binding 範囲の上限を宣言する。
同じ範囲を共有する draw はまとめて1回と数える。構造体リテラルで従来の Graph 全体の上限を使う場合は
`None` を指定する。型付きの pass 予約では draw 数または明示した共有数から求める。
同一 Program と sample 数の並行利用は加算し、排他的な選択肢は最大値を取る。
同一 layout の宣言を合算し、1件でも `None` なら layout 個別の制限を設けない。
depth の有無による PSO の違いは重複計上しない。宣言の合計、Graph の operand 数を layout 幅で割った値、
全体の binding 上限の最小値を取り、有効な layout ごとに最低1組を確保する。各組には group 数だけ set が要る。
個別上限を超えたときは提出前に `Descriptors / Prepare` と上限・必要数を返す。全体上限では
`Reconfigure` を返す。準備の世代切替、旧世代の保持と回収は従来の契約に従う。

容量・cache・lease操作は`program/bindings.rs`のinline BindingPoolへ閉じる。
leaseは`Arc<ShaderPrograms>`を保持し、最後のownerのDropはcached descriptor poolを
不変Program/layoutより先に解放する。module分離によるallocation・Arc・lockの追加はない。
更新済みdescriptorを参照する記録済み／未完了命令を、別の更新で無効にしない。
pipeline作成に失敗した際も、部分的に作成できたhandleを解放する。

頂点はmodel座標xyz（入力W=1）とlinear rgbaで、描画ごとのMVPでclip座標へ変換する。
`RasterDraw.parameters`へ`RasterParameters::default().into()`を指定するとidentity MVPと白tintを使う。
頂点shader用push constantはcolumn-major mat4がoffset 0、linear tint vec4がoffset 64の計80 byte。
実Deviceの上限を照会し、pipeline layoutと記録のstage・offset・sizeを一致させる。
色と行列はGraphの不変operandとして保持し、後続frameのCPU入力変更に依存しない。
深度範囲は0〜1の通常Z、
clear depthは1、通常meshのcompareはLESS＋depth write、viewportの高さは正、cullingは無効とする。
標準prepass後の`mesh_prepassed`／`mesh_hdr_prepassed`はLESS_OR_EQUAL＋depth writeなしであり、
同じgeometry・View・変換で作ったD32をLoadする。Graphはdepth必須・Load必須を0 drawでも確認する。
Program descriptorへこのstateを含め、両backendが同じ契約を使う。
front faceはCOUNTER_CLOCKWISEを設定するが、cullingで判定を使う段階では向きも再検証する。
この標準mesh経路は汎用projection builder、照明、tone mappingを提供しない。
色はlinear RGBA8_UNORMまたはRGBA16Fで、標準meshはalphaを保持してblendingを無効にする。
独自Programは同じdescriptorでReplace／straight alpha／premultiplied alpha／加算と
depth compare／write／attachment必須条件を指定できる。blendを使う形式は
`COLOR_ATTACHMENT_BLEND`対応もpipeline準備時に確認する。
u32 indexは頂点bufferの範囲と、起動時に保持した実際の`maxDrawIndexedIndexValue`の両方を検査する。
Vulkan 1.3の全adapterで32bit全域を使えるとは仮定せず、feature有効化だけで上限を推定しない。

明示した`ManagedRasterProgram::mesh()`のowned Raster列は一つのDynamic Rendering区間で宣言したcolor/depthのLoad/Storeを適用し、
pipelineとviewportを設定してから、owned draw列の順にbuffer binding・inline引数・indexed drawを記録する。
宣言したdrawごとにインデックス範囲とインスタンス数を渡し、描画順を維持する。
空listにはclear-onlyの既存経路を使い、Raster Programの作成を要求しない。
単一drawも同じ列で記録する。Engineの標準opaqueは従来どおりClear/Storeを明示する。
ProgramのSPIR-Vは管理下manifestからfactoryへ渡し、native pipelineは準備済み`ShaderPrograms`が保持する。
GraphのProgram IDから準備済みのnative Programを選び、WorkのProgram・資源とplanをGPU完了まで保持する。
color-only、depth-only、RGBA16Fとdescriptor-bound Programも同じowned列を使う。
MRTは最大8色と任意のD32を一つのDynamic Rendering区間に設定し、Program切り替えも同じ区間で記録する。
色形式と個数はDevice上限と照合し、共通のblend状態を各カラー出力に使う。
複数subresourceを覆うattachment／storage Viewやarray等の未対応live計画は物理取得前に拒否する。
sampled View は単一 layer の任意の連続 mip 範囲を扱う。

`prepare_raster_programs(&[ManagedRasterProgram])`は`prepare_working_set`に続く明示準備境界である。
選択したtrusted Program（prepassedの深度stateも含む）とcolor形式・depth有無をkeyとしてpipelineを保持し、
通常prepareで新しい種類を作成しない。既存meshのcolor＋depthは従来のworking-set準備で利用できる。
HDRは同じfloat出力shaderをRGBA16Fへ書く。depth-onlyはcolor attachmentを持たず、
fragment stageなし、またはalpha判定とdiscard用fragment stageを許可する。
stageの有無は実bytecodeから決め、fragment depth/stencil/sample-mask出力やstorage副作用は許可しない。
pipeline layoutは各descriptorの頂点属性、最大128-byteのVS／FS inline定数、
最大4 groupのUniform／StorageRead／sampled image・separate samplerを具体化する。
standard meshの80-byte定数とtexturedのbindingも同じ経路を使う。
Uniformの実Device alignment/range上限は記録前のnative適合境界で保証する。
同じWork内では、Graphの不変binding範囲とnative Raster layoutが一致するdrawでdescriptor setを共有する。
Rendererが所有するRuntimeでは、シーンで準備した同時フレーム数だけGraph実行枠を確保する。表示用の実行枠は個別に加算し、各枠の再利用はGPU完了で判定する。明示されたホスト側の容量はそのホストが管理する。

Computeのセット数はGraphの最大パス数で制限する。Rasterでは不変のbinding列（グループ、番号、種別、stageを含む）が等しいプログラムが同じ予約枠を使う。デプス有無でパイプラインが分かれても、各セットのVulkanレイアウト定義は一致する。Vulkanは同一定義のレイアウトで割り当てたセットをバインドできる。[VUID-vkCmdBindDescriptorSets-pDescriptorSets-00358](https://docs.vulkan.org/refpages/latest/refpages/source/vkCmdBindDescriptorSets.html)

1個のGraph binding範囲は1個の不変なProgramに属する。Work内で最初に参照した時にsampled適合とbufferのDevice上限を確かめ、ネイティブセットの準備に成功してから結果を記憶する。レイアウトごとの予約数はGraph全operand容量をそのレイアウトの要素数で割った値と、共有セット上限の小さい方を使う。異なる範囲は別セットへ書き、異なるWorkは別々のアリーナを保持する。取消または実GPU完了後に予約を戻す。

不変のsamplerはWorkが参照するDeviceで保持し、Deviceの破棄まで同じhandleを利用する。

`RasterProgramDescriptor`の取込は埋め込み・ロード済みの両方で明示したunsafe境界であり、binaryの有効性だけでなく
全許容定数・入力に対する範囲安全、宣言外アクセス／storage副作用の不在を呼出側が保証する。
通常Graphはdraw定数のbyte数と資源範囲・初期化を保証する。genericなword列にfiniteの制約は付けず、
`RasterParameters`の有限値保証をその便利変換以外へ一般化しない。
shaderのbytecode／metadata／固定状態を含む不変descriptor identityでlookupし、
runtime生涯の追加回数ではなく、明示準備した現在の集合に対して64資産の上限を適用する。
集合変更は新しいProgram所有者とdescriptor領域を準備してから切り替えるため、
失敗時は旧集合を利用でき、通常frameのlookupに可変Vecの再確保やlockを加えない。
この変更境界のpipeline再作成費用は通常frameメモリ保証と区別し、時間性能の改善を主張しない。

共有stagingのoffset alignmentはnonCoherentAtomSizeと最大ブロックサイズ16 byteの大きい方を使う。
シーンから算出した staging の要求バイト数はデバイス選択前に決まる。共有プール作成・再準備時に、選択したデバイスのこの境界へ切り上げた同一サイズを backing buffer と範囲管理に渡す。個々の lease は要求したデータ長を保持し、予約範囲だけを境界に揃える。丸め後に CPU のアドレス上限またはデバイスのバッファ上限を超えたときは準備を拒否する。
BCのbyte offsetは各mipのceil(幅/4) × ceil(高さ/4) × ブロックbyte数を積算する。
D32 readbackはDEPTH aspectとTRANSFER_SRC_OPTIMALを使う。画像copyは同extent/formatのcolor画像を扱い、
各実format/usage能力の作成時照会とnative失敗処理を行う。

`sashiko-renderer`の各レシピと`passes`は通常のGraph／Program／copy APIを使って構築する。
利用側の多段Computeも同じ公開`dispatch`で接続し、標準専用のloweringやnative実行分岐を追加しない。
三経路の混合構成ではRaster／Compute双方のProgram、画像class、vertex/indexとprovenanceを明示準備し、
Graph由来のattachment→sampled／storage→copy依存、実Fence完了とCPU結果返却までの所有を維持する。
実GPUのstrict／shippingと全frameメモリの実行範囲は[検証記録](../verification/rendergraph.md#通常フレームのメモリ規約と実装)に記す。
`sashiko_renderer::techniques::unlit::snapshot`の便利経路はVulkanEngineの公開入力接続・出力選択とunlit Forwardを組み合わせる。
両crateで同じGraphの同期と実行資源の寿命管理を使う。
prepassedのshader深度writeを止めてもGraphのattachment accessは保守的read/writeのままとし、
通常のEARLY/LATE_FRAGMENT_TESTS依存とrendering scope外のbarrierを維持する。
RGBA8／RGBA16Fの値を同descriptionの別画像へ保存する場合は、同じ公開Graphの画像copyを使う。
部品やpost境界がexport/readback/submitを暗黙に追加することはない。
`passes::bloom`は準備済みの一時画像とCompute Programを使い、各dispatchの書き込みから後続のsampleへの依存を通常のGraph宣言で導く。
最初の半解像度passはclampした4 tapから個別に明部を抽出し、従来のRGBA16Fへの丸めを各tapに適用してから平均する。
抽出結果をFP32の演算でbinary16の表現値へ0方向に丸める。RTX 3060のVulkan／D3D12で旧passの格納値から得た結果と照合した。
Vulkanは画像形式への変換と`PackHalf2x16`の丸め方向を実装に委ねており、旧passとのバイト一致の確認範囲は実測した環境である。
[画像形式の浮動小数点変換](https://docs.vulkan.org/spec/latest/chapters/fundamentals.html#fundamentals-floating-point-format-conversions)
[SPIR-V演算の精度](https://docs.vulkan.org/spec/latest/appendices/spirvenv.html#spirvenv-precision-operation)。
フル解像度の抽出画像を経由せず、半解像度、1/4解像度、blur、合成の4 dispatchで元のalphaを保持する。
共通PBR照明は環境光強度が0なら環境画像とBRDF LUTのsampleを省く。既存のbinding ABIとGraphのsample範囲宣言は維持する。

標準PBRの`ViewInput`は、上原点・通常Zの規約を満たす右手系と左手系の投影を受け付ける。
投影後の画面上の反時計回りを表面とし、座標系の変換に伴う頂点順や接線の向きはアプリ側で揃える。
マスク材質のシャドウは各カスケードの投影で別々に表裏を判定する。

`pbr::ShadowHistory`は明示したexportと受理済みFrameSubmissionから画像の版を保持する。
次フレームでのimport、再描画とsample間の依存、登録解除後のGPU完了までの保持には、同じGraphとRuntimeの契約を使う。
標準PBRで影を無効にすると、Runtimeの準備時に一度だけclearした1×1のD32を全shadow bindingで共有する。
Graphがこの画像の初期化とsampleの依存を保持し、通常フレームではcascade計算、履歴、cascade画像の予約・clearを省く。
Forward+ の 4×では既存のカラーresolveを使い、最終描画区間で4×の色と深度を破棄する。
後段の画像処理は単一サンプルHDRを受け取り、シーン深度を使う構成は1×を選ぶ。
1× Forward+ も不透明パスのattachment loadで色と深度を初期化する。空の描画列は同じattachment操作だけを実行する。
標準SDR出力は必要な構成で準備し、表示用の線形値と保存用のsRGB値の違いを公開出力型で保つ。
トーンマッピングとSDR変換は全画素をalpha 1で上書きするため、クリア値も不透明黒とし、D3D12と同じGraph宣言を使う。
Forward+ と Visibility Buffer の標準 PBR は、ビューの準備時に `SceneLimits::max_local_lights` で指定した件数まで点光源と矩形光源を受け取る。
光源ごとに4個のRGBA32Fテクセルを使い、中心と境界球半径、発光量、矩形の半辺2本と到達距離を格納する。先頭の4テクセルをヘッダー用に確保し、
ビュー寸法と、16ビットずつに分割した有効件数を浮動小数点で正確に保持する。行をまたぐテーブルも同じABIを使う。
この読み取り専用画像では、シェーダーが実際のビュー寸法から読み取り範囲を求められる。Graphは光源転送とその後のCompute・Fragment読み取りを同期する。

影付き矩形は発光面の中心を視点として前方・左右・上下の5面を各512×512で投影する。深度はD32、最初の面でアトラス全体をClearし、以後はLoad/Storeとタイル単位のviewport/scissorで更新する。光源レコードの最終成分は1始まりのアトラス番号で、0は遮蔽の評価を省く。Fragmentの各PCFタップを正しい面に再投影し、光源自身の直接光だけを減衰する。部分遮蔽時の面積率と距離依存の半影はこの近似の対象外。容量0なら影用画像・投影バッファの追加予約はない。

各ビューが1枚のアトラスを保持し、再描画を投影面ごとに決める。中心・半辺・到達距離の一致する光源には元のスロットを割り当てる。光束・色・入力順を変更しても同じ深度を利用できる。標準経路はキャスターのメッシュ・変換・姿勢・材質の変更を照合し、変更前後の境界が重なる面を失効させる。境界不明のキャスターや追跡できないカスタム入力は保守的に扱う。アルファマスクは登録キーと画像スナップショットの版を照合し、影を宣言する前に同じGraphに書き込みがあれば該当面を更新する。低水準レシピではホストが面ごとのキャスター版を供給する。

初回はアトラス全体を初期化する。以降は更新する面だけを深度1でクリアし、キャスターが移動元から消えた場合も空の面を正しく復元する。Graph上の部分クリアは深度の読み書きとして宣言し、他のタイルの初期化と書き込みを保持する。VulkanではタイルのrenderAreaでCLEAR/STORE、D3D12ではDSVの矩形クリアを使う。GPUの使用順序と画像寿命は通常のGraph・Runtimeの契約に従う。選択したスロットとキャスターの版は投入成功後にだけ履歴へ反映する。

Forward+ と Visibility Buffer は16×16画素の各タイルに、予約した局所光源32件につきRGBA16Fテクセル1個を割り当てる（端数は切り上げ）。
4成分にマスクの各バイトを正確に格納する。Computeは出力ビューからディスパッチ寸法を求め、全テクセルを初期化する。
Fragmentはタイル内で有効なビットを光源ID順に走査する。マスク画像は縦にタイル行、横にタイル列とそのマスクを並べるため、
使える予約件数は出力サイズとデバイスの最大画像寸法にも依存する。光源表・マスクの物理リソースは同時フレーム枠に合わせて準備する。
空の光源入力では光源転送とタイル生成を省く。容量0では光源用画像・シェーダーバリアントも予約しない。
Forward+のタイル当たりの記憶量と全光源走査の費用は、シーンと予約件数に応じて変わる。

GPU可視判定と間接描画の依存は、Computeのマスク書き込みから引数生成、Rasterの間接読み込みとしてGraphに宣言する。

最終depth storeの省略は帯域削減の候補だが、今回はcolor/depth両方をStoreする既存の宣言契約を保ち、
scalarと同じ内容有効性のままbatch化の効果を比較した。代案の自動discardには最終consumer/exportの解析と
内容有効性の整合が必要になる。Storeを保つ分の帯域負担、とくに未測定のtile GPUでの影響は残り、
省略の採用は別の出力・同期・性能比較で判断する。APIが常にdepth Storeを要求するという意味ではない。

固定vertex/fragment shaderにはstorage副作用がなく、同じattachmentへのdepth/color操作は
[rasterization order](https://docs.vulkan.org/spec/latest/chapters/fragops.html#fragops-order)に従う。
この契約のdraw間へ旧scalarパス間barrierを機械的に残さず、全buffer/imageの必要な依存とlayout遷移を
描画区間の前へ、後続Computeやcopy等への依存を区間の後へ置く。
Vulkan 1.3基準のまま、追加featureなしで区間内へ任意のbarrierを挿入しない。
任意shaderや異なるパスへこの統合条件を自動適用するものではない。

用途は論理資源indexの準備済み配列へ集約してstage/access/writeを合成し、
触れたindexを予約済み配列で列挙する。同じbufferのVertex/Index両用途も保つ。
indexed drawのindex保証を各頂点範囲・Device上限で記録前に確認し、失敗はpassとdraw番号の文脈を伴って返す。
管理下meshは取込時に確立した不変count／最大値を使い、index本文や検査用CPU byte列を再保持しない。
任意Graph入力では部分byte更新にも必要な内容追跡を維持し、同countの最大値要約を再利用する。
保証の継承・失効・未知内容の拒否は[Graphの内容契約](rendergraph.md#producer範囲attachment)に従う。

`draw_fullscreen`は頂点入力のないtrusted ProgramをGraph構築時に選び、空の頂点bindingとattribute配列で
pipelineを準備する。頂点shaderは組み込みの頂点番号0〜2から三角形を生成する。
`vkCmdDraw(3, 1, 0, 0)`を同じRaster区間とdraw順で記録し、頂点・index bufferのbindingや内容追跡はindexed drawに適用する。
attachment・descriptor・inline定数には既存の準備・同期・所有規則を適用する。
[Vulkanの頂点入力仕様](https://docs.vulkan.org/refpages/latest/refpages/source/VkPipelineVertexInputStateCreateInfo.html)、
[vkCmdDrawの有効利用条件](https://docs.vulkan.org/refpages/latest/refpages/source/vkCmdDraw.html)。

GraphWorkはdraw列・全物理資源・不変Programを完了まで保持し、pending中のasset更新・削除でも上書きしない。
clear/store・draw順・depth/tint・共有Vertex/Index・後半drawの失敗・pending所有と、
共有/異なる多数meshの比較結果を[描画数と並列記録の検証](../verification/runtime.md#raster-jobs)へ記録する。

<a id="game-vfx"></a>

### ワールドと画面の GPU VFX

[`VfxPrograms`](../../crates/sashiko-renderer/src/vfx/program.rs) は標準の審査済みシェーダーと Graph の依存計画を使う。Vulkan の同期・完了・範囲に独自の例外は設けない。CPU は固定 tick で同時発生した粒子をまとめ、生成時の位置、シード、経過秒と曲線の値を渡す。定加速度と風に対する線形抵抗の運動を GPU で時刻から直接求める。粒子の永続バッファ、前フレームの完了待ち、通常描画中の粒子の読み戻しは不要。剛体との衝突や履歴に依存する流体計算は対象外。

- 1 ページは最大 128 件の発生記録と 4,096 粒子。64 レーンの初期化がカウンター 64 個と 6 本の索引列を全書き込みする。次の 64 群が非表示分も含む全粒子を初期化する。各レーンの予約は最大 1 回。独立した列の 32 bit atomic 加算と 4,096 の剰余で任意の初期値でも索引は重複しない。
- 可視数は既存の `IndexedInstanceBatch` に渡す。対応する四角形とインスタンス上限を固定し、compute の結果を頂点読み出し、間接引数に使う。宣言されたアクセスから Graph が順序と可視性を決める。事前予約した配列と Graph のプールを使い、提出された資源は通常の完了管理下に置く。
- 単一サンプルの不透明深度を読み、Forward+ と Visibility Buffer の最終不透明描画後、半透明材質の前にデカールを投影する。射影箱の奥行きと面の傾きを制限し、眼の後方にある投影は GPU で除外する。視点を含む射影だけに必要な全画面処理を後方の足跡に適用しない。
- 粒子とリボンは安定した復元先の投影で合成する。HDR が履歴の保存先を兼ねる場合だけ、同寸法の元のシーン色または専用の復元寸法の画像へコピーする。光学処理や履歴縮小で独立した画像があればそのまま使う。ジッターと寸法比を補正して描画面の深度を参照し、交差部をぼかす。トーンマップ前に [共通大気関数](../../crates/sashiko-renderer/shaders/post/aerial.hlsli)で減衰させる。半透明は遠方から 4 区間で合成する。区間内、既存の半透明材質との間の厳密な前後関係は保証しない。
- 画面空間は深度と大気を参照せず、指定した論理寸法を出力先へ写す。HUD との順序は呼び出し順で決める。投影深度のない 4× MSAA シーンとフィルム撮影へのワールド合成は初版では未対応。

[実機検証と負荷](../verification/renderer.md#game-vfx)

<a id="managed-uniform"></a>

### 管理下Programと資源binding

利用側は `Graph::dispatch` と `Graph::raster_bindings` に論理資源を渡す。
Graphがbinding、実際のshader stage、アクセス範囲を所有し、runtimeは準備済みpipelineとdescriptorに具体化する。
記録済み未投入、pending、完了不明の処理が参照するpipeline・descriptor・画像Viewは、取消または実完了まで保持する。

`prepare_compute_programs(&[ManagedProgram])` は明示準備境界で実Deviceのcompute／descriptor上限を確認し、
pipelineとgroup別set layout、容量付きdescriptorを作る。実際のbindingはoffset alignment、range、format／usageに適合させる。
通常frameはその容量を借用し、未準備Programや枠不足は型付きエラーで返す。
Uniformは`std140`の既存ABIを使う。StorageRead、StorageWrite、StorageReadWriteは`STORAGE_BUFFER`へlowerする。VSMの要求ビットをatomic ORするdispatchではcomputeのstorage readとwriteの両方に同期する。
Storage画像のアクセスは実shader stageと`GENERAL` layoutを使う。形式を宣言するshaderを使い、
read/write-without-formatのfeatureを暗黙に要求しない。

safeな入口はレビュー済みの`uniform_readback`、`storage_readback`、`sampled_readback`、
`sampled_float_readback`。固定のreadback assetは1 invocationで、宣言済みの16または64 byteを書き込む。
RGBA16FのsampleはFP32 bit列に戻し、shader内の16-bit演算型を必要としない。
D32はdepth attachmentとして初期化でき、depth aspectのsampled Viewを使う。
実行するfootprintとリソース上の論理descriptor範囲は[Graphの契約](rendergraph.md#program由来bindingとshader-stageのowned計画)に従う。

利用側は静的な`ComputeProgramDescriptor`を`ManagedProgram::from_trusted_descriptor`で、
ロードしたバイナリとABIを`from_trusted_owned_descriptor`で取り込む。Rasterも同じ取込境界を持つ。
ロードしたSPIR-Vは取込時に版・命令サイズ・ステージと`main`を照合し、ネイティブでは準備時に
有効なDevice機能と上限に沿ってパイプライン化する。binary・entry・local size・binding ABI・format、
範囲、dispatchと全域write、競合とshader内同期は取込側がレビューする。
反射はABIを照合する。データ依存アクセスや全域writeはshader本体と宣言を合わせて確認する。
Computeの画像は非配列・非MSのfloat 2Dとし、固定descriptor表を使う。
root bufferに対応するraw／structured ABIを使い、typed buffer、push constant、descriptor配列は対象外とする。
静的な `from_trusted_descriptor` は共有メモリを使わない。ロード時に所有する `from_trusted_owned_descriptor` では、既存 DDGI が使うレイの共有と履歴の上書き前の同期を維持するため、固定長でアラインメント込み16 KiB以下かつ対象デバイスの上限内の Workgroup メモリを許可する。たとえば標準積分のレイ配列は vec4 × 256 × 2 で8 KiB。別の全体バッファに分割すると追加の転送と dispatch が必要になる。読み出し前の初期化、末尾の無効なレーンを含む一様なバリア到達、競合のないアクセスを生成物の変更ごとに確認する。取り込み側の安全契約であり、通常のフレーム処理には検査を追加しない。
[Vulkan の上限](https://docs.vulkan.org/spec/latest/chapters/limits.html)・[WebGPU の上限](https://www.w3.org/TR/webgpu/#limits)・[共通シェーダーの実行時 ABI](ddgi.md#ddgi-portable)
生成条件とRust側ABIは固定ツールの反射結果に照合する。パイプラインの準備・完了後回収とABIの事前照合は
[VulkanガイドのShader・ABIとPipelineの方針](../development/vulkan-best-practices.md#shaderspir-vcpugpu-abi)に従う。

深度比較用のGraphスロットは単一サンプルD32のViewと比較有効なサンプラを要求する。太陽VSMはLESS_OR_EQUAL、min/mag線形、LOD 0でDrefを使う。Vulkan 1.3のサンプル可能なD32は深度比較に対応する。通常の線形フィルタbitがないアダプタでは、比較結果の補間ウェイトが実装依存になり得るため、境界画質を実機で検証する。[Vulkanの形式能力](https://docs.vulkan.org/spec/latest/chapters/formats.html)

太陽VSMの各PCFタップは、幾何法線から求めた受光面の深度勾配と、解決したページのテクセル幅を使って比較深度を求める。線形比較で共有する深度は補間対象4テクセルの中心のうち最も光源に近い受光面深度に合わせる。光にほぼ平行な面では勾配の分母の絶対値を0.05以上に保つ。親ページを使うときも同じ計算をそのページの幅で行う。物理アトラスの比較は従来どおり9回。[太陽 VSM の検証](../verification/scenes.md#vsm-walk)

`SamplerDescriptor` のU/V、min/mag、mipを独立にVkSamplerへ写す。mipを使わずmin/magが異なる場合、
nearest mipと最大LOD 0.25を指定する。縮小時にもminFilterを選べ、参照レベルはViewの先頭に保たれる。
Deviceごとに要求されたdescriptorだけを作成し、実Deviceの生存sampler数をnative作成前に予約する。

太陽VSMのキャスターは、デバイス作成時に有効化できた `shaderClipDistance` を使い、物理タイルの4辺で三角形をクリップする。アプリ所有のデバイスではホストが実際に有効化した機能を宣言する。未宣言・非対応時にはクリップ距離を含まない頂点シェーダーを使い、フラグメントの境界判定を維持する。両経路ともガターを含むタイルの外に1テクセルの補助領域を確保し、勾配評価後に正確な境界で書き込みを制限する。[RTX 3060の比較](../verification/scenes.md#vsm-caster)

太陽の影の描画順は、標準パイプラインの `shadow_front_to_back` で選択する。光源側に最も近い箱の頂点を光の進行方向に投影し、符号付き 24 m 区間、Opaque/MASK、材質、形状、元の添字の順で並べる。可視判定・履歴更新後に影だけを並べ、CSM は各カスケードの選択を保って隣接する同一形状をまとめる。VSM の受光面とカメラ描画には影の順序を使わない。[スギ林の実測](../verification/vegetation.md#tree-shadow-cost)ではバッチが分かれるため既定は無効。

VSM と矩形光で部分的に影を再描画するときは、前回受理したキャスターと今回の候補を[照合](../../crates/sashiko-renderer/src/pipeline/history.rs)する。同位置の一致分を除き、予約済みの表で形状・範囲・姿勢・材質・変換・被覆画像と各リビジョンを等値比較し、重複も個数で扱う。追加と削除が生じた範囲だけを更新し、外部バインドや書き込み中の画像は毎回更新する。順序の変更だけでページを無効化しない。破棄した候補は次回の基準にしない。CSM は従来のカスケードごとの順序付き履歴を使う。

VSM のタイルは光源のワールド格子に固定する。カメラカットの後も直前に投入したアトラスと所有者を保持し、
新しい受光面から必要なページを選び直す。太陽方向や深度の正規化範囲が変わった場合は全体を、
キャスターが移動・消失した場合は該当範囲を再計算する。画面空間の履歴や CSM の初期化は独立に行う。
材質専用のキャスターでも、承認済みの[クリップ距離付き頂点シェーダー](../development/shaders.md#sample-cook)
を用意した場合は同じ機能判定を行う。承認済みファイルの欠落や照合失敗は読み込みエラーとする。

<a id="vsm-meshlets"></a>

**太陽 VSM のメッシュレット**

- [登録時の分割](../../crates/sashiko-renderer/src/mesh/meshlets.rs)は剛体の PBR 三角形を最大 64 頂点・124 三角形にまとめる。重心の Morton 順か、呼び出し側が指定した区画を使う。64 頂点ごとに揃え、元の三角形順を保つインデックス列の後ろに影専用の列を置く。ピッキングや通常描画、範囲検査には先頭の表示用の個数を使う。範囲と局所境界は常駐バッファと同じ版で交換する。部分範囲やスキン姿勢を指定した描画では分割しない。
- UV1 を持つ場合は対応する座標を頂点と一緒に並べ替える。`MeshletOptions::cull` が有効なら、各組に含まれる区画の投影を包む矩形をその組の親にする。無効な場合はメッシュ全体の矩形を使う。
- `VirtualShadowPrograms` の `MeshletOptions` を指定したときだけ専用モジュールと作業領域を追加する。32 区画を 1 組にし、[間接描画](../../crates/sashiko-renderer-core/src/graph/indirect/instances.rs)のテンプレートと個数を 32 件単位で確保する。末尾の未使用スロットはゼロで埋め、実在する範囲だけを同じ頂点・インデックスバッファで発行する。Vulkan は既存の `multiDrawIndirect` と `maxDrawIndirectCount` の検査を通す。メッシュシェーダーや DrawID は使わない。
- [GPU 判定](../../crates/sashiko-renderer/shaders/shadow/virtual/cull_casters.comp.hlsl)は 1 組 64 スレッドで、全体の境界に重なる更新対象ページを集める。最初の 32 スレッドが区画別に丸め誤差とガターを含めた光空間の矩形と照合する。1 組 8 KiB に全体のページ一覧と区画ごとに最大 62 個の物理ページ番号を持つ。63 個以上ならその区画は全体の一覧を使う。区画の光源順を選んだ場合も、個数の並べ替えと頂点番号による一覧の参照先を一致させる。
- 未分割の経路を常に予約し、1 個体分の組を確保できなければその個体を丸ごと通常の一覧で描く。実行中の拡張や追加の GPU 待ちは行わない。谷の追加一覧は全距離の簡易モデルなら 16 MiB（2,048 組）、表示用の木も投影する場合は 64 MiB（8,192 組）、地形だけなら 144 KiB（18 組）。機能要件とメモリのためレビュー時の明示選択とし、通常プレイには持ち込まない。

一括準備の失敗時は今回追加したhandleを破棄して予約を返し、成功済みのhandleは実行中のWorkと共有する。
Rasterのtrusted `sampling_pairs` は実際の画像とsamplerの組を示し、linear samplingの能力をその組に対して確認する。
不変binding集合はsubmit内で一度確認し、作業領域とdescriptor枠を実行枠の再利用時に返す。
Computeのformat適合には既存の保守的な条件を使う。
実行範囲は[現在の検証状況](../verification/backends.md#managed-uniform)を参照する。

## 投入・完了・異常時の保持

直接投入の `Submission` と Runtime の待ち行列へ渡す投入は、同じ
[`FrameSubmission`](../../crates/sashiko-renderer-core/src/backends/vulkan/graph/frames.rs) に
Graph の識別子と export 用スロットの使用権を保持する。どちらの入口でも、取得するたびに
ハンドルの所属、スロットへの出力の有無と資源の種類を照合する。
待ち行列へ移すときは未完了の処理だけを Runtime が引き受ける。出力は受理された予定状態を示し、
CPU 読み出しには従来どおり Fence 完了と読み出し用の同期が必要である。

`.2.5`では既存のcanonical資源・内容revision・native状態計画を一般owned Compute bindingの
Graph間受け渡しにも適用した。HDR StorageRead／Writeと任意buffer bindingを使う履歴chainを、
producerのCPU完了待機なしに投入する。初回／reset／resize、pending中の更新・削除と古いsnapshot拒否を
D3D12と同じ利用側定義で確認する。実GPU完了までのPhysical/View/descriptor保持を維持し、
今回新しい資源寿命経路やVMA設定は追加していない。runtimeのowner identityだけをGraphと共有する
process共通採番へ移し、backend間のkey衝突を防いだ。通常frameのメモリ測定と未実行範囲は
[現在の検証](../verification/current.md)を参照する。

公開import snapshotの発行は共通のprivate-field型とchecked constructorへ集約する。
新規buffer登録、canonical予定内容のrefresh、受理予定exportでdescriptor／初期化範囲を保証し、
安定snapshotのcloneとGraphへの反復importでは同じ内部内容を再点検しない。
画像全体の初期化はcanonical範囲から全mip×layerの被覆として導出し、boolの自己申告を受けない。
`TextureUpload` は未公開画像の所有権を保持し、パック済みブロックを mip 順に送る。部分更新間のハザードとレイアウト遷移は通常の Graph で扱う。投入成功時にカーソルを進め、各 mip の最終ブロックでその mip を初期化済みにする。最後の投入で全 mip の初期化が確認できた画像を返す。中断時の登録解除は既存の遅延解放を使う。
詳細な保証と失効は[Graphのsnapshot契約](rendergraph.md#runtime-import-snapshots)に従い、
投入境界のowner・世代・revision、可視化・所有・実GPU完了の扱いは維持する。

同じqueueでwriterをreadへ可視化した後、write/layout変更がなく、直近に確立したreadの
stage/access pairが完全に同じならwriter→reader barrierを重複記録しない。bufferと画像の両方へ適用する。
このexact pairを最後のwriterと累積reader scopeから分けてSnapshotに保持する。
writeでpairを失効し、異なるreadでは必要なwriter依存を設けてpairを置換する。
画像は直近のlayout遷移の宛先stageも保持する。後続の別stageの依存では、そのstageをsourceに加える。
たとえばCOPY後にFragment向けにlayoutを変え、続いてComputeでsampleする場合、元のCOPYだけでなくlayout遷移の完了も順序づける。
Graphと表示の双方で遷移時に更新し、受理済み状態のコピーと再利用でも維持する。
[Vulkanの画像layout遷移](https://docs.vulkan.org/spec/latest/chapters/synchronization.html#synchronization-image-layout-transitions)に従う。
後続write/layout変更は累積readerとwriterを使い、pair一致だけでWAR/WAWを省略しない。
presentationも同じ更新を使い、layout不変の再presentで過去readerのscopeを失わない。
累積maskから任意のstage/accessの組合せの可視性を推論しない。一般Programへの拡張時は再検証する。
根拠は[`vkCmdPipelineBarrier2`の同一queueの後続命令への第2scope](https://docs.vulkan.org/refpages/latest/refpages/source/vkCmdPipelineBarrier2.html)である。

`submit`と`wait`を分け、記録済み・未完了の所有者が命令から参照される全資源を保持する。
所有する対象をGPU実行中にCPUへ返さず、通常のアクセス・解放・再利用との競合を避ける。
投入前にpending状態を確立し、submit後のログ出力がunwindしても安全性を失わない。

正常完了として内容を返す条件は、対象Fenceの実際の成功待機とDevice activeの両方である。
timeoutは未完了として資源を保持し、再試行できる。一般的な待機エラーも完了証明にしない。
正常経路では対象Fenceだけを待ち、Queue／Device全体のidle待ちを使わない。

Graphのcanonicalな予定状態と、Fenceによる完了・回収は別に扱う。
完了観測には単調なserialだけを保持し、CPU-known入力を含む二つ目の`Snapshot`を保存しない。
これにより、後続の全面書き換えが正常にDrop経路で完了した場合も、不要な旧upload入力を
最後に明示waitした時点の状態として保持し続けない。Dropによる回収をCPU読み取り成功とはしない。

submitのメモリ不足は仕様の状態不変保証に従う未投入の失敗として扱う。
未投入や完了を証明できない投入失敗は、pendingの所有と同じ回収規則で扱う。
`VK_ERROR_DEVICE_LOST`はDeviceの終端状態とし、自動復旧や有効データとしての返却をしない。
他の処理が先にlossを検出しても、当該Fenceの実際のwait結果を得てから後始末する。
停止・loss後は新規投入、通常の資源作成・CPUアクセスを拒否し、既存処理の完了確認と後始末を続ける。

未完了のDropでは`vkWaitForFences`へ10秒のAPI待機予算を渡す。
これは壁時計の厳密な上限ではない。完了を証明できなければDeviceを停止し、
native資源・payload・VMA・Deviceを含む所有連鎖を保持して早期解放を避ける。
この異常経路では保持した資源を回収できない。
通常の回収は明示的な完了確認で進め、Drop待機へ依存しない。

フレームループではRuntimeがpendingを保持する。共通の`runtime::Runtime::submit`はVulkanの`submit_frame`へ接続する。
受理済みメタデータのDropは待機せず、`poll_frame`がtimeout 0で完了を観測する。
`wait_frame(timeout)`は完了済みの結果を先に調べ、必要なときだけ最古の未完了Fenceを待ち、
一件の`FrameCompletion`を返す。待機予算を各Fenceへ繰り返し適用せず、readback結果も破棄しない。
正常完了後もreadbackのCPU寿命は独立し、他の資源を先に再利用できる。
終了時の`drain_frames`は明示的な予算付き待機で、結果を破棄する。
Runtime自身のDropには既存の保守的な後始末を残すが、通常frameの進行には使わない。
停止やDevice lossを別操作で検出した場合も、各処理の実Fence結果を観測してから退役する。

この経路は既存Fence・所有leaseを活かし、timelineへ置換しない。
作業・CPU結果・exportメタデータには、それぞれの寿命と上限に対応した準備済みpoolを持つ。
予定状態の引継ぎ、完了によるnative回収、CPU結果の保持を分けることで、
単一queueの正しい基準を保ったままPresentationや履歴の利用を追加する。

## 実行資源と共有stagingの再利用

`prepare_working_set(FrameCapacity, &[ResourceClass])`を初期化・資源変更境界で呼び、
Graphの配列上限とwork/result/export枠、import範囲snapshot、CPU provenanceの容量を準備する。
`FrameCapacity::index_prefixes_per_resource`は内容ごとの異なるindex-count要約数を予約する。
byte provenance区間数の`provenance_segments_per_resource`と独立し、いずれも通常frameで増設しない。
prefix容量不足は要約の追い出しではなく型付きエラーを返し、同じ内容のA→B→Aで本文を再走査しない。
`ResourceClass`はbackend非依存のbuffer/image descriptorと同時保持数であり、登録済み入力とは別に
記録・GPU・exportが保持し得る未登録instance数を含める。変更前に既存のframe/result/export metadataを返却する。
登録bufferのrange snapshotとcloneはpoolを引き続き使用し、画像寸法やProgramの変更後も有効である。
共通 Runtime の `prepare_fitted_working_set` はロード時に同じ Device・Queue で Graph、staging、descriptor、登録表の容量を増やせる。
実行枠の並行数を維持し、既存 buffer のスナップショットが借りている枠は拡張後の pool でも所有する。最終 clone の返却時にその記憶域を解放しない。
新しい容量と作業集合を公開する前に実行・結果・export の所有者の返却を確認する。native 準備の失敗時は元の上限と登録内容で描画を継続できる。
直接Vulkan APIからrange pool自体の枠数・1枠の範囲数を変更する場合は、そのpoolのtokenを先に返す。
poolを毎回交換する案では古いtokenの最後の返却で通常frameにheap解放が発生し得るため、同じ容量ではanchorを維持する。
入力やdraw/pass構成は準備済み上限内で毎frame変更でき、固定planの再生を条件にしない。

再準備は一時索引で資源の再利用・置換先を決め、必要な物理資源、状態、プールと既定mesh pipelineを段階的に準備する。
最後の失敗し得る操作が成功してからまとめて公開する。準備途中の失敗では旧クラス、世代、登録内容、容量と論理カウンターを保持する。
元の構成を使い続けられるよう、明示準備の間は旧資源と新資源が同時に存在し得る。通常フレームの取得は既存の索引と容量だけを使う。

workのresource-indexed配列とSnapshot backingは上限全体を事前準備するが、通常のsubmit、
完了観測、返却時のresetとprovenance mask copyは当該Graphの宣言resource prefixだけを辿る。
このprefix長は最初のlease取得前に設定し、途中失敗・取消でも取得済み参照と状態を全て返す。
次のGraphが小さくても前回のprefixは返却時にreset済みで、再び大きいGraphを作ったときに旧状態を復活させない。
準備時の容量と常駐量は減らさず、予約上限だけに比例する通常frameの走査を除去する。

通常Graphは同じ`ResourceDesc`で登録解除済み・leaseなし・世代を更新可能なentryだけを再利用し、
一致がなければ容量不足を返す。native作成・置換・待機を暗黙に行わない。
明示した準備と`create_buffer`等の資源作成境界では、`resource_capacity`まではentryを追加して
異なる寸法やbuffer sizeを保持できる。その上限時だけ、同じ再利用条件を満たすentryのうち最後の受理済み利用の
`scheduled.serial`が最小のものを置換する。同じserialならindexの小さいentryを選ぶ。
登録中、記録・pendingのleaseが残る資源、世代上限のentryは置換しない。候補がなければ
内部で待機せず容量不足を返す。失敗した準備を受理済み利用として新しく扱わない。

再利用候補はregistry容量分を準備したrecord配列、候補bitmapとdescriptor別cursorで保持する。
登録中やlease保持中のentryを候補に残して全資源を毎回走査しない。
nativeの外部参照はleaseを通し、解放通知を準備済みbitmapとindex queueでentryごとに集約する。
取得時には通知indexだけを消費して候補へ戻し、bitmap全体の反復走査をしない。
通知を消費した時点でも登録・世代・参照数を確認する。候補の選択だけでは旧entryを削除しない。
同descriptorの最小indexを使い、返却時はcursorを必要な位置へ戻す。候補の取得・返却で
整列Vecの後続要素を移動しない。descriptor表の直近lookupも再利用する。
descriptor表は空classも保持し、変更で新しいdescriptorが入るときだけ空classを再利用する。
class表とbitmapのmetadataは初期化で予約する。代償は常駐metadataの増加であり、
多数classが交錯する場合のbitmap比較と、明示作成上限時のoldest探索は線形のまま残る。
木nodeと回転規則を増やす案より小さな所有状態を選び、CPU比較の入力・結果と限界は
[現在の検証](../verification/rendergraph.md#d3d12-の再利用候補の探索)に記録する。GPU速度の改善は主張しない。

再利用は旧内容の初期化状態とCPU provenanceを消し、実際のlayout・layout遷移のstage・access・writer scopeは保持する。
`delete`もkeyを直ちに失効させ、その内容の初期化/provenanceを解放する。既に記録した命令が必要な
native参照・staging・planは別leaseでGPU完了まで保持し、削除済みproofだけがGraph slotを留め続ける進行性の循環を避ける。
新しいnative資源とViewの作成・命名がすべて成功してから置換し、失敗時には既存entryのallocation
世代・予定状態を維持する。OOM時に暗黙のevictionや再試行を加えない。

これは空きentryを直ちに異なる作成条件で置換する方式に比べ、交互の寸法でnative作成を繰り返す問題を
避けるための保持方針である。代わりにidle資源の保持量が増え、上限時の置換中には旧・新資源が一時的に
共存する。`resource_capacity`は保持するentryの件数上限であり、byte budgetや作成成功の保証ではない。
resizeやlevel切替後には登録を`delete`してから`trim_idle_resources()`を明示呼出しできる。
これは未登録かつleaseなしの物理資源だけを解放し、登録やpendingを解除せず、pollやwaitも行わない。
pending・記録済み参照の退役後に再呼出しすると、新たにidleとなった資源を解放する。
返値は解放したnative資源数で、tombstoneに世代を残し、後の作成で古いkeyを復活させない。
世代上限のslotは解放できるが再利用しない。native作成失敗では空きslot・世代を変更しない。

代案の自動byte budget／resize専用evictionより、明示的なworking set境界を選ぶ。
通常の交互寸法再利用を保ち、隠れた待機や生存snapshotの無効化を避けるためである。
解放の時機はアプリが選ぶ必要があり、trim自体はregistryを一度走査する。
VMAは空blockを保持し得るので、解放数や論理byte減少をprocess VRAM減少と同一視しない。
`memory_stats()`のcache論理byteとVMA Allocation／blockの実統計を区別する。作成回数とCPU/GPU時間・メモリの比較は
[現在の検証状況](../verification/current.md)に記録し、件数削減だけからGPU高速化を主張しない。
上位のmesh常駐には別に件数・論理byte予算を設ける。常駐解除後のidle物理cacheやpending参照は
その常駐予算とは寿命が異なるため、この値をDeviceの総VRAM上限と説明しない。

`ExecutionPool`は初期化で指定した全枠のCommandPool・一次CommandBuffer・Fenceと返却配列を準備する。
予約を先に取得でき、空き不足は待たずに返す。待機・再試行は呼び出し元が選ぶ。
未投入キャンセルまたは実Fence完了後にpoolとFenceをresetし、成功した枠だけを再利用する。
reset失敗やDevice停止・lossでは再貸出しない。通常予約で失った枠を暗黙に再作成しない。
貸出中のleaseがpool状態を保持し、idle資源からpoolへの循環参照は作らない。

`prepare_raster_recording` でジョブチームと1実行あたりのバッチ予算を渡すと、実行枠ごとにその数の専用プールと二次コマンドバッファを準備する。各ジョブは1バッチのプールを排他使用し、動的レンダリングの色・深度形式とサンプル数を継承して、viewport・scissor・pipeline・descriptor・draw を自分のバッファに記録する。一次側が従来のバリアと attachment の load/store を担当し、各パスの二次バッファを元の順で一括実行する。レンダリングの開始・終了、クリア、キュー投入の数は増えない。貸出は取消または Fence 完了まで保持し、次回の記録はプールの reset 成功後に開始する。生存バッチ数が予算を超える Graph は全体を直接記録する。予算と並列度の選択は[実測値](../verification/runtime.md#native-raster-jobs)に基づく。[Khronos の並列記録例](https://docs.vulkan.org/samples/latest/samples/performance/command_buffer_usage/README.html)

`TransferPool`はUpload／Readback各1本の固定容量bufferを共有する。
実buffer/allocationの所有はVMAへ任せ、内部領域は準備済みfree-range配列で配置・分割・結合する。
`RuntimeConfig::staging_ranges`は同時range lease数の上限（既定256）で、byte容量と独立に不足を返す。
全Bistroの間接描画では、材質グループごとのテンプレート転送が同時実行フレーム数だけ重なる。
サンプルは通常の転送枠にその件数を加え、共有byte容量には初期アップロード、
同時実行フレームの整列済みアップロード、readbackの最大値を使う。
頂点とインデックスをまとめた初期転送の末尾も、Vulkanの上限である256 byteのcache atomに合わせる。
[Vulkanの必須上限](https://docs.vulkan.org/refpages/latest/refpages/source/Required_Limits.html)
N個のlive rangeが作る空隙は最大N+1個であり、返却前に隣接空隙を結合して一時的な配列増設も避ける。
従来のVMA Virtual allocatorはmetadata nodeの成長を持つため、通常frameのhost確保ゼロ目標に対し、
準備済み配列で上限を保証できる方式へ変更した。代案はVMA側のhost metadata poolを独立に準備・検証する方式。
自前の範囲管理に伴う整列/結合の不具合と線形探索の費用がリスクであり、
alignment・byte/range容量・分割/結合とGPU/CPU leaseの回帰で正しさを確認し、速度優位は主張しない。
バッチ専用bufferより余剰容量を共有しやすくする一方、GPU完了とCPU利用終了を区別して回収する。

容量はCPU-addressableな非ゼロ値で、`max(4, nonCoherentAtomSize)`の倍数を要求する。
領域の位置と予約長も同じ境界へ合わせ、隣のleaseとcache atomを共有しない。
要求byte数と整列した予約byte数を区別し、空き不足で内部待機や無制限な増設を行わない。
この容量はbufferの要求byte容量であり、VMAの物理blockやDevice全体のVRAMの上限ではない。
virtual領域の空き不足とnativeメモリ確保のOOMも区別する。

Upload leaseは正常完了時に返す。Readback leaseはCPUコピー成功または結果破棄まで保持し、
読み取り失敗では再試行できる。共有Readbackの領域APIはCPU read用とする。
native実行枠は未読Readbackより先に再利用できる。
work配列は実GPU完了後に返し、CPU結果は独立したresult slotでreadback範囲を保持する。
`readback_len`でサイズを調べ、`readback_into(pass, &mut [u8])`で呼び出し側の領域へコピーする。
長さ不一致は検査を維持した固定サイズのエラーで返し、readback leaseを失わず再試行できる。
exportのCloneは準備済みslotの参照を増やすだけで、最後の外部owner返却時に範囲tokenを解放する。
pool所有者は通常処理中保持し、pool先終了後の最後のbacking解放は終了境界として扱う。
再取得した領域の過去のbyte列を、新しい要求の初期化済み内容として扱わない。
完了不明の処理はleaseを含めて保持し、領域だけを先に再利用しない。

### 大きなmeshの準備

標準 Renderer はシーン準備時に、常駐メッシュの頂点・インデックス・任意の追加ストリームの初期化区間を Graph に予約する。組み込みの常駐 PBR 材質は係数バッファと最大 4 枚のテクスチャの import 枠も見込む。[合成材質](materials.md)は用意するプログラムの最大サンプル数に応じて画像の import 枠とバインド領域を追加し、引数のサイズごとに転送用のバッファを予約する。この予約は Vulkan・D3D12 に共通の CPU 側メタデータで、シーン読み込み後の各フレームにバッファを追加作成する処理はない。[Bistro の全景での検証](../verification/scenes.md#standard-daylight)

常駐側は `sashiko_renderer_core::geometry::MeshSnapshot` のメッシュ版と描画定数を保持する。Unlitのビュー、色、行列は上位の `sashiko_renderer::techniques::unlit` が解釈する。
常駐入力の利用側Graphは`VulkanEngine::begin_graph`から始め、必要なsnapshotだけを`connect_snapshot`する。
既存の準備済みframe scratchがmesh handleとrevisionごとの登録pinを保持し、Graphと一緒にcompile・cancel・submitへ進む。
接続はRasterや出力を追加せず、出力の形式・寸法・個数をViewへ固定しない。
常駐準備の`prepare_snapshot(snapshot, non_mesh_resources)`は利用側が指定した非meshの登録余裕を使い、
標準color/depth用の二枠を一律には要求しない。これは物理予約や全Graphの容量保証ではない。
submit成功時は通常のRuntimeのWork/resource leaseへ所有を渡してscratchを返す。
接続後のmesh入力はwriteと直接exportをGraph構築で拒否し、不変常駐版の保証を維持する。
標準meshのpublic Rasterも生成時に有限値を保証した`RasterParameters`からowned定数へ変換し、
Engine専用の描画能力に依存しない。genericな独自shader定数の意味と値域はtrusted資産の契約で定める。
一般import/履歴の拡張とは分け、既存のFence・同期・失敗時保持・物理資源再利用契約を変更しない。

入場したupload集合はcursorと未投入byte数を持ち、chunkごとに完了prefixと全meshを再走査しない。
進捗はsubmit受理後だけ更新し、cancel/unload/再入場で残量と退役索引を更新する。
通常のpollでは実際のretiring登録だけを調べ、予算内の常駐済み準備でLRU候補をsortしない。

`VulkanRuntime::create_buffer`は初期化範囲が空の永続bufferを明示登録する。
途中まで転送したbufferを全域初期化済みとしてexportする回避策は使わない。
通常のGraph uploadで登録bufferの範囲を更新し、受理後のfreshな内容snapshotから次のchunkを作る。
readや全域exportは必要範囲が初期化済みになるまでGraphの検査が拒否する。

engineのupload jobは固定staging容量・cache atom整列・未回収submission数の範囲で進む。
空きbyte照会は予約ではなく、断片化等による容量不足も通常のbackpressureとして扱う。
進捗offsetはsubmit受理後にだけ更新し、準備失敗や未投入OOMで未転送部分を済んだことにしない。
最終chunk受理後は同一queueへの描画依存で利用でき、完了FenceのCPU待機を必要としない。
取消・退避・CPU asset削除の後も、受理済みchunkが参照するstagingとnative資源を完了まで保持する。

## Windows Presentation

`WindowRenderer::new_configured` は `WindowRendererConfig` で描画・転送の Graph 枠数と `PresentationConfig` を別々に受け取る。出力画像の予約とネイティブの提示枠には同じ `presentation.max_frames` を使い、リサイズと撮影の再準備でもこの枠数を引き継ぐ。既定は提示 2 枠、希望画像数 3、FIFO。

「残響の谷」の Vulkan では Graph を 2 枠に保ち、提示を 1 枠にする。描画と区画転送を重ねられる一方、前の提示が残っているときは次の描画結果を保持して `NotReady` を返す。再試行中は同じ画像を使う。描画の再投入、入力の再消費、追加の GPU 待機は発生しない。既存の描画完了と提示フェンスの両方を確認してから枠を再利用する。枠を絞ると高負荷時には先行投入の余地が減るため、[RTX 3060 の走行結果](../verification/world.md#valley-pacing)を他の用途の既定値に広げていない。

ウィンドウのリサイズなど描画資源の再構成では、表示用の結果とソースの利用が終わった後、[受理済みのアセット転送](../../crates/sashiko-renderer/src/pipeline/setup/candidate.rs)の結果も回収してから Graph の作業領域を入れ替える。転送結果にも実行枠の利用権が残るため、描画の完了だけでは再構成できない。取消済みの転送も対象とし、続行中の候補は同じキューで次の更新から再開する。通常の描画や区画更新は待ち時間ゼロで完了を調べる。D3D12 と共通の [WindowRenderer](../../crates/sashiko-renderer/src/frame/window.rs) で処理し、追加のデバイス全体のアイドル待ちは行わない。

自動露出のウィンドウは各フレームの 1×1 順応画像を予約済み領域に転送し、通常の退役時に readback を消費する。描画時は最後に完了した EV を使う。GPU 側の順応履歴はキュー上で更新し、PreExposure の決定のために追加の fence 待機を行わない。[露出の設計](implementation-policy.md#ゲームカメラの露出と表示変換)

開発用 `window-capture` では、明示的な `prepare_capture` 時にウィンドウ寸法の readback と
CPU バッファを一枠予約する。採取する Graph は UI と MSAA resolve 後の同じ RGBA8 出力を
readback と表示へ渡す。Graph の転送・host read の依存、既存の submit 完了と invalidate を
共有し、swapchain 画像の転送用途を要求しない。ピクセルは上段から並ぶ display-linear RGBA8
で、sRGB ファイルへの変換は消費側が行う。結果を取得するまで次の採取枠は空かず、通常描画は
継続できる。resize は旧寸法の未読結果を保持する。終了時は表示と Graph の完了後に解放する。

<a id="world-review-readback"></a>

起動時に撮影の用途が決まっている場合は、[WindowRendererConfig](../../crates/sashiko-renderer/src/frame/window.rs)
の `capture` に必要な `CapturePlane` を指定し、最初の準備に読み戻しを含める。
「残響の谷」の起動オプション `--shot` は `DisplayColor`、レビュー撮影は合成済みの
表示色と D32 の `DisplayAndDepth`、Studio は UI 合成前のシーン色と同じ視点・寸法の
D32 の `SceneColorAndDepth` を予約する。対で予約すると片方の採取にも使える。
Studio は既知のシーン寸法も `scene_extent` で初回から指定し、表示領域を切り替えるたびに
シーン全体の準備を繰り返す費用を抑える。内部寸法が 0 の設定は初回と再構成に共通の
`Renderer::prepare` で拒否する。どちらの設定も既定値は `None`。谷の GPU と提示間隔の計測では撮影の容量を要求しない。

稼働中のウィンドウで初めて撮影が必要になった場合は、変更境界で
`prepare_capture(assets, paired)` を呼ぶ。対が必要なら初回から `paired` を
`true` にする。動的な有効化やウィンドウの寸法変更では、準備の失敗時に元の表示に戻せるよう、新旧の作業領域が
一時的に重なる。初回の予約で解消できるのは起動直後の追加準備に限られる。[スギ林でのピークの比較](../verification/vegetation.md#froxel)も参照。
初期・途中のどちらでも深度を含む採取には単一サンプルのシーンが必要で、
ウィンドウと独立したシーンの両方に必要な寸法を準備する。

[制作ツールの UI](gui-framework.md#studio) はネイティブ解像度のシーンを指定する。
シーンの FXAA とトーンマッピングを先に済ませる。`Frame::compose_surface` は同じ
Graph 内の画像ビューを参照し、線形の表示先に背景、シーン、静止画、SDF 文字を合成する。
静止画ではシーンを省略できる。サンプリングと転送の両方を Graph に宣言し、画像の
状態遷移、依存と寿命は通常の計画に従う。フレームを越えて一時ビューを保持しない。

対の要求は同じ Graph から 2 件の転送・host read を行い、共通の submit 完了後に
両方を消費する。要求タグと両方の寸法を保持し、リサイズ前の結果や別の視点を混ぜない。
先行する結果を消費するまでスロットを再使用しない。撮影要求がないフレームには
readback の転送や fence 待機を追加しない。CPU での投影とファイル生成は
[レビュー撮影時](open-world-action.md#world-review)だけ行う。

オフスクリーンでは、表示色（RGBA8）、単一サンプルのシーン深度（D32）、
線形フィルム（設定時の RGBA16F）で寸法と texel サイズが異なる。準備時に採取可能な
各面の転送サイズを比較し、最大の領域を予約する。結果は採取元の寸法を保持する。
深度には描画寸法を使い、線形フィルムは 1 を超える値も保存する。表示と深度の同時キャプチャでは、別に用意する D32 の転送領域を準備済みの最大描画寸法に合わせる。

設定・outcomeと利用手順は[二API共通の表示契約](rendergraph.md#windows-presentation)に従う。
`PresentationConfig`／`PresentOutcome`はVulkan内部の型ではなく、`crate::presentation`に置く。
backend選択のためにGraph、camera、入力処理を分岐させない。

描画結果を回収済みでも、表示処理が Graph の記憶領域を保持している場合がある。
区画の画像やメッシュを送信する前に `WindowRenderer` は表示と描画の完了を待ち時間ゼロで調べる。
Graph の全枠が使用中なら、次の通常描画を 1 回譲って転送に再試行の機会を与える。
使用中の枠数は優先順の判断にだけ使う。実際の再利用可否は引き続き `GraphPool::begin` が判定する。
枠の拡張、未完了の画像の破棄、暗黙の GPU 待ちは行わない。
静止時の回帰試験は[残響の谷の検証記録](../verification/world.md#echoes)を参照。

native `presentation/`はGraph型・Snapshot・PhysicalLeaseを参照しない。
`swapchain`は能力選択と世代RAII、`slots`は再利用条件・present退役・acquire guard/取消を所有する。
`program`/`commands`はdescriptorとnative fullscreen記録を担当する。
Graph側の`work` adapterがsource leaseとcanonical scopeを渡し、submit受理時の予定状態と
完了時のserialだけを公開する。source所有はnative recordへ移さず、adapterが実完了まで保持する。
slotとguardの状態はprivateに保ち、状態遷移を所有者の操作へまとめる。
記録/CPUアクセスのprivate unsafe境界は同一Device、初期化、排他的使用と実完了の責務を明記する。

公開`prepare`/`present`がそれぞれpollを行ってから再作成へ進み、内部で同じpollを繰り返さない。
表示例は次回再描画期限を早期eventで後ろへ動かさず、ゼロ寸法ではevent/明示復帰期限を待つ。
復帰時の描画可否はWindow寸法から決め、Swapchain作成済みかどうかには依存させない。

`for_window`は Win32 の `HasWindowHandle` を実装する所有者を受け取り、実 Surface でアダプターと queue を選ぶ。
先に GPU 資源を準備するホストは `Runtime::new_with_presentation` で Windows 表示拡張と表示用の総実行枠を予約できる。
この場合は Win32 表示が可能な queue family を選ぶ。`create_presenter` は追加する実 Surface ごとに同じ queue の
present 対応を照会し、既存の Device・登録簿を共有する。通常の headless 初期化は従来の能力だけを要求する。

Surface は host window と Instance を保持し、各 Swapchain 世代が Surface を保持する。
クライアント領域から初期寸法を得て、必要なら HWND から HINSTANCE を取得する。ウィンドウのイベントとリサイズ通知はホストが所有する。
Presenter は呼び出し元スレッドに属し、`Rc` のエンジンウィンドウや `Arc<winit::window::Window>` を受け取れる。
表示機能の製品依存は Windows の `raw-window-handle` と Win32 照会に限定する。通常フレームでホストのハンドルを再取得しない。
Renderer 内では Vulkan・DXGI 共通の HWND 登録を初期化・破棄時だけ更新し、一つのウィンドウへの重複接続を拒否する。
[ネイティブウィンドウと Swapchain の関連付け](https://docs.vulkan.org/refpages/latest/refpages/source/vkCreateSwapchainKHR.html)

`Presenter::prepare`で再作成を進め、`extent`に合うGraph出力を作る。
Graphのlinear RGBA8_UNORM出力を`present`へ渡し、BGRA8_SRGBまたはRGBA8_SRGB、
SRGB_NONLINEARのSwapchainへfullscreen描画する。形式の違いを無変換copyで隠さない。
既存shaderのtexelFetchを使うためsourceとSwapchainのextentは一致を要求し、resize時は再構築する。
composite alphaはOPAQUE対応を要求する。straight RGBAをPRE_MULTIPLIED等へ無検証で流す
fallbackは置かず、透明Windowの合成方式をM3の機能へ広げない。
HDR、tone mapping、任意の出力形式・拡大縮小はこの経路に含めない。

Graph本体と表示は同じqueueへの別submitである。Graph解析にSwapchain所有を持ち込まず、
出力のcanonicalな予定状態からfragment samplingへ依存を記録する。
表示用submitがsourceの予定layout・stage/access・利用serialを進め、leaseを完了まで保持する。
読み取り専用の表示では内容revisionを変えず、Graph完了のCPU waitも挟まない。
表示元のcanonical stage/accessが正確に`FRAGMENT_SHADER`/`SHADER_SAMPLED_READ`で、
layoutが`SHADER_READ_ONLY_OPTIMAL`なら、先行する同queueの依存が後続の同じreadも覆うため、
source画像barrierだけを省く。Graph本体と同じexact read scope判定を使い、
初回表示、異なるscope、write、layout変更の依存とSwapchain側のbarrierは維持する。
writer自体は保持し、writeで変わるrevisionとcanonical状態から後続の必要依存を再計画する。
記録payloadのpreviousは必要なscalar scopeだけとし、取得したSnapshotは複製せずnextへ移す。
内容revision、初期化範囲、provenanceとwriterを保持し、submit受理時だけ予定状態を公開する。
source lease、未投入取消、GPU完了とpresent完了による退役、不確定失敗時の所有保持は変えない。
同じ内容snapshotから次のconsumerを構築でき、同期は投入時のcanonicalな状態から計画する。
表示用submitが受理された後は、queuePresentが失敗しても予定同期状態は進み得る。
返値だけで旧同期状態へrollbackしたと考えず、実際に受理された状態を引き継ぐ。
一つのsubmitに融合する案より境界を小さくする選択で、submit追加のCPU費用・latencyの改善は主張しない。
GPU timestampのGraph区間には、この表示用submitとpresent待ちを含めない。

frame bookkeeping、実行枠、Swapchainのimage index、表示slotは別のものとして管理する。
表示slotはacquire用binary、present待機binary、present fence、キャンセル用Fenceとbindingを所有する。
EXT maintenance1を必須にしたため、画像ごとのbinary再利用に頼る拡張なしの方式ではなく、
各slotのpresent fenceと通常GPU参照の両方が終わったことを再利用の根拠にする。
present fenceのsignalは画面への表示完了そのものではない。
Swapchainの破棄には、その世代への全presentと通常GPU参照の終了が必要になる。

`present` は表示元の検査と完了のポーリングを経て、再利用可能な提示枠を選ぶ。
全枠が使用中なら、Runtime の実行枠を借りる前に `NotReady` を返す。未使用でも実行枠を返すときに
コマンドプールとフェンスをリセットするため、再試行ごとの貸し出しを避ける。
提示枠を選べたら、枠の書き換えや画像の取得より前に実行枠を予約する。
実行枠が足りなければ従来の容量エラーを返し、取得済み画像や未消費のセマフォを残さない。
acquire の timeout は 0 とする。
容量不足、`NotReady`、ゼロextentの`Suspended`で通常frameに暗黙waitを加えない。
実行枠はGraphと表示で共有するため、両submitの使用数を見た明示的なbackpressureが必要である。
`PresentationConfig::vsync`は既定trueでFIFO、falseでIMMEDIATEを要求する。
希望画像数は二API共通の2〜16とし、実Surfaceのmin／max制限へ合わせた実画像数を取得する。
実Surfaceの対応モードを照会し、未対応は`Unsupported`として拒否する。
MAILBOXも垂直同期を待つため、OFF要求のfallbackには使わない。
これは最適化済みという判断ではなく、同期する／しないという利用者の選択を明示する契約である。
IMMEDIATEではtearingが起こり得る。OS compositorやdriver設定による実際の表示挙動は別に確認する。
[Presentモードの仕様](https://docs.vulkan.org/refpages/latest/refpages/source/VkPresentModeKHR.html)と
[Swapchain作成の契約](https://docs.vulkan.org/refpages/latest/refpages/source/VkSwapchainCreateInfoKHR.html)に従う。

`Presenter::set_vsync(bool)`は対応確認後に再作成を予約する。同値は再作成せず、
未対応の要求では設定と現在のSwapchainを保持する。`vsync()`は要求設定を返し、close後はNoneとなる。
`prepare`の成功した再作成で反映し、ゼロextent中は復帰まで保留する。
旧世代の進行中presentは元のモードのまま完了させる。resizeと同じbounded retirementを使い、
通常経路に全体idleを加えない。退役世代の容量不足時はpollして再試行する。
複数モードを同一Swapchainで動的に切り替える拡張経路は導入せず、
単一モードのSwapchainを再作成し、実画像数とSurfaceのusage・format・extent・上限を照会する。
固定3画像が最適であるとは扱わない。

`SUBOPTIMAL`の取得済み画像、未取得のtimeout、`OUT_OF_DATE`、Surface loss、Device lossを分ける。
acquire後の記録失敗やキャンセルではbinaryを待つ専用submitとFenceで消費を確認し、
未present画像をreleaseする。この例外的なキャンセル回収には明示した10秒のAPI待機予算がある。
release失敗の状態を推測して再releaseせず、証明できない所有を保持して停止する。
presentのOUT_OF_DATE／SURFACE_LOSTでは、表示要求が拒否されてもsemaphore待機等のqueue操作は
enqueue済みとして扱われる。OOMの状態不変保証と同じrollbackにしない。
公開outcomeもこれを区別し、`Presented`は表示要求の受理、`RecreateRequired`は再作成が必要な拒否、
`Recreated`は実際の再作成完了を表す。`Presented`を画面への表示完了の証明には使わない。
`RecreateRequired`後は`prepare`を進め、更新したextentに合わせて描画を準備する。

表示用slot・bindingは作成前に準備し、準備失敗時は現在の世代を保持する。
旧Swapchainは世代として保持し、`oldSwapchain`付き作成が失敗した場合は旧世代を退役として扱う。
次の作成は退役世代を回収できるまで既存の`RetiredSwapchains`／`Poll`で返す。
準備と作成が成功した時点で新extentと`Recreated`を公開する。
保持世代数には上限があり、回収前の上限到達は容量不足として返す。
`poll`はGPU Fenceとpresent fenceを観測し、`wait_idle`／`close`はこのPresenterの処理だけを待つ。
Queue／Device全体のidleをpresent完了の証明には使わない。
`poll`・ready状態の`prepare`・`wait_idle`は完了した枠を返すが、旧Swapchainの最後のanchorを破棄しない。
旧世代は`max_retired_swapchains`内で保持し、明示した`collect_retired_swapchains()`が
GPU/present参照のない世代だけを待機なしで破棄する。dirty状態の再作成境界でも容量確認前に同じ回収を行い、
旧世代がpendingなら上限不足を返す。リサイズが終わった後の通常pollへnative破棄・Vec解放を流さないための方針である。
待機完了は実破棄の指示とは分け、必要な保守時機と旧世代の上限分の保持量を呼び出し側が選ぶ。
正常終了はGraph frameを回収し、Presenterを明示closeしてからnative所有者を破棄する。
Dropの保守的回収でも完了を証明できない場合は、Window・Surface・同期・Device等の所有連鎖を保持する。

## 範囲計画と性能評価

転送の参照計画・比較用`ByteRanges`は半開区間を`BTreeMap`で保持し、隣接・重複を統合する。
初期化追跡とcopyの競合判定で共用し、保持区間数Kに対する包含・重複検索をO(log K)、
N件の挿入列を償却O(N log N)で扱う。独自の木構造や空きメモリ配置は実装しない。
通常Graphの論理解析は準備済みAVL node arena、nativeの予定状態・CPU provenanceは
準備済み区間配列を使い、通常frameで木nodeや配列を確保/解放しない。
木の更新と配列の挿入/削除の費用は残るため、確保ゼロからCPU時間の改善を推定しない。

競合判定はbufferごとにreadとwriteの集合を分ける。
同一copyの全アクセスを先行copyと照合してから挿入し、RAW／WAR／WAWに依存を入れる。
read同士と独立範囲を各copyごとに直列化しない。
global barrierが必要なら全bufferの先行アクセスを追跡集合から消す。
HOST依存はReadbackを含むpayloadにだけ記録する。

CPUの範囲計画はCriterionで測定し、実際のprivateな範囲集合と競合判定のソースを使う。
比較用の基準実装はbenchmark内に限定し、内部APIを公開しない。
GPUの区間別時間、timestamp、個別転送のp95と内容照合は、明示実行のGPU計測で扱う。
CPU時間、GPU時間、完了までのlatency、throughputを区別し、描画FPSへ読み替えない。
性能値とその揺れは最新の検証状況へ記録し、通常のCIに壁時計時間の固定合否閾値を設けない。

### 外部CPUトレースとの対応

CPUの実行箇所と待機の調査には、保存した最適化済みEXEとmatching PDBを使う任意のWPR収集を設ける。
手順・artifact identity・CLIは[ツールガイド](../development/diagnostics.md#cpu-profiling)、
可変16-byte copy chainの同条件負荷は[開発手順](../development/performance.md#cpu-profile-workload)に従う。
この経路はRendererの公開APIや通常submitへETW依存や毎frameの計測を追加しない。

`profile_workload`の任意handshakeでは準備/warmup後に外部collectorが所有WPR sessionを開始し、
二つのWPR markerで計測処理の外側を囲む。markerでworking setをflushしない。
対象のQPC窓とmarker区間は同一ではなく、GO/DONEの配送やJSON処理・待機を含む差を記録する。
初期化を含める収集、測定loopだけの窓、native teardown後の正しさ確認を区別する。

SampledProfileのWeightは実行中CPU時間の標本推定で、呼び出し件数や関数一回の正確な時間ではない。
CSwitch/ReadyThreadから得るRunning、実行可能なReady、イベント待ちのWaitingは別々に集計し、
callerのbusy/yield/sleepによるpoll方針を測定条件に含める。
これはqueueのGPU timestamp、GPU完了までのlatency、表示FPSを代替しない。
実sampleのIP、対象PID/生存期間とImage_Loadの実baseからRVAを求め、
matching EXE/PDBによるinline/source帰属を確認する。未知symbolや端点、lost eventsをゼロに置き換えない。
既知RVAのoffline解決やCSV fixture試験と、実ETLのstack/source・欠落の受入は別の証拠である。
確認済み範囲と未実行項目は[現在の検証状況](../verification/current.md)へ記録する。

`tracy` featureを明示した場合は、これと独立に非管理者の手動CPU zoneを採取できる。
Graph begin/compile/解析、Vulkanのprepare・pass/draw準備・descriptor具体化、
record・pass/barrier・draw batch等のhost範囲へprivateなzoneを置く。
Graph構築のpass内overlapとexact-read圧縮、Vulkanのprepare prelude内のimport revision照合
resource lease取得と、その後のcanonical snapshot copyにも独立zoneを置く。
これらは既存のnative CPU prepare計測範囲を変更せず、Graph/APIの保証や寿命処理も省略しない。
既定offでzone専用コード・metadata・依存を除外し、通常submitのnative呼出し・同期・寿命・検証は変えない。
`Client::running()`のguardはcollectorの接続を意味せず、on-demand切断時のclient費用も別に確認する。

Bistroはwarm-upと回収後に接続し、明示した測定zoneの完了後にENDを受けて画像captureと通常終了へ進む。
native clientの終了処理が送信queueを排出し、collectorの自然終了・保存を待つ。helperは通常完了でDisconnect停止を要求しない。
traceに含まれるROI後のreadback/teardownは解析で除外し、frame markをzone送信完了のbarrierへ流用しない。
Tracy zoneのinclusive/selfはhostの経過時間であり、OS charged CPU、WPRのsampling weight、
GraphのGPU timestampや表示latencyとは別である。長いnative wrapper zoneは呼出しを囲む費用で、
driver内の関数帰属を確認したことにはならない。CPU/QPC/TracyとGPUの絶対時刻対応も新たに導入しない。
固定client/toolと収集・費用比較は[Tracy手順](../development/diagnostics.md#tracy-profiling)を参照する。

### Graphの任意計測

任意計測の `SubmissionMetrics::raster_draws` は、その提出で実行する Raster パスの draw 件数をコンパイル済み Graph から数える。Vulkan と D3D12 で同じ定義を使用する。

`set_profiling(true)`を明示した投入だけ、CPU prepare・record・submit・retireと
同一queue上のGraph全体のGPU timestampを採取する。buildとcompileは利用側で測る。
既定は無効で、通常submitにquery pool作成やCPU各phaseのtimerを追加しない。
無効へ戻しても、既に受理したsampleの所有・回収は変えない。

timestampは実queueの`timestampValidBits`と`timestampPeriod`を確認し、
上限付きのquery範囲を記録中・pendingのpayloadが保持する。
同じcommand bufferでquery reset、TOP_OF_PIPEの開始、Graph命令、BOTTOM_OF_PIPEの終了を記録し、
実Fence完了後に64-bit値とavailabilityをWAITなしで取得する。
未完了queryのresetや、結果取得のための毎frame待機は行わない。
値を結果へコピーしたらquery枠を返し、未読readbackに保持させない。

差分は有効bit幅のmoduloで扱う。submit前から回収までのCPU経過時間がcounterのwrap期間以上なら、
複数wrapを排除できないsampleとして未測定にする。これは保守的なRenderer側の測定方針である。
availability不足も時間ゼロとして扱わない。GPU時間はGraphの記録区間であり、
表示用submit・present/VSync待ち・画面への表示完了を含まない。
CPU retireはpayload整理、query取得、native実行枠のreset・返却を含み、Fenceでblockした時間を除く。
失敗したpollの反復費用はそのsampleに含めず、利用側のpoll全体時間と区別する。

Graph結果の`SubmissionMetrics`／`GpuTiming`は`crate::profiling`の二API共通型を使う。
#### パスごとの GPU 時間

`Runtime` と `WindowRenderer` は、実行枠が空いているときに
`set_pass_profiler(Some(collector.clone()))` で記録先を準備できる。
`PassProfiler::new(samples, max_passes, name_bytes)` は同時に保持する Graph 数、
各 Graph の実行パス数と名前の合計 UTF-8 バイト数を指定する。
有効化は従来どおり `set_profiling(true)` で行う。
`set_profiling(false)` は設定を保持し、`set_pass_profiler(None)` は全体計測用の 2 枠に戻す。
Runtime は既定で全 Graph を対象とする。WindowRenderer は
`frame_images_only()` を指定し、`export_frame_image` を行うフレームだけを採る。
同じ Runtime で背景転送が発生しても、提示と対応させる詳細計測枠を消費しない。
WebGPU は詳細計測に対応していない。

- 記録時にカリング後の名前を実行順にコピーする。Graph や結果の寿命に依存しない。
  未完了、回収待ち、利用者が保持中の標本が容量を共有し、超過は投入前に
  `TimingSamples` エラーとして返す。キャンセル時は格納枠を返す。
  完了処理が公開した標本は `collector.take()` で回収し、drop で再利用可能になる。
- N パスの Graph に開始、各パスの直後、最後の遷移後の終了を合わせて N+2 個記録する。
  Vulkan は同じ実行枠内で必要な範囲を reset し、動的レンダリングの外で
  [vkCmdWriteTimestamp2](https://docs.vulkan.org/refpages/latest/refpages/source/vkCmdWriteTimestamp2.html)
  の BOTTOM_OF_PIPE を境界に使う。D3D12 は DIRECT リストの EndQuery で書いた範囲だけを
  [ResolveQueryData](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12graphicscommandlist-resolvequerydata)
  で実行枠専用の読出しバッファへ解決する。どちらも実 Fence 完了後に読む。
- `passes()` は隣接境界の差、`tail()` は最後の境界から終了まで、`total()` は開始から終了まで。
  パス数が 0 のときは全体が末尾区間になる。各区間の時間変換に丸めが入る。
  先行バリアを含み、GPU 内の並行実行や計測命令の影響を受ける。パスを外したときの短縮量は別途比較する。
  [スギ林での計測](../verification/vegetation.md#sugi-gpu)を参照。

#### 表示の任意計測

表示側は独立した`Presenter::set_profiling(bool)`で有効にし、`profiling_enabled()`で要求を確認する。
有効化はtimestamp能力と固定容量を確認する準備境界であり、Graph計測を暗黙に有効にしない。
`take_profile()`は完了済みの`PresentationMetrics`をFIFOで一件ずつ返す。
まず提示枠が再利用できるかを調べ、空きがなければ `NotReady` を返す。
空きがあっても pending と未消費 sample の合計が `max_frames` に達している場合は acquire 前に計測容量の不足を返す。
利用側はpollとともにsampleを消費し、暗黙に計測結果を捨てたり領域を増やしたりしない。

表示sampleはsource準備、acquire、record、submit、present API、退役のCPU区間と、
表示用fullscreen命令だけのGPU timestamp区間を持つ。
表示submitが受理されれば、その後の表示要求が拒否されてもsampleを回収する。
したがってsample件数は`Presented`件数や画面へ到達したframe数の保証ではない。
acquire／presentのCPU時間にはnative呼出しのpacing費用を含め、GPU区間へ加算しない。
退役時間は成功した回収のquery取得・所有返却を含み、失敗したpollや明示waitのblock時間は含めない。

profilingを一度も有効にしなければ、専用query poolを作らず、通常frameに各phaseのtimerを加えない。
無効化は将来の記録だけへ適用し、既に受理したsampleの回収・所有は維持する。
準備済みquery領域は無効化のたびに破棄せず、明示変更／終了まで保持する。
query取得のために通常frameで待機せず、Graph計測と同じ実Fence・availability・有効bit幅の条件を使う。
これは計測の費用を有効時へ分ける設計であり、profiling有効時の無費用や性能優位を主張しない。
VulkanはTOP_OF_PIPE／BOTTOM_OF_PIPE、D3D12はDIRECT queueのBOP timestampで命令区間を囲む。
native markerの意味と同じworkload／設定を併記し、短い区間の差をshader専有時間や普遍的なAPI速度差へ読み替えない。

`memory_stats()`は要求時にVMA統計を取得する。登録済み、pending等で保持中、再利用可能なcacheの
論理byte数、stagingの要求byte・整列予約byte・high-water、VMA Allocationとblockの件数・byte数を分ける。
画像の論理byte数はpacked texel量であり、optimal imageのAllocation sizeでもprocess VRAM使用量でもない。
このVMA統計はdriverやSwapchainの確保を含まない。
対応Deviceでは`VK_EXT_memory_budget`を有効にし、同じ照会でheap別のcapacity、
VMA Allocation/block統計とnative process usage/budgetを記録する。memory typeが共有するheapを重複集計しない。
usageはdriverの推定、budgetは変動する目安であり、物理pageの常駐や次の確保成功を保証しない。
非対応ではusage/budgetを`None`とし、heap容量やVMAのfallback推定で補完しない。
`vkGetPhysicalDeviceMemoryProperties2`への直接照会とし、VMAの`EXT_MEMORY_BUDGET` flagは使わない。
統計のためにallocatorのbudget方針や通常frameの更新処理を変更しない選択である。
`bufferImageGranularity`と`nonCoherentAtomSize`も記録するが、両者を同じalignmentとして扱わない。
[Bistro の GPU への転送](../verification/assets.md#bistro-gpu-batches)で実測結果を扱う。
製品・性能用のLayer設定は`new_with_validation`で明示でき、既定値は`development-validation`の有無で選ぶ。
要求したmodeとLayerから実際に観測した設定、未確認の情報を区別して記録する。

## 参照する仕様

- [キューとホスト同期](https://docs.vulkan.org/guide/latest/queues.html)
- [投入・状態・失敗時の保証](https://docs.vulkan.org/refpages/latest/refpages/source/vkQueueSubmit2.html)
- [Lost Deviceの扱い](https://docs.vulkan.org/spec/latest/chapters/devsandqueues.html#devsandqueues-lost-device)
- [VMAのメモリmapping](https://gpuopen-librariesandsdks.github.io/VulkanMemoryAllocator/html/memory_mapping.html)
- [VMA Virtual allocator](https://gpuopen-librariesandsdks.github.io/VulkanMemoryAllocator/html/virtual_allocator.html)
- [Command資源の再利用](https://docs.vulkan.org/samples/latest/samples/performance/command_buffer_usage/README.html)

### ライトマップ用の副頂点ストリーム

標準 PBR のライトマップ付きプログラムは binding 1 に専用 UV を読む。通常の直接描画は float2、複数配置をまとめた描画は配置スロットを含む float3 を使う。Graph の構築時に宣言ストライドと主・副ストリームの頂点数を照合し、両方を頂点読み取りアクセスとして記録する。記録時は同じインデックスを用いる２つの vertex buffer をバインドする。ライトマップを使わない通常の PBR は主ストリームのみを使う。

<a id="directional-indirect-shadows"></a>

### 動的カプセルによる拡散間接光の遮蔽

標準 Forward+ と Visibility Buffer のライトマップ面で同じ評価式を使う。CPU は各カプセルの中点で拡散プローブを引き、再配置・可視距離・シナリオを反映した照度の定数項と一次項から、主方向とその強さを求める。一次項が相殺する場所では等方的な接地影に移行し、照度のない場所やボリューム外のカプセルは省く。

メッシュ資産が剛体・関節追従カプセルを持つ。標準描画は登録個体から必要容量を準備時に算出する。姿勢の更新成功時に関節追従形状と個体全体の影響球を更新し、ビューごとに影響球、次に各カプセルの両端を半径の 6 倍広げた箱で候補を絞る。本体が画面外でも影響が画面内に届けば残す。視点をまたぐ投影は保守的に全タイルを使う。

CPU は画面を縦横 16 分割し、各タイルの開始位置・件数、候補の索引列、カプセルごとの 3 テクセルを RGBA32F の表に格納する。フラグメントは当該タイルの候補だけを読み、最近点に置いた球と入射光の円錐の重なりを評価する。4〜6 半径で減衰させ、候補間の最大遮蔽を取る。関節の重なりに強いが、別方向の複数の遮蔽物や中間の薄壁は近似できない。

3 バックエンドでサイズを問い合わせられるテクスチャを使い、Graph の既存の upload・同期・退役を通す。全候補が全タイルに重なる場合を含め、予約量はカプセル N 件で 257 + 67N テクセル（行境界に丸める）。有効候補があれば予約サイズを転送するため、登録数は帯域にも影響する。現在の形式では単精度の索引を正確に表すため、予約可能数は最大 62,597 件で、デバイスの容量も満たす必要がある。容量不足はエラーで返す。定常フレームでは領域を拡張しない。

Forward+ の Half 合成では、タイル化したローカルライトの表を候補テクスチャ末尾の予約行へ Graph でコピーする。照明シェーダーが両方を同じ binding で読むため、カスケードと矩形ライト影を含めてもフラグメントのサンプル対象を WebGPU の基本上限 16 枚に収められる。

ビュー単位の既定は Full。Half は単一サンプルのビューで縦横を半分（端数切り上げ）にし、ライトマップ受影面の可視率、1024 倍した深度の整数部・小数部、幾何法線を RGBA16F に書く。D32 深度で手前の受影面を選ぶ。フル解像度で深度・法線の合う近傍を補間し、近傍がない場合や可視率の差が大きい場合はその画素を直接評価する。Off と、有効候補が 0 件のビューでは表の転送と追加パスを省く。4× MSAA の Half 指定はビュー作成時にエラーを返す。
