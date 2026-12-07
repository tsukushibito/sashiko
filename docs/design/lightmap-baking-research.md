# Sashiko — 高品質・高速・省メモリなライトマップベイクの技術調査

> この文書は2026年12月2日時点の調査資料です。本文の推奨構成やロードマップは当時の検討案であり、現在の仕様や実装状況を示すものではありません。現行の設計・採用判断は[静的サーフェスライトマップベイカーの設計](lightmap-baker.md)、最新の実測結果は[現在の検証状況](../verification/current.md)を参照してください。

- 調査整理日: 2026-12-02
- 対象: ゲーム向けの静的 Diffuse GI / Lightmap Baker（Godot 以外の OSS を中心とする）
- 想定: Rust + ash + Vulkan を用いる Sashiko。Baker は開発環境で実行し、Runtime はデスクトップ・モバイルを含めて低負荷とする。
- 文書の位置付け: 実装候補選定のための技術調査。実装仕様の確定や共通環境でのベンチマーク報告ではない。

## 1. 要旨

ライトマップの光輸送計算は、Unidirectional Path Tracing + Next Event Estimation (NEE) + Multiple Importance Sampling (MIS) を基準にするのが妥当である。ただし、これだけでベイク時間や実行時メモリを最適化できるわけではない。

**最も重要な設計方針は、必要な品質を保ちながら、光輸送を計算する位置数・位置ごとのサンプル数・最終的に格納するテクセル数をそれぞれ減らすこと。** この3つは異なる問題であり、別々に最適化できる。

推奨する基本構成は以下のとおり。

| 領域 | 推奨構成 | 主な参照先 |
|---|---|---|
| 光輸送 | Vulkan Ray Query + Path Tracing + NEE/MIS | [Glim][R01]、[PBRT][R10] |
| 光源選択 | Power-weighted sampling を基準とし、必要なら Light Tree | [Glim][R01]、[PBRT Light Sampling][R11] |
| サンプル数 | Progressive / Adaptive Sampling | [Frostbite][R12] |
| UV 展開 | xatlas + Chart-local UV | [xatlas][R07] |
| テクセル密度 | 事前ベイク + Chart 単位の再構成誤差評価 | [SSP 2002][R13]、[SSP 2004][R14]、[UVAtlas][R08] |
| Packing | グループ内の Chart をまとめて Packing | [Frostbite][R12]、[xatlas API][R09] |
| Denoising | OIDN RTLightmap + Chart-aware 処理 | [OIDN][R15] |
| 境界補正 | 有効サンプル位置補正、Least Squares Seam Stitching、Dilation | [Glim][R01]、[Frostbite][R12] |
| ベイク用メモリ | Tile / Batch 単位の処理、FP32 積算 | [lightbaker][R06]（キャッシュ等の参考） |
| 格納 | BC6H、ASTC HDR、必要に応じて RGBM 等 | [Wicked Engine][R02]、[The Witness][R18]、[astcenc][R19] |
| 品質保証 | 圧縮・復号後の再構成誤差と最終描画の評価 | 本文 §8 の提案 |

特に、テクセル密度を決める処理は Baker に組み込む価値が高い。テクセル数が減ることで、ベイク時間、Runtime VRAM、アセット容量、メモリ帯域の複数に恩恵がある。Runtime では原則として通常のテクスチャサンプリングを維持する。

## 2. 参照価値の高い資料と読む順番

優先度は Sashiko への適用可能性、公開情報の具体性、品質・速度・容量への効果に基づく定性的評価であり、OSS 間の性能順位ではない。

| 優先度 | 資料 | 種別 | 最初に調べる内容 |
|---|---|---|---|
| S | [Glim][R01] | OSS Baker | Rust/ash、Ray Query、Light Tree、Seam Stitching、UV Packing |
| S | [Precomputed GI in Frostbite][R12] | 商用エンジン技術資料 | 収束判定、Texel Sampling、位置補正、Chart Packing、Proxy、HDR 圧縮 |
| S | [xatlas][R07] / [API][R09] | OSS ライブラリ | Chart 生成・再 Packing、密度の指定、Padding、Block Alignment |
| S | [SSP 2004][R14] / [SSP 2002][R13] | 論文 | Bilinear Reconstruction を考慮した信号依存の UV 展開 |
| S | [UVAtlas][R08] / [IMT API][R22] | OSS 参照実装 | 信号から三角形単位の IMT を生成して UV 展開に反映する方法 |
| S | [OIDN RTLightmap][R15] | OSS ライブラリ | HDR Lightmap のノイズ除去と入力のスケーリング |
| A | [Wicked Engine][R02] / [ドキュメント][R23] | OSS エンジン | Progressive GPU Bake、BC6H 圧縮、Runtime 統合 |
| A | [Ray Guiding for Production Lightmap Baking][R16] | 論文 | 難しい間接光経路に対する分散低減 |
| A | [Precomputed Lighting in Call of Duty][R17] | 商用エンジン技術資料 | 光の成分分離、サンプルの妥当性、実行時コスト |
| A | [The Witness — Lightmap Compression][R18] | 開発者資料 | RGBM、量子化、ブロック圧縮との組み合わせ |
| A | [ands/lightmapper][R05] | OSS Baker | 階層的・選択的な空間補間による高速化 |
| A | [Cycles][R03] / [The Lightmapper][R04] | OSS Renderer / Add-on | 高品質の参照画像、ベイクの一連の工程 |
| B | [Open PGL][R20] | OSS ライブラリ | Path Guiding の構造。主に CPU 実装の参考 |
| B | [Memory Efficient Light Baking][R21] | 論文 | Vertex / Texture Hybrid による記憶量の削減 |
| B | [diharaw/lightmap-baking][R24] | OSS サンプル | CPU Embree を使う間接光 Baker、検証用の単純な実装 |
| B | [jer-nc/lightbaker][R06] | 実験的 OSS Baker | Tile Cache、Distance Field Shadow、Rust/wgpu |

読む順序は **Glim → Frostbite → xatlas → SSP 2004/UVAtlas → OIDN → Wicked Engine → Activision 関連資料** を推奨する。光輸送の数式や MIS の実装は並行して PBRT を参照する。

## 3. Godot 以外の OSS 実装

### 3.1. Glim — 第一の参照実装（S）

- リポジトリ: [z3y/glim][R01]
- ライセンス: MIT（リポジトリ表記）
- 用途: Unity 向け GPU Lightmapper。Rust、ash、Vulkan、Slang を採用。

公開 README に記載されている機能は以下のとおり。

| 項目 | 内容 |
|---|---|
| Hardware RT | `VK_KHR_ray_query` |
| Software RT | Compressed Wide BVH |
| 光源・マテリアル | 複数種の Light、Emissive Material の MIS |
| Denoising | OIDN 2.0 |
| Seam | Least Squares Solver による Stitching |
| UV | Hole Filling、Scale/Offset、Chart Splitting、LOD Chart Packing |
| Directional Lightmap | Non-Directional、Dominant Direction、Monochromatic L1 SH |
| Probe / Mixed Lighting | L2 SH Probe、Baked Indirect、Shadowmask 等 |
| 検証 | Unity を起動せず `test_bake` / `test_preview` でテスト可能 |

前回の調査では Light Tree 等の光源選択も参照候補として挙げた。詳細な木の構築・サンプリング PDF・MIS 整合性については、採用する commit のソースを実装前に確認すること。

Sashiko では Baker の Scene Import、Acceleration Structure、GPU Dispatch、Material Evaluation、Seam Solver の責務分離を優先して調べる。Unity 固有の資産形式や Meta Pass はそのまま採用する必要はない。

**参照価値:** 技術スタックが最も近い。README 自体が初期段階の実装であることを明示しており、成熟度や性能が他の Baker より優れることは未検証。

### 3.2. Wicked Engine（A）

- [ソースコード][R02]、[公式リポジトリ内ドキュメント][R23]
- エンジンに組み込まれた GPU Ray Tracing、Progressive Lightmap Bake、ベイク後 Denoising、BC6H 圧縮が参考になる。
- GPU が Hardware RT を持たない場合の Software RT パスも調査対象にできる。

Glim と異なり、既存の Renderer、リソース管理、Editor との統合を含めて検討できる点が有用。Baker の絶対性能や BC6H の品質を保証する比較測定はない。

### 3.3. Blender Cycles / The Lightmapper（A）

- [Cycles][R03] は高機能な Path Tracer。単体ではライトマップ専用の完成したゲーム向け Baker ではない。
- [The Lightmapper][R04] は Cycles を利用した Blender Add-on。UV、HDR 出力、Denoising、エンコードを含むパイプラインの参考になる。
- Sashiko の結果と比較する際には、受光側 Albedo の扱い、直接光・間接光の分離、光源の単位、BSDF、色空間、露出を合わせる。

コードの取り込みでは GPL と依存関係を個別確認する。まずは外部検証ツールとして扱うのが容易。

### 3.4. ands/lightmapper（A）

[ands/lightmapper][R05] は OpenGL の Hemicube ベースの単一ヘッダライブラリ。GPU Path Tracing の代わりとしてではなく、**空間的に疎な計算点を補間してテクセルを埋める技術**の参照実装として価値がある。

1. 粗い間隔で光輸送を評価する。
2. 階層的にサンプル間隔を細かくする。
3. 近傍値の差が閾値内なら補間し、そうでなければ実際に評価する。

README では例示シーンで約 3.3 倍、大きいライトマップでは条件次第で約 10 倍の高速化を報告している。独立した比較測定ではなく、Sashiko で同じ効果が得られるとは限らない。

細い影や局所的な照明を初期サンプルが捉えない場合は見落とすため、検証点、Geometry/Visibility の制約が必要。この技術単独では最終 Atlas のテクセル数は減らない。

### 3.5. その他の OSS（B）

| 実装 | 特徴 | 利用目的・制約 |
|---|---|---|
| [diharaw/lightmap-baking][R24] | Embree による CPU Path Tracing、OIDN、xatlas | 小さな基準実装の参考。商用規模の実績ではない。 |
| [jer-nc/lightbaker][R06] | Rust/wgpu、Software BVH、Tile Cache、太陽影の Distance Field、間接光 | 部分ベイク・格納表現の参考。実験段階で API/形式の安定性や品質は要検証。 |
| [Open PGL][R20] | 学習済み方向分布による Path Guiding | 主に CPU 用。Vulkan GPU への直接導入は想定せず、データ構造の参考とする。 |

OSS で公開されていることと、実製品向けに十分な性能・品質・保守性を持つことは別である。依存する場合は commit を固定し、LICENSE、依存ライブラリ、対応 GPU、テスト、メンテナンス状況を確認する。

## 4. ベイク高速化の技術

### 4.1. 基本的な光輸送アルゴリズム（S）

Non-Directional Diffuse Lightmap を想定すると、表面位置 `x`、法線 `n` に対する Irradiance は次式になる。

$$
E(x,n)=\int_{\Omega^+} L_i(x,\omega)\,(n\cdot\omega)\,d\omega
$$

Sashiko の既検討案である `E / π` を格納する場合、Lambertian Diffuse では受光側の Albedo を Runtime で乗算することで反射 Radiance を得られる。PBR の Diffuse BRDF が Lambertian 以外の場合は整合性を別途確認する。受光側 Albedo を除くことと、他の面の反射率を光輸送から除くことを混同しない。

Cosine-weighted Hemisphere Sampling では、連続的な入射 Radiance の積分に関して `E / π` の推定量はサンプルした Radiance の平均になる。点光源・理想的な Directional Light 等のデルタ分布は NEE などによって別途扱い、連続分布とデルタ分布を混同しない。

| 技術 | 効果・設計上の注意 |
|---|---|
| Hardware Ray Query | BVH traversal / 交差判定の高速化。GPU による実際の効果は要測定。 |
| NEE + MIS | 光源・BSDF の双方からサンプリングし、分散を低減。PDF と MIS weight を検証する。 |
| Light Tree | 多数の非一様な光源、Emissive Surface に有効。少数の光源では単純な CDF の方がよい可能性がある。 |
| QMC / Scrambled Sobol | サンプル分布を改善。次元割当と独立バッチを考慮する。 |
| Russian Roulette | 多重反射の低寄与経路を確率的に打ち切り、残存経路の重みを補正する。 |
| Wavefront / Megakernel | Shader 分岐、キュー管理、メモリトラフィックのトレードオフ。まず単純な実装を測定する。 |
| Progressive Bake | バッチごとに累積し、プレビューや収束判定に利用する。 |

参考: [PBRT 4th — A Better Path Tracer][R10]、[Light Sampling][R11]、[Glim][R01]。

### 4.2. Adaptive Sampling（S）

各テクセルの空間解像度を変えるのではなく、**同一テクセルで何サンプルの光輸送を計算するか**を最適化する。

- Welford 法などで Mean / Variance をオンライン更新する。
- 一定のサンプル数ごとに標準誤差を評価する。
- 絶対誤差と相対誤差を併用し、収束済みのテクセルを Active Queue から除外する。
- 最低・最大サンプル数を設け、まれな高寄与経路や暗部の早期収束を防ぐ。

独立な有限分散サンプルを仮定した停止条件の一例（Sashiko 向け提案）:

$$
SE=\sqrt{s^2/N},\qquad z\,SE\leq\epsilon_{abs}+\epsilon_{rel}|\mu|
$$

実際には RGB / Luminance の両方、近傍の安定性、独立バッチ等を検討する。QMC、Guiding 学習、相関のあるサンプルでは上の式を厳密な信頼区間と解釈しない。適応停止自体が推定量にバイアスを導入することにも注意する。

参考: [Frostbite][R12] の収束判定・サンプル処理。GPU では単純な分岐によるスキップと Queue Compaction の実時間を比較する。

### 4.3. Ray Guiding / Path Guiding（A）

[Ray Guiding for Production Lightmap Baking][R16] は、ライトマップのベイクを目的とした Guiding の研究である。光の到来しやすい方向を学習し、サンプリング分布を改善する。閉鎖的な室内、窓を経由する間接光、強い局所的な照明等では特に検討価値がある。

Light Tree は主に光源の選択、Guiding は入射方向や反射経路の選択を改善する。別の役割なので組み合わせられるが、学習や構築のオーバーヘッドがある。開放的な屋外や単純な光源構成では効果が小さい場合もある。

Guided PDF と基準の BSDF/Light PDF の混合、サポートの確保、訓練と評価の分離等を実装段階で確認する。まず通常の NEE/MIS + Adaptive Sampling を計測し、それでも収束が遅いシーンに導入する。

参考: [Open PGL][R20]。論文の効果は対象シーンや誤差指標に依存するので、一定倍率での高速化を前提にしない。

### 4.4. 空間的な適応サンプリング（A）

§3.4 の手法を GPU Path Tracing に応用し、滑らかな領域で少数の計算点から他のテクセルを再構成する。Irradiance Caching も類似の目的を持つが、サンプル再利用の空間や誤差モデルが異なる。

これは最終格納密度の最適化と独立した処理。Visibility の異なる面の間で補間しないこと、細い影や不連続を検出することが必要。前処理や追加検証 Ray の時間も含め、同品質の全テクセル評価に対する実測を行う。

### 4.5. Tile / Batch Processing と部分ベイク（A）

4096 × 4096 の Atlas に対して 1 texel あたり 64 B の一時データを持つと、それだけで 1 GiB になる。最終テクスチャよりも、Position/Normal、Accumulation、Variance、Ray Queue 等の中間バッファが大きくなる可能性がある。

- Tile または有効テクセルの Batch に限定して作業バッファを確保・再利用する。
- BVH / Scene Data は共有する。Tile Size は GPU 稼働率と Peak VRAM で選択する。
- Denoising では周辺の Halo を持つか、後工程で Chart 単位に処理する。
- Scene Hash、Geometry、Material、Light、設定、Baker Version 等をキャッシュの依存関係に含める。
- 間接光は遠くまで伝播するため、変更箇所の近傍 Tile のみの再ベイクは一般に厳密ではない。完全無効化できる経路と近似的な部分ベイクを分離する。

Tile 化は主としてベイク時メモリを減らす施策で、最終格納量は減らさない。キャッシュは再ベイクの高速化であり、初回ベイクの高速化と区別する。

## 5. テクセル密度・UV の自動最適化

### 5.1. 基本方針と段階

テクセル密度を Geometry の表面積のみで決めるのは初期値として合理的だが、最終決定にはライティング信号の再構成誤差を使用するべきである。

| 段階 | 内容 | 実装上の判断 |
|---|---|---|
| 1 | World-space 面積に基づく均一な texels/m | 必須の基準実装 |
| 2 | Geometry/Visibility に基づく初期密度・下限 | 細い遮蔽物、法線変化、接触部、UV 歪みを考慮 |
| 3 | Preliminary Bake と Chart 単位の誤差評価 | 自動最適化の主対象 |
| 4 | メモリ予算に基づく全体最適化 | 必要時に追加。局所誤差上限を優先する。 |
| 5 | Chart 内の Signal-aware UV / 細分化 | Chart 単位での効果を測定した後に判断 |
| 6 | Adaptive Virtual Texture / Page-based Resolution | 巨大シーンに必要な場合のみ。初期実装では不要。 |

線形密度 `d` (texels/m) と表面積 `A` (m²) から、理想的な有効テクセル数は `A × d²` に比例する。ただし UV distortion、Padding、丸め、Packing、圧縮ブロックの影響がある。

### 5.2. Signal-Specialized Parameterization（S: 調査、B: 導入）

- [Sander et al., 2002][R13] は格納対象の信号を高精度に再構成できるよう UV を最適化する。信号の方向ごとの変化を Integrated Metric Tensor (IMT) で扱い、信号の詳細が多い領域にテクセルを配分する。
- [Tewari et al., 2004][R14] は Piecewise Linear Reconstruction を考慮した指標により、GPU の Bilinear Filtering に近い再構成誤差を評価する。ライトマップへの応用ではこちらが特に重要。

2002 年論文は、対象とする信号・条件で同程度の再構成精度に必要なテクスチャ面積を約 1/4 にできる場合があると報告している。ライトマップの全シーンで 75% 削減できるという保証ではない。

概念的には、信号 `f(x)` の局所勾配から得られる 2×2 の対称な Metric Tensor を利用することで、勾配が大きい方向に多くの解像度を配分できる。2004 年手法では線形再構成の性質をより適切に考慮する。単なる勾配の大きさだけで密度を決める方式とは区別すること。一定の勾配を持つ信号は Bilinear Filtering で正確に再現できる場合がある。

### 5.3. Microsoft UVAtlas（S: 参照実装）

[UVAtlas][R08] は信号依存の UV 展開に利用できる MIT ライセンスの実装。2026-04-24 にリポジトリがアーカイブされており、新規プロジェクトへの直接依存は推奨されていない。Sashiko ではアルゴリズムの調査・比較用として優先する。

| API | 用途 |
|---|---|
| `UVAtlasComputeIMTFromPerVertexSignal` | 頂点信号から IMT を生成 |
| `UVAtlasComputeIMTFromPerTexelSignal` | テクセル信号（多次元にも対応）から IMT を生成 |
| `UVAtlasComputeIMTFromTexture` | 既存テクスチャから IMT を生成 |
| `UVAtlasComputeIMTFromSignal` | Callback による任意の表面信号から IMT を生成 |
| `UVAtlasCreate` / `UVAtlasPartition` | IMT を利用した Chart 分割・Parameterization |
| `UVAtlasPack` | 分割済み Chart の Packing |

参照: [UVAtlas Wiki][R22]、[IMT From Texture][R25]、[IMT From Signal][R26]。

利用イメージ: 通常の UV 展開 → 事前ベイク → 三角形ごとの IMT → UV 再展開 → Packing → Final Bake。

注意点: Triangle 単位の指標だけでは巨大な単一三角形内部に細かい密度分布を持てない。必要なら適応細分化等が必要。インスタンスごとの照明に特化した UV 変更は頂点データ共有を難しくする。UV 歪み、Chart 数、Padding と Runtime 属性の追加コストを含めて評価する。

### 5.4. xatlas と Chart 単位の解像度調整（S）

[xatlas][R07] は初期 UV 展開・Packing の第一候補。公開 API には `texelsPerUnit`、`padding`、`maxChartSize`、`resolution`、`bilinear`、`blockAlign` 等の制御がある。また複数 Mesh の Chart を同一 Atlas で扱える。[xatlas API][R09]

ただし、照明信号を解析して Chart ごとの最適密度を自動決定する機能を xatlas がそのまま提供するわけではない。独自の Resolution Optimizer と組み合わせ、Chart を個別にスケーリングできる Packing 経路を確保する。xatlas の再 Packing、外部 Packer、必要最小限の拡張を比較する。

### 5.5. Chart Resolution Optimizer の提案（S）

以下は調査結果に基づく Sashiko 向けの設計案であり、単一の既存実装の再現ではない。

#### 5.5.1. 最適化フロー

```mermaid
flowchart TD
    accTitle: チャート密度最適化の検討フロー
    accDescr: 形状と初期チャートから事前ベイクし、独立検証点で候補密度の再構成誤差を評価する。合格する最小密度をパックして本ベイクと圧縮を行い、圧縮後の品質が不足すれば追加サンプルや解像度を再検討する。
    A[Geometry / 初期 Chart] --> B[Geometry-based Density]
    B --> C[Preliminary Bake + 独立検証点]
    C --> D[候補密度ごとの再構成]
    D --> E{許容誤差を満たすか}
    E -->|不足| F[追加サンプル / 高解像度化]
    F --> D
    E -->|合格| G[最小の合格候補]
    G --> H[Global Packing + Final Bake]
    H --> I[Postprocess / Compression]
    I --> J{圧縮後の品質検証}
    J -->|合格| K[Runtime Lightmap]
    J -->|不足| F
```

1. Chart を World-space 面積と UV の局所歪みに基づいて初期化する。
2. 初期密度を基に候補を離散化する（例: 0.5×、0.707×、1×、1.414×、2×。数値は実装時に調整）。
3. 比較的粗い Monte Carlo ベイクを行う。同時に候補グリッドとは独立したサンプル点を確保する。
4. 各候補に対して最終 Runtime と同じ Bilinear Reconstruction をシミュレートする。
5. 面積重み付きの誤差、局所最大誤差、Visibility、最低密度などを評価し、合格する最小の候補を選択する。
6. 必要に応じて不確かな点だけ追加サンプルし、Chart の分割や密度の引き上げを行う。
7. Packing 後に Final Bake を行い、Denoising・Dilation・Mip・圧縮後の品質を再評価する。

事前ベイクは必ずしも低空間解像度である必要はない。低 SPP の比較的高密度なベイク、低密度＋疎な高精度検証点などを比較する。低密度の結果を補間しただけでは、その密度で観測できなかった細い影を判定できない。

#### 5.5.2. 誤差の評価

Chart `c` の候補密度 `r` の再構成結果 `L_r` と、独立に評価した参照信号 `L_ref` に対する誤差例:

$$
D_c(r)=\frac{\sum_i w_i\,\|L_{ref}(x_i)-L_r(x_i)\|^2}{\sum_i w_i}
$$

| 指標 | 目的 |
|---|---|
| Linear RGB RMSE | 色と強度の絶対的な誤差 |
| Relative Luminance Error（暗部の分母に下限） | HDR における相対的な誤差 |
| P95/P99 または Maximum Error | 局所的な影・ディテールの欠落防止 |
| Visibility / Normal discontinuity | 低密度で危険な領域の検出 |
| Surface Area / Projected Area | サンプリングの偏り補正と画面上の重要性 |
| Compression-aware Error | 圧縮後に品質を損なわないか確認 |

平均誤差だけで合否を決めない。Monte Carlo のノイズと空間再構成誤差を分離し、ノイズの大きい Chart は先にサンプルを追加する。検証点は独立にし、評価に使用するマテリアル・法線・露出を統一する。Directional Lightmap の場合は係数だけでなく法線方向を変えた復元 Irradiance を評価する。

#### 5.5.3. メモリ予算を使う場合（A）

各 Chart `c` の候補密度 `r_c` に対して、誤差 `D_c(r_c)`、実効コスト `M_c(r_c)` を定義する。概念上は次の離散最適化になる。

$$
\min_{\{r_c\}}\sum_c w_c D_c(r_c)
\quad\text{subject to}\quad M_{atlas}(\{r_c\})\leq B
$$

`B` は予算。`M_atlas` は有効テクセル数だけでなく Padding、Packing の空き、ページの丸め、圧縮ブロック、Mip、Chart Transform 等を含む。個別コストの和は近似値であり、最終 Packing で検証する。

初期実装は品質閾値方式で十分。厳格なメモリ制約が必要になった段階で、1 byte あたりの誤差改善量を使う Greedy 法や Lagrangian Relaxation 等を検討する。品質の下限を満たせない予算は警告する。

#### 5.5.4. 理論的な効果

基準密度が均一で、表面積の割合 `f` を線形密度 `k` 倍にしたとき、有効テクセル数の比はおおむね `(1-f) + f × k²` になる。

| 低密度化できる表面積 | 密度倍率 | 残存テクセル数 | 削減率 |
|---:|---:|---:|---:|
| 50% | 1/2 | 62.5% | 37.5% |
| 80% | 1/2 | 40.0% | 60.0% |
| 80% | 1/4 | 25.0% | 75.0% |
| 90% | 1/2 | 32.5% | 67.5% |

理論値。Padding、最低 Chart サイズ、Packing、事前ベイクの時間、追加検証、ベイク解像度と SPP の相互作用は含まない。実際に低密度化できる面積割合はシーンに依存する。

## 6. 最終ライトマップのメモリ最適化

### 6.1. Global Chart Packing（S）

Mesh 内で Chart を Packing し、その Mesh の矩形領域をさらに Atlas へ Packing する方式は空き領域が増える場合がある。Scene 全体、または Streaming Cell / Lightmap Group 内の Chart の形状を直接扱うことで効率を高める。

[Frostbite GDC 2018][R12] の Naboo の例（資料 p.103）:

| 項目 | Before | After |
|---|---:|---:|
| Atlas サイズ | 3316 × 4040 | 3316 × 3168 |
| 充填率 | 約 75% | 約 96% |
| Chart 数 | 約 263,000 | 同左 |
| Packing 時間 | — | 約 10 秒（2.6 GHz、CPU 1 Core） |

寸法から計算した Atlas 面積削減率は約 21.6%。実製品の事例であるが、現代の任意のシーン・Packer への性能保証ではない。資料ではサイズ順の配置や探索開始行の再利用など、Packing の高速化も説明されている。

Sashiko では Chart-local UV と配置情報を分離しておく。候補データモデル:

```rust
// 概念例。GPU ABI、精度、型幅は実装時に決定する。
struct ChartTransform {
    atlas_index: u32,
    // 正規化された Chart-local UV から Atlas UV への affine transform
    uv_matrix: [[f32; 2]; 2],
    uv_offset: [f32; 2],
}
```

Chart が Instance ごとに異なる配置を持つ場合は `instance_chart_base + local_chart_id` で参照できる。回転も transform に含める。固定配置のアセットでは、最終 UV を頂点に事前格納する方が安価な場合もある。

Chart ID や Transform の追加フェッチが Runtime の負荷になるため、UV 複製コスト、頂点キャッシュ、Draw/Instance Batching を含めて測定する。また全シーン一括 Packing は Streaming 粒度や差分更新を損なう場合があり、配置単位を無条件に最大化しない。

### 6.2. Lightmap Proxy Geometry（B）

[Frostbite][R12] は Lightmap UV 用の低ポリゴン Proxy を用い、その UV を表示用 Mesh / LOD に投影する。少ない Chart、低い Padding コスト、LOD 間の共有、低解像度 Lightmap での Self-shadowing の緩和が狙いである。資料では良い Proxy の作成にアーティスト作業が必要な場合もあると説明されている。

Sashiko では次の責務を分離して設計する価値がある。

- Render Mesh: 実際に表示する Geometry。
- Receiver Mesh: Lightmap のサンプル位置・法線・UV の基準。
- Occluder / Transport Mesh: Ray Intersection と Material Evaluation の対象。

簡略化された Receiver が実際の Occluder 内部に入るなど、両者の不一致は別のアーティファクトを生む。薄壁、窓、接触面、開口部、Material Boundary は簡略化に注意する。初期実装では同一 Mesh を用い、Proxy を導入する場合に境界条件を検証する。

### 6.3. 照明信号の成分分離（S: 設計、A: 拡張）

[Call of Duty: Infinite Warfare][R17] の技術資料は、ライティング成分を分けることによるベイク時間・品質・メモリの改善を説明している。[Frostbite][R12] でも Battlefront II の Lightmap は間接光を主に保持し、Sky を除く直接光は動的に計算する例が示されている。

| 成分 | 空間周波数の傾向 | 格納・計算候補 |
|---|---|---|
| 多重反射の Diffuse GI | 低いことが多い | 低密度 HDR Lightmap |
| 1 Bounce / Sky Lighting | 低〜高 | 適応密度 HDR Lightmap |
| 接触遮蔽 | 局所的に高い | 適応密度、補助 AO、Runtime 表現 |
| 太陽・局所光源の直接影 | 高い場合がある | Baked Direct、Shadowmask、Runtime Shadow、Distance Field 等 |
| 方向依存の間接光 | 空間・角度の両方 | Directional Lightmap / SH 等 |

| 方式 | Runtime 負荷 | メモリ・品質上の特徴 |
|---|---|---|
| Full Baked Diffuse | 低い | 直接影の空間周波数に合わせると高密度化する場合がある。 |
| Indirect-only | 直接光・Shadow 分が増加 | 低密度化しやすい。動的オブジェクトとの直接光の整合性を取りやすい。 |
| Mixed / Shadowmask | 中間 | Mask の追加容量と Mixed Lighting の制約がある。 |

Sashiko では Bake Output の直接光と間接光を論理的に区別し、Full Baked と Indirect-only の双方を扱える設計を優先する。実際に Runtime で別々のテクスチャを常時保持する必要はない。Sky の直接寄与もどちらに含めるか明示し、二重計上を防ぐ。

AO を Baked GI にそのまま乗算すると遮蔽を二重計上する可能性がある。Distance Field Shadow は鋭い影の輪郭には有効な場合があるが、複雑な Penumbra や動的変更を一般的に再現できるものではない。

### 6.4. Vertex / Constant / Texture Hybrid（B〜C）

[Memory Efficient Light Baking][R21] は、頂点補間で十分な部分は Vertex Lighting、そうでない部分は Texture を使う自動的な方式を提案する。Sashiko でも Constant RGB、低解像度 Lightmap、Vertex Lighting 等を候補にできる。

ただし圧縮済み Lightmap と比較すると、高密度 Mesh では頂点属性の方が大きくなり得る。Instance ごとに照明が異なる場合、Vertex Buffer の共有にも影響する。Shader 分岐・属性追加・Seam まで考慮した実効バイト数で比較する。通常の Texture 方式を保つ方が低リスクなため、初期実装からは除外する。

### 6.5. HDR フォーマット・圧縮（S）

ベイク中の精度、編集用の中間成果物、Runtime の格納形式を分離する。FP32 の Accumulation を使い、必要に応じて中間データを FP16 等で保存する。Runtime には HDR 圧縮形式を優先する。

4096 × 4096 の単一テクスチャ、Mip なしの理論サイズ:

| フォーマット | ビット/texel（公称） | 容量 |
|---|---:|---:|
| RGBA32F | 128 | 256 MiB |
| RGBA16F | 64 | 128 MiB |
| RGB9E5 / R11G11B10F | 32 | 64 MiB |
| BC6H / ASTC HDR 4×4 | 8 | 16 MiB |
| ASTC HDR 6×6 | 約 3.56 | 約 7.12 MiB |
| ASTC HDR 8×8 | 2 | 4 MiB |

ASTC 6×6 は 683×683 ブロック × 16 B で計算。他は表の寸法で整数ブロックになる。Mip、Directional Texture、Alignment、GPU Allocation 等は含まない。完全な Mip Chain の容量は非圧縮で概ね +1/3。ブロック圧縮では小さい Mip の丸めも加わる。

| 対象 | 推奨候補 | 注意点 |
|---|---|---|
| Desktop | BC6H unsigned HDR | 正の RGB Irradiance に適する。負値が必要な係数は別方式を検討。 |
| Mobile (対応機種) | ASTC HDR 4×4 / 6×6 / 8×8 | HDR 対応は LDR ASTC と別。ブロックサイズごとに品質確認。 |
| HDR 圧縮非対応 | RGBM + ASTC LDR / ETC2 等 | Range、量子化、補間と復号の順序に注意。 |
| 非圧縮の軽量 HDR | RGB9E5 / R11G11B10F | 精度・表現範囲・Filter 対応を確認。 |

Vulkan では `textureCompressionBC`、`textureCompressionASTC_HDR` 等の Feature と、使用する個別 VkFormat の Sampling / Linear Filtering 等の Format Feature を確認する。符号付き Directional Coefficient は単純な unsigned RGB とは分ける。物理単位の大きさに応じた固定スケールも必要に応じて使う。

参考: [Wicked Engine][R02]、[Arm astcenc][R19]、[Vulkan Format 仕様][R27]、[The Witness][R18]。

### 6.6. 圧縮を考慮した後処理（S）

- Chart-aware Dilation を行い、Runtime が実際に参照する Padding は正しい境界値で埋める。
- 別 Chart を混ぜる Mip 生成を避ける。想定最大 Mip で必要な余白や Atlas の LOD 制約を設ける。
- 圧縮ブロックの配置を意識する。xatlas の `blockAlign` は 4×4 向けで、ASTC 6×6/8×8 にそのまま最適とは限らない。
- Frostbite が紹介するように、ブロック内の未使用・未参照テクセルを有効値の平均等で埋め、無意味な値による圧縮範囲の拡大を抑える。
- RGBM のような非線形エンコードは、補間後に復号すると線形 HDR の補間と一致しない場合がある。
- 最終的な検証は GPU が復号・補間する値、あるいはそれと同等の結果で行う。

参考: [Frostbite][R12]、[The Witness][R18]。

## 7. ライトマップ特有の品質問題

Path Tracer が物理的に正しくても、UV-space Rasterization やサンプリング位置に問題があれば、品質は低下する。特に低密度化を進める場合は以下の処理を重視する。

| 問題 | 主因 | 対策候補 |
|---|---|---|
| Texel Coverage | 中心点が Triangle 内にない | Conservative Coverage、Triangle 内の代表点 / 複数サンプル |
| Self Intersection | 浮動小数誤差・Ray Origin | Geometry Normal を用いる頑健な Offset |
| Invalid Receiver | 粗いテクセル・重複・裏面・Proxy 不一致 | 妥当性判定、受光点の補正、必要な再評価 |
| Light Leaking | 薄い壁、異なる面間の補間、無効テクセル | Visibility・Chart 制約、正しい Sampling Location |
| Shadow Terminator | Shading Normal と Geometry Normal の不一致 | 幾何学的整合性を保つ補正・Sampling |
| Seam Artifact | Chart 間の独立な Sampling/Filtering | Least Squares Stitching、境界の再評価 |
| Denoising Artifact | 異なる Chart の値の混入 | Chart ごとの処理、有効領域の拡張、境界検証 |
| Mip / Block Bleeding | Padding 不足、Block や Mip の混入 | Chart-aware Mip、Block Alignment、復号後検証 |

### 7.1. OIDN RTLightmap（S）

[Open Image Denoise][R15] の `RTLightmap` は HDR Lightmap および正規化された Directional Coefficient 向け。一般的な `RT` Filter とは別の Filter Type である。

- `color` / `output`: 1〜3 channel。
- HDR 非負の RGB または `directional=true` の正規化された符号付き係数。
- `inputScale` は Denoiser が解釈する値のスケールに合わせて設定する。
- `RTLightmap` は汎用 `RT` と異なり、Albedo/Normal の補助入力や Chart ID Mask を直接受け付けない。

したがって、Atlas 全体に無条件で適用するのではなく、Chart 単位または周囲を適切に拡張した入力を作る。Halo、無効テクセル、Directional Coefficient の正規化・復元、Seam Stitching との順序を検証する。ノイズ除去が細い影を消さないよう、参照ベイクとの比較も行う。

## 8. 推奨アーキテクチャと検証計画

### 8.1. Baker の構成

```mermaid
flowchart TD
    accTitle: ライトマップベイカーの構成案
    accDescr: シーンからチャートと加速構造を作り、事前ベイクで密度を決めてパックする。GPU光輸送と積算、後処理、ミップ生成と圧縮を経て品質を検証し、不合格なら密度の検討に戻る。
    A[Scene Snapshot] --> B[Geometry / UV Chart Generation]
    A --> C[BLAS / TLAS + Light Samplers]
    B --> D[Preliminary UV / Density]
    D --> E[Preliminary Bake / Reference Samples]
    C --> E
    E --> F[Chart Resolution Optimizer]
    F --> G[Chart Packing]
    G --> H[Texel Coverage / Receiver Generation]
    H --> I[GPU Light Transport / Progressive Sampling]
    C --> I
    I --> J[Adaptive Sampling / Accumulation]
    J --> K[Denoise / Seam Stitch / Dilation]
    K --> L[Chart-aware Mip / Encode / Compress]
    L --> M[Quality Validation]
    M -->|pass| N[Runtime Asset]
    M -->|fail| F
```

基本構成は Rust + ash の独立した Offline Baker。Runtime の GPU 機能とは切り離し、Baker は Hardware RT のある GPU を優先して利用できるようにする。Software RT や CPU Reference Backend は必要になった時点で追加する。

責務の分離案:

| コンポーネント | 責務 |
|---|---|
| Bake Scene | Geometry、Material、Light、Asset Identity の Snapshot |
| Geometry / Charts | UV 展開、Chart ID、Receiver/Occluder 情報 |
| Resolution Optimizer | 事前ベイク、候補密度、誤差と容量の評価 |
| Atlas Packer | Chart 配置、Padding、Block Alignment、Group 管理 |
| Light Transport Backend | BVH、Ray Query、Integrator、Light Sampling |
| Bake Scheduler | Tile/Batch、Progressive Accumulation、Adaptive Sampling、Cache |
| Postprocessor | Denoising、Seam、Dilation、Mip |
| Encoder / Validator | HDR 格納、圧縮、復号後誤差、アセット出力 |

### 8.2. 実装ロードマップ

| Phase | 実装内容 | 完了条件（目安） |
|---|---|---|
| 1 | xatlas、World-space 均一密度、Chart ID / 配置の分離 | UV の非重複、面積・密度・Coverage を検証できる。 |
| 2 | Vulkan Ray Query、FP32 Path Tracing、Tile/Batch の基本 | 参照シーンで物理量が一致し、巨大な一時 Atlas を要求しない。 |
| 3 | NEE、MIS、QMC、Russian Roulette、基本 Light Sampling | 光源種別、PDF、エネルギーの検証ができる。 |
| 4 | Receiver 補正、RTLightmap、Seam Stitching、Dilation | 薄壁や Chart 境界に対する回帰テストが通る。 |
| 5 | Adaptive Sampling、Progressive Preview | 固定 SPP と同程度の品質で時間を比較できる。 |
| 6 | Global / Group Chart Packing、BC6H / ASTC HDR | 復号後の品質、Atlas 実容量、Runtime のコストを測定できる。 |
| 7 | Geometry-based 初期密度、事前ベイクによる Chart 密度自動最適化 | 同品質の均一密度より時間・容量を削減できるか評価する。 |
| 8 | 部分ベイク、依存関係キャッシュ、予算ベース最適化 | 初回と再ベイクを分離し、誤ったキャッシュ再利用を検出できる。 |
| 9 | Light Tree の高度化、Guiding、空間的な適応サンプリング | 難しい光輸送シーンで同品質の時間を改善できる。 |
| 10 | Proxy、Signal-aware UV、Hybrid、Virtual Texture | 基本構成では解決できないボトルネックに対してのみ追加する。 |

Phase 1〜7 を基本目標とし、後続フェーズは測定結果に基づいて選ぶ。前回の調査における Phase 番号を再整理した。Tile/Batch の基本機能は Peak VRAM 問題を早期に回避するため前倒しし、完全なキャッシュや差分更新は後段に分離している。

### 8.3. 品質・速度・メモリの評価

主評価は Rays/sec ではなく **Time to Quality / Final Bytes / Peak Bake VRAM** とする。高 SPP・高解像度・非圧縮・可能なら独立実装を用いた基準を作る。基準自体の収束を確認し、必要に応じて誤差を区間で表す。

| 分類 | 記録する指標 |
|---|---|
| 光輸送 | Linear HDR RMSE、Relative Luminance Error、RGB/法線方向別誤差 |
| 視覚品質 | 同一カメラ・露出での SSIM、P95/P99、細い影、Seam、Light Leak |
| 初回ベイク | UV 生成、事前ベイク、BVH、光輸送、後処理、圧縮を含む全時間 |
| 再ベイク | 編集後の時間、再利用率、無効化の正確性 |
| GPU | Peak VRAM、Rays/sec、Occupancy、Active Queue Size |
| 格納 | Atlas 数、実寸法、充填率、圧縮後の GPU Bytes、Mip、Chart Transform、配布サイズ |
| Runtime | GPU Frame Time、Texture/Buffer Fetch、追加 Shadow の費用、メモリ帯域 |

検証シーンの例:

| シーン | 主に検証する技術 |
|---|---|
| 平面、解析的な照度が求められる光源 | 単位、Lambertian、NEE/MIS、Energy Conservation |
| Cornell Box / 色移り | Multi-bounce、Albedo、参照 Path Tracer との整合 |
| 小さな窓・暗い隣室 | Adaptive Sampling、Guiding、低寄与・高エネルギー経路 |
| 太陽の細い影、薄壁、接触部 | Preliminary Bake の検出漏れ、Visibility、Leak |
| 多数の小 Chart・高密度 Mesh | Packing、Proxy、Padding、Mip/Block Bleeding |
| 多数の Instance / LOD | Chart Transform、頂点共有、Runtime 負荷 |
| HDR 屋外＋暗い屋内 | FP16 Range、HDR 圧縮、相対誤差、Tone Mapping |
| 大規模 Scene / Streaming Cell | Tile VRAM、Group Packing、Cache Invalidations |

比較は各最適化を独立に有効化する Ablation Test と組み合わせる。例えば「均一密度＋固定 SPP」「均一密度＋Adaptive Sampling」「Chart 自動密度＋Adaptive Sampling」「さらに圧縮」と段階的に比較し、事前ベイク・Packing・圧縮にかかった時間も計上する。

### 8.4. 削減効果とトレードオフのまとめ

| 手法 | 初回ベイク時間 | ベイク VRAM | Runtime 容量 | 主なリスク |
|---|---|---|---|---|
| Hardware RT + NEE/MIS | 大きく改善し得る | 構成依存 | 原則不変 | 対応 GPU、Integrator の正確性 |
| Adaptive Sampling | 改善し得る | 統計・Queue が必要 | 不変 | 早期収束、希少経路 |
| 空間的な適応サンプリング | 改善し得る | 構成依存 | 単独では不変 | 未観測の影、補間バイアス |
| Chart 密度最適化 | 前処理を含め要測定 | 改善し得る | 改善し得る | 解像度不足、ノイズへの過適応 |
| Global Chart Packing | Packing コスト増の場合あり | 構成依存 | 改善し得る | Streaming、Chart Transform |
| Denoising | 少ない SPP で済む場合あり | 入出力/Halo が必要 | 不変 | 細部の消失 |
| Tile / Cache | 再ベイクを改善し得る | Tile 化で改善 | 不変 | 依存関係・境界処理 |
| HDR 圧縮 | 圧縮時間が追加される | 圧縮処理に依存 | 大幅に改善し得る | 圧縮誤差、対応機種 |
| Signal-aware UV | 前処理増、Final Bake は減り得る | 構成依存 | 改善し得る | UV 歪み、頂点追加、Instance 共有 |
| Indirect-only | 信号次第で改善 | 構成依存 | 改善し得る | Runtime Direct / Shadow 負荷増 |

これらは定性的な期待効果であり、同時に改善することを保証しない。最適な組み合わせは品質閾値、Target GPU、シーン特性に依存する。

## 9. 結論

まず Glim と Frostbite を中心に、安定した GPU Path Tracing、ライトマップ専用の境界処理、Adaptive Sampling を実装する。UV は xatlas を基準にしつつ、Chart 配置を柔軟に変更できるようにしておく。次に、Preliminary Bake と独立検証点によって Chart 単位の解像度を自動決定し、Global Packing と HDR 圧縮に接続する。

**Sashiko の開発リソースは、高速な光輸送計算だけでなく、必要なライティング情報量を自動的に決定する機構に重点配分することを推奨する。** これによってベイク時と Runtime の双方に改善の余地が生まれる。Chart 内の非均一 UV、Vertex Hybrid、Virtual Texture は、通常の圧縮 Lightmap で満たせない要件が実測で判明した場合の拡張とする。

### 調査の限界・設計上の前提

- 公開 README、公開 API、公式技術資料、論文の情報を基に整理した。主要資料の一部は整理時に再確認したが、全リポジトリの全ソース監査、commit 固定での再現実験、独自ベンチマークは行っていない。
- 各 OSS の速度・品質を同一シーン、同一 GPU、同一誤差基準で比較した結果ではない。報告値と理論的な試算は本文で区別している。
- 参照優先度、ロードマップ、Chart Resolution Optimizer の詳細、Baker のコンポーネント分割は調査に基づく設計提案であり、確定仕様ではない。
- 自動密度最適化、圧縮後の品質保証、ベイク時間・メモリ予算の全体最適化を一体として提供する成熟した OSS Baker は、今回の範囲では確認できなかった。既存技術を組み合わせ、検証する必要がある。
- 具体的な GPU、シーン規模、許容画質、Directional Lightmap の有無、Runtime の直接光予算は未確定である。閾値、サンプル数、圧縮形式は計測に基づいて決定する。

## 10. 参考文献・リンク集

優先的に参照すべき資料を太字にした。本文のリンクも対応する同一資料へ遷移する。

| ID | 資料 | 内容 |
|---|---|---|
| R01 | **[Glim — GPU Lightmapper][R01]** | Rust/ash/Vulkan の参照実装 |
| R02 | [Wicked Engine][R02] | GPU Baker とエンジン統合 |
| R03 | [Blender Cycles][R03] | 光輸送の参照実装 |
| R04 | [The Lightmapper][R04] | Cycles を利用した Bake Add-on |
| R05 | [ands/lightmapper][R05] | Selective Hierarchical Interpolation |
| R06 | [jer-nc/lightbaker][R06] | Rust/wgpu、Tile Cache、SDF Shadow |
| R07 | **[xatlas][R07]** | Chart Generation / Packing |
| R08 | **[Microsoft UVAtlas][R08]** | Signal-aware Parameterization の実装 |
| R09 | [xatlas public API header][R09] | PackOptions の詳細 |
| R10 | [PBRT 4th — A Better Path Tracer][R10] | NEE/MIS 等の基礎 |
| R11 | [PBRT 4th — Light Sampling][R11] | Light Selection と分布 |
| R12 | **[O’Donnell, Precomputed Global Illumination in Frostbite, GDC 2018][R12]** | Production Bake、SH、収束、Proxy、Packing、圧縮 |
| R13 | **[Sander et al., Signal-Specialized Parametrization, 2002][R13]** | 信号依存 UV の基本理論 |
| R14 | **[Tewari et al., Signal-Specialized Parameterization for Piecewise Linear Reconstruction, 2004][R14]** | 線形再構成誤差に基づく UV 最適化 |
| R15 | **[Intel Open Image Denoise — RTLightmap][R15]** | Lightmap 専用 Denoising |
| R16 | [Silvennoinen, Ray Guiding for Production Lightmap Baking, 2019][R16] | Production 向け Ray Guiding（Activision 公開ページは 2020 年） |
| R17 | [Iwanicki, Precomputed Lighting in Call of Duty: Infinite Warfare, 2017][R17] | 照明成分の分離と Runtime |
| R18 | [Castaño, Lightmap Compression in The Witness, 2016][R18] | HDR エンコード・圧縮 |
| R19 | [Arm astcenc][R19] | ASTC Encoder |
| R20 | [Intel Open Path Guiding Library][R20] | Path Guiding 参照実装 |
| R21 | [Schäfer et al., Memory Efficient Light Baking, Computers & Graphics 36(3), 2012][R21] | Vertex / Texture Hybrid |
| R22 | [UVAtlas API overview][R22] | IMT と Partition API |
| R23 | [Wicked Engine Documentation][R23] | Lightmap Baking セクション |
| R24 | [diharaw/lightmap-baking][R24] | CPU Embree Baker |
| R25 | [UVAtlasComputeIMTFromTexture][R25] | Texture から IMT を生成 |
| R26 | [UVAtlasComputeIMTFromSignal][R26] | Callback から IMT を生成 |
| R27 | [Vulkan Specification — Formats][R27] | GPU フォーマットの定義 |

[R01]: https://github.com/z3y/glim
[R02]: https://github.com/turanszkij/WickedEngine
[R03]: https://github.com/blender/cycles
[R04]: https://github.com/Naxela/The_Lightmapper
[R05]: https://github.com/ands/lightmapper
[R06]: https://github.com/jer-nc/lightbaker
[R07]: https://github.com/jpcy/xatlas
[R08]: https://github.com/microsoft/UVAtlas
[R09]: https://github.com/jpcy/xatlas/blob/master/source/xatlas/xatlas.h
[R10]: https://pbr-book.org/4ed/Light_Transport_I_Surface_Reflection/A_Better_Path_Tracer
[R11]: https://pbr-book.org/4ed/Light_Sources/Light_Sampling
[R12]: https://media.contentapi.ea.com/content/dam/eacom/frostbite/files/gdc2018-precomputedgiobalilluminationinfrostbite.pdf
[R13]: https://hhoppe.com/proj/ssp/
[R14]: https://hhoppe.com/proj/ssplinear/
[R15]: https://www.openimagedenoise.org/documentation.html#rtlightmap
[R16]: https://research.activision.com/publications/2020-01/ray-guiding-for-production-lightmap-baking
[R17]: https://research.activision.com/publications/archives/precomputed-lighting-in-call-of-dutyinfinite-warfare
[R18]: https://www.ludicon.com/castano/blog/2016/09/lightmap-compression-in-the-witness/
[R19]: https://github.com/ARM-software/astc-encoder
[R20]: https://github.com/OpenPathGuidingLibrary/openpgl
[R21]: https://doi.org/10.1016/j.cag.2011.12.001
[R22]: https://github.com/microsoft/UVAtlas/wiki/UVAtlas
[R23]: https://github.com/turanszkij/WickedEngine/blob/master/Content/Documentation/WickedEngine-Documentation.md
[R24]: https://github.com/diharaw/lightmap-baking
[R25]: https://github.com/microsoft/UVAtlas/wiki/UVAtlasComputeIMTFromTexture
[R26]: https://github.com/microsoft/UVAtlas/wiki/UVAtlasComputeIMTFromSignal
[R27]: https://docs.vulkan.org/spec/latest/chapters/formats.html
