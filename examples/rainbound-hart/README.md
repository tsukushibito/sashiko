# 雨を曳く鹿

初夏の里山で若い猟師が白い神鹿を追う三人称アクションアドベンチャー。
[企画とキャラクター原画](../../docs/design/rainbound-hart.md)・[4面図](../../docs/design/rainbound-hart.md#character-views)

リポジトリのルートから起動します。

~~~sh
cargo sashiko --project examples/rainbound-hart doctor
cargo sashiko --project examples/rainbound-hart run
~~~

現在は Sashiko の固定更新を 60 Hz で 1 回進め、タイトルと tick 1 を表示して終了します。
ウィンドウ、地形、操作、ゲーム進行は未実装です。起動に素材の変換や GPU は必要ありません。

里山の制作と歩行確認は [Terrain Lab](../../verification/scenes/terrain/README.md#satoyama-valley) と
[terrain-walk](../../docs/guides/terrain-runtime.md) で続けられます。このプロジェクトはその作業データを読み書きしません。
