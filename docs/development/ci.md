# 継続的インテグレーション

<a id="ci-coverage"></a>

## CI が選ぶ検証範囲

[ワークフロー](../../.github/workflows/ci.yml)の `changes` ジョブは、push・PR の[変更判定](../../ci/select_checks.py)を実行し、パスごとの選択理由を記録します。追加・削除の双方を照合し、複数の領域を変更した場合は必要な検証を合わせて起動します。未知の入力、比較元を取得できない変更、新規ブランチ、CI ワークフロー・共通描画基盤・Cargo 設定の変更は自動実行の全構成で検証します。

| 変更の例 | 実行する検証 |
|---|---|
| `verification/scenes/effects/src/` だけの変更 | 共通の Rust 検査に加え、Linux の Vulkan、Windows の Vulkan＋D3D12 で `post` と `vfx` を Clippy の対象にします。アセット変換や表示専用のジョブは追加しません。 |
| `verification/scenes/frame/` のソースやシナリオ | 通常は CPU で経路とレシピをテストします。`native` 構成の検査・計測ホストは `quality-capture` で生成済みのシェーダーを埋め込むため、手動の `cooked-shaders` 内で Clippy を実行します。画素と GPU の時間は実機で確認します。 |
| ルートの `AGENTS.md`、`.agents/skills/*/SKILL.md`、`.beads/README.md`・`.beads/PRIME.md`、制作ガイド・開発手順・設計と `docs/verification/` 直下の Markdown、`examples/rainbound-hart/README.md` と描画シーンの `docs/` 直下の Markdown、`verification/` と Physics Lab、Animation Lab の README、文書索引、設計 PDF | 文書ジョブで mdBook の HTML、ローカルリンク・画像、Mermaid と Chromium の描画を検査します。テスト用の固定入力や検証用アセットは別途判定します。 |
| 移植可能な数学・物理・キャラクター制御のRustコード | 書式、代表構成の Clippy と物理の CPU 試験、Windows Releaseの単体・統合テスト。プラットフォームやfeatureに依存するソースは全構成を選びます。 |
| 物理のシェーダー、GPU 転送、再生用の入力と実行例 | シェーダーと GPU 転送は Vulkan・D3D12 の各構成、再生用の入力と実行例は Windows と Wasm で再生を比較します。macOS での照合は手動実行に含めます。 |
| ネイティブAPI、表示、シェーダー、WebGPU、ワーカー、クッカー | 代表Rust検証と、その入力を使うバックエンド、ブラウザーまたはアセット検査を選択します。例えば、D3D12の実装は単独、Vulkanとの共存、表示と該当診断の各構成を通します。 |

全構成ではワークスペースの単体・統合テスト一式を Linux CPU（Debug・開発検証なし）、Linux Vulkan（Debug・開発検証あり）、Windows Vulkan＋D3D12＋presentation（Release・開発検証あり）で実行します。

push と PR のアセット検査では Linux でソース、ツールの固定版、組み込みシェーダーを照合します。シェーダーや `Cargo.lock` が変わっても、自動実行では Windows の `cooked-shaders` をジョブごとスキップします。

手動実行（`workflow_dispatch`）では `cooked-shaders` も起動し、[事前クック](shaders.md#sample-cook)後の出力と軽量シーンへの配置を検査します。
共通ステージに加え、[frame の両面材質](../../verification/scenes/frame/materials.json)をネイティブ両 API 向けに、
[水彩のシェーダー](../guides/watercolor.md#watercolor-cook)を Vulkan、D3D12、WebGPU 向けに作ります。
キャッシュを使う場合も、配置時にアプリが承認した一覧と各ファイルの SHA-256 を照合し、水彩の WGSL 取り込みを試験します。
クック定義と承認データに一致するキャッシュがなければ、[固定版 SDK](https://vulkan.lunarg.com/sdk/home) の SHA-256 を確認し、[無人インストールのコピー専用モード](https://vulkan.lunarg.com/doc/view/1.4.341.1/windows/getting_started.html)でランナーの一時領域に展開します。キャッシュを再利用した場合も SHA-256、Naga による WGSL 検証、ABI と取り込みの試験を行います。

push と PR では、全構成を選んだ場合も macOS のランナーを使いません。
WebGPU ジョブは標準描画、水彩単独と PBR 比較ありの Watercolor Lab の配布構成、
比較版の画素検査とメモリ計測用のコードを Wasm 向けに検査します。
同じジョブで [BrowserHost のテスト](../../crates/sashiko/web/browser-host.test.mjs)に
時刻を指定し、停止、再試行、更新頻度の制限を確認します。
[Chrome・Edge の実機確認](../guides/watercolor.md#watercolor-webgpu)は別に実施します。
macOS 26（Arm64）での Core Audio 出力のビルド、機器に依存しない音声試験と物理の再生試験は、手動実行の `macos-audio` ジョブで確認します。
シェーダー生成物と macOS を含む全構成を検証するには Actions の Rust → Run workflow で `main` を選びます。
その時点の先頭を測る場合は SHA 欄を空にし、特定のコミットを測る場合は SHA を指定します。
各ジョブは同じ検証対象を使います。SHA 指定時に Cargo の検証ジョブでワークフロー側から追加取得するのは `ci/` だけです。
これにより、検証対象の Cargo 依存キャッシュのキーに別の `rust-toolchain.toml` が混ざるのを防ぎます。

同じ PR に追加の変更を送ると、PR 全体の差分を調べる新しい実行を残して以前の実行を取り消します。push は直前の差分だけを検査するため、それぞれの検証を残します。手動実行も独立です。再計測の際は、先に同じ構成の実行が進んでいないかを確認します。

<a id="ci-performance"></a>

### CI を変更するときの時間比較

CI ワークフローやそこから実行するスクリプトを変更するときに適用します。
キャッシュが温まった状態で、文書は 2 分、通常の Rust 変更は 3 分が目安です。`main` の全構成検証は **90% 以上を 7 分以内** に完了することが目標です。ワークフロー開始から最後の必須ジョブ完了までの実時間を測り、ランナー待ちも含めます。

- **変更前**に、最近の同等の実行で全体の完了時刻を決めるジョブとその依存関係を調べます。必要なプラットフォーム・feature・試験の範囲を保ち、既存ビルドと固定版ツールを再利用します。ジョブの分割やマトリクスの追加では、空きランナー数と待ち時間も考慮します。
- **変更後**は同じ範囲を検証する GitHub Actions の実行同士で比較し、各実行へのリンク、全体時間、完了時刻を決めたジョブを Beads に記録します。キャッシュキーやセットアップを変えた場合は初回とウォーム時を分けます。
- **遅くなった場合**は目標内でも、先行ジョブの完了まで、ジョブ作成から実行開始まで、実行自体に分けて原因を調べます。検証範囲の維持に必要な増分は、その時間と理由を記録します。

ビルドの再利用を比較するときは、成果物の転送時間、Cargo が再ビルドしたパッケージ、リンクを含むビルド時間、テスト実行時間も記録します。初回、同一 SHA の再実行、異なる通常コードの push を区別し、最後の条件ではウォーム 3 件の中央値と最長値を報告します。

### ビルドの並列化とキャッシュ

全構成では変更判定の直後に Windows の長いビルドを開始します。手動実行では macOS の検証も同時に開始できます。依存監査と Windows の追加検査は書式ジョブの終了後に投入します。書式検査が失敗してもこれらの検証は実行します。

Windows Release は `sashiko-renderer-pbr` と `sashiko-renderer-core` を一組にし、残りのワークスペースと並行して実行します。各組で `cargo test --release --tests` を1回実行し、単体・統合テストとテスト対象のサンプルやベンチを Cargo に選ばせます。新しいクレートは原則として後者に入ります。分割時にはクレートごとの有効な feature を `cargo tree` で元の一括ビルドと照合します。特に、クッカー経由で有効だった `shader-inventory` はレンダラー側で明示します。

それぞれのリンク済みテストとCargoの生成物を、成功したmainのビルドから復元します。キーにはコンパイラ、runnerイメージ、チェックアウト位置、設定、Git入力が含まれます。[変更判定](../../ci/select_checks.py)の `is_prose` で明示した文書はビルド入力に使わず、キーと時刻の正規化から除外します。文書をコンパイルや試験の入力に変えるときは、先にこの対象から外してください。数学・物理・キャラクター制御の移植可能なRustソースはクレート別にGit入力を照合し、変更時にはそのクレートと依存する側の成果物を消してからビルドします。一致したソースのチェックアウト時刻を正規化してCargoの不要な再リンクを防ぎ、毎回同じ `cargo test` でテストを実行します。再コンパイルにはsccacheも使います。

Windows では、Vulkan、D3D12、両 API 併用の表示なし3構成と、単一 API の表示あり2構成で、各構成の Clippy と同じランナー上で shipping と開発検証ありの最適化テストを順に実行します。これによりチェックアウトと Release の依存物を共有します。両 API 併用の表示あり構成では Windows Release のレンダラー側で両モードを実行し、リンク済みの成果物を再利用します。

Linux の CPU・Vulkan では [`ci/linux-test.toml`](../../ci/linux-test.toml) でクッカー、ベイク、物理と一部の依存を最適化します。物理の再生試験は同じ入力を複数の並列度で繰り返すため、macOS の再生試験と移植可能な Rust の変更時に行う物理単体の検査でも `--config profile.test.package.sashiko-physics.opt-level=1` を指定します。いずれも test プロファイルのアサーションと整数のオーバーフロー検査は有効です。

### 構成別に確認する契約

依存関係は [cargo-deny](tooling.md#cargo-deny) の専用ジョブで検査します。
ワークスペースの doctest は Linux の CPU 構成（Debug、既定 feature 無効）で 1 回実行します。`FrameGraph` の非公開フィールドを書き換えるコードがコンパイル時に拒否されることや、[物理の利用例](../../crates/sashiko-physics/src/lib.rs)が実行できることを確認します。

[独立診断・Tracy・メモリ計測の追加検査](../../ci/feature_checks.py)では、指定 feature を宣言する全クレートと、そのクレートに直接・間接に依存する全クレートを対象にします。Cargo のメタデータから開発用・ビルド用・任意・OS 固有の依存もたどります。対象内は全ターゲットを検査し、独立診断は1種類ずつ有効にします。Windows の Vulkan 単独の独立診断3構成は同じ API の Tracy ジョブで実行し、両 API 併用時の独立診断4構成は既存の Tracy ジョブに2構成ずつ配分します。独立診断では Tracy を有効にしません。

通常の各バックエンド構成ではワークスペース全体の全ターゲットをClippyで検査します。Windowsの`presentation`単独では、ネイティブbackendを無効にした状態で表示とシェーダープログラムの契約もテストします。
LinuxのVulkanとWindowsの二API表示では、標準ビューアーと PBR Forward+ をパッケージ単独でも確認します。Cargoが有効にする依存featureは、ワークスペース全体を対象にしたときと異なるためです。
Linux VulkanとWindowsのGPU全6構成では、開発検証の有無それぞれでReleaseをリンクし、`sashiko-renderer-core` のbackend・runtime・表示・シェーダープログラムのテストを実行します。Windows二API表示の開発構成では、これらを上記のテスト一式に含めます。
WebGPU の表示・公開 API と共有 CPU ワーカーのブラウザ試験は別ジョブで並列に実行します。両方とも `Cargo.lock` に対応する公式 Windows 版 wasm-bindgen CLI と test runner を使い、展開前に SHA-256 を照合します。wasm-bindgen を更新するときは CI のハッシュも更新してください。
[物理の再生試験](../design/physics.md#acceptance)は WebGPU ジョブの Windows と Wasm で tick ごとの結果を比較し、Wasm の途中保存を Windows で読み直します。手動実行の `macos-audio` では同じ入力の期待値と照合します。プラットフォーム別のジョブを省く Rust 変更でも、代表構成の lint を選んだときは書式検査ジョブで物理の CPU 試験を実行します。組み込み物理シェーダーは CI でソースとバイナリの SHA-256 を照合し、更新時には固定 SDK で再生成・検査します。
共有ワーカーのジョブでは `sashiko-jobs` の標準構成の単体・統合テストを Windows Release に任せ、文書テスト、ネイティブの実行例、実験用 Rayon 構成、ブラウザ試験を実行します。

Windows の Cargo 依存キャッシュは容量を抑えるため、表示なしの単一 API は両 API 併用、D3D12 の表示ありは Vulkan の表示あり、Tracy は両 API 併用の開発構成から復元します。各グループで保存するのは復元元のジョブだけです。共有するのは依存キャッシュで、各ジョブの機能選択とテストは独立しています。差分検証で保存元が選ばれない場合も、不足する依存は Cargo がその場でビルドします。
サンプルのCPU契約は代表構成で実行します。`windowed` の引数・再描画・終了処理、読戻しの容量と画素の判定は、Windowsの二API表示でDebugを1回実行します。実際の表示と最小化からの復帰は実機の `--smoke`・`--verify` で確認します。`frame_loop` の引数・容量・集計はLinux VulkanのReleaseで検証します。CPUのGraph構成例2本はLinuxでDebugのエントリーポイントを実行し、Releaseのテストで生成したパスを照合します。
各backendは製品／開発検証＋dumpの両構成を確認し、Vulkanはrelease両構成と独立診断featureも確認します。
これは表示の実GPU受入をCIで実行するという意味ではありません。
依存更新ではlockfile差分と両feature構成を確認します。

Linux CPUの検証を選んだ場合、ワークスペースのDebugテストと並行して、書式検査ジョブのLinuxランナーでReleaseのパイプライン、構成例、フレームメモリを検証します。

文書検証を選んだpushとPR、および手動の全構成検証では、HTMLを生成し、ローカルリンク・アンカー・画像を検査してHTML成果物を保存します。同じジョブでMermaidの再ビルドとChromiumでの描画検証も実行します。Playwright更新時は、CIの公式コンテナのバージョンとダイジェストをnpmのロックファイルに合わせて更新してください。
