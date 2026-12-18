# Bistro素材

Amazon Lumberyard Bistro（Amazon Lumberyard、2017年）、NVIDIA Open Research Content Archive (ORCA)。
[公式配布ページ](https://developer.nvidia.com/orca/amazon-lumberyard-bistro)と
[CC-BY 4.0](https://creativecommons.org/licenses/by/4.0/)に従い、出典と変更内容を保持する。
原本の[ライセンス全文](source/LICENSE.txt)、[READMEと引用情報](source/README.txt)、
[CHANGELOG](source/CHANGELOG.txt)はbyteを変更せず通常Gitで管理する。

| 場所 | 内容 | byte数 |
|---|---|---:|
| `source/Bistro_v5_2.zip` | 公式配布原本。屋外・屋内FBX、元DDSの全mip、付属文書、環境HDRを含む | 894,377,473 |
| `converted/BistroExterior.gltf`、`BistroExterior.bin`、`textures/` | 検証済み屋外glTF・buffer・405 PNG、計407ファイル | 851,291,697 |
| `environment/san_giuseppe_bridge_4k.hdr` | 原本からbyteを変えず取り出した、直接利用する環境画像 | 23,695,717 |

上記409ファイル、合計1,769,364,887 byteをGit LFSで管理する。
[manifest.json](manifest.json)が各パス・byte数・SHA-256を固定する。
素材のLFSポインタをGitで管理し、実体はoriginのLFSストレージで共有する。
検証JSON・ライセンス・本書は通常Gitで管理する。屋内を原本ZIPに保持することは屋内描画を受入範囲へ追加する意味ではない。

環境画像はGreg Zaalによる[San Giuseppe Bridge / Poly Haven](https://polyhaven.com/a/san_giuseppe_bridge)、
[CC0](https://polyhaven.com/license)として出典を保持する。同梱版は現在の配布版とのbyte一致を検証していない。

標準のシーンビューアーでは[100,000 lx の晴天モデル](../../docs/viewer.md#standard-daylight)を使います。[カメラと材質の検査条件](conditions.json)は同じディレクトリにあります。

変換でDDSのbase mipをPNG化し、BC5 normalの正Z復元・DirectXからの緑成分反転、
明示的PBR/alpha recipe、重複面の頂点分離、raw normal保持を行った。
元DDSの全mipをPNGへ収録したとは扱わない。使用中2材質は[alphaの確定方針](../../../../../docs/design/implementation-policy.md#bistro-alpha)に従い、
元alphaを保持して不透明化しない。元DDSの全mipでalpha 0を確認し、窓・瓶の近景比較とFalcor一次ソースを記録した。
mesh/materialは保持する。このglTFは検証用の中間形式であり、利用側の
[runtime cookとForward PBR](../../docs/bistro.md#bistro-pbr)へ入力する。
cookは正規化したnormalからMikkTSpace tangentを生成し、元DDSの全mipを読み戻す。
405画像の3,529 mipは展開後RGBA8で5,011,178,404 byteとなるため、生成物と実行時の準備容量は
このLFS配布量とは別に扱う。cook生成物は担当課題の作業場所に置き、原本・中間形式を上書きしない。
Vulkan/D3D12の実行・比較・計測の確認範囲は[二 API の描画試験](../../../../../docs/verification/runtime.md#crate-integration)を参照する。
詳細と完全性の証拠は[現在の検証結果](../../../../../docs/verification/bistro.md#bistro-assets)を参照する。

取得はルートから次を実行する。Git LFSを先にインストールし、Beadsと共用する追跡済みhooksを使う。

```powershell
git config --local core.hooksPath .beads/hooks
git lfs install --local --skip-repo
git lfs pull --include="verification/scenes/renderer/assets/bistro/**" --exclude=""
python -B verification/scenes/renderer/pipeline/bistro/verify_lfs_assets.py
```

`git lfs install --force`で共用hookを置換しない。
`bd hooks install --beads`はBeadsマーカー外のLFS処理を保持する。
素材不要のclone/pullでは`GIT_LFS_SKIP_SMUDGE=1`を設定し、必要になってから`git lfs pull`する。
通常CIは素材を取得せず、manifestと全LFSポインタの対応を検査する。
原本の展開、変換の再実行、tool取得は[開発手順](../../docs/bistro.md#bistro-preparation)に従う。
作業用`.tools/bistro/`、Blender本体、host用blend/NPZや診断出力はGit管理対象外である。
