# 実機・充填パネル撮影 — AE 26.5.3x9 (2026-01-01)

#152 の「データの入ったパネル」撮影指示に対する、公開 Receiver 経路での初回実測。

## 経路と対象（操作別の受理範囲）

- **経路**: ae-a8n `InAeReceiverTransport`（`ownedInstance: true`、private `channelDir`、`aeInstallDir` で AE 2026 を明示指定）。候補 `a4bda1ef`（release-0-8-0 の 0.8.0 RC、596ee2d2 の祖先）を `.tmp/worktrees/rel080` で `npm ci --omit=dev` + 既存 dist で実行。
- **対象**: `/Applications/Adobe After Effects 2026` = **26.5.3x9**（#93 指定の資格対象版）。AE 2027 (27.0.0) は未資格のため不使用。
- **所有**: `ownership().kind === "owned"`、pid 52574。session が spawn した専用インスタンスのみを対象とし、利用者の AE プロセスには一切触れていない（起動前・起動後ともに他の AE main process なし）。
- **plug-in**: `~/Library/Application Support/Adobe/Common/Plug-ins/7.0/MediaCore/A8NReceiver.plugin`、`install.sh verify` 合格（sha256 `124cd2a9…`、manifest `pluginVersion 0.8.0` / `protocol 1`）。
- **拒否の記録**: `expectedAeVersion: "26.5"` の pin は heartbeat の `aeVersion` が driver implementation version（"126.5" と報告）を返すため不一致で拒否された。pin なし + `pluginArtifact` による artifact attestation で代替し、`ae.info().version === "26.5.3x9"` を API 側で確認した。heartbeat の aeVersion 意味論は上流の論点として別途扱う。

## fixture（スクリプト: `.tmp/runs/aepic-fixture-093/fixture.mjs`、ae-a8n 側 scratch）

owned インスタンス上で以下を API 経由で実施し、DOM readback で確認:

| 操作 | 結果 |
|---|---|
| `AfterEffects.launch` (owned receiver) | PASS — pid 52574、`26.5.3x9` |
| `project.createComp` ×3 | PASS — Hero Title 1920×1080/30fps, Lower Third 1920×200/29.97, Social Square 1080×1080/24 |
| `comp.addTextLayer` ×15 | PASS — 名前・font・サイズ・色・位置を指定、5層/comp |
| `layer.effects.apply` (match name) | PASS — `ADBE Gaussian Blur 2`/`ADBE Tint`/`ADBE Drop Shadow`/`ADBE Glow` を各 comp の先頭4層に適用。**display name は日本語 UI で拒否される**ことを確認（match name 必須） |
| `layer.setEnabled(false)` | PASS — 各 comp 最終層を無効化（スイッチ状態のバリエーション） |
| `comp.selectLayers` | PASS — 各 comp で2層を選択状態に（`["Caption Gamma","Headline Alpha"]`） |
| `comp.openInViewer` | PASS — Hero Title をアクティブ化、`project.state().activeItem.comp === true` |
| `project.state` / `capabilities` | PASS — itemCount=3、contract 1.0 |

## 画像と計測

| ファイル | 内容 | 寸法 (px) |
|---|---|---|
| `ae-main-1x.webp` | ウィンドウ全体（1x 換算、文脈用） | 1756×1089 相当 |
| `panel-project.webp` | Project パネル全高 — 3 comp が fps 付きで一覧 | 642×1278 (@2x) |
| `panel-comp.webp` | Composition ビューア — Hero Title の描画結果（5 テキスト層の色を pixel 分布で確認: 赤/白/青/灰） | 2129×1278 (@2x) |
| `panel-effectctrl.webp` | Effect Controls — 適用エフェクトのパラメータ群（960/100%/フォント名等） | 635×1278 (@2x) |
| `panel-timeline.webp` | Timeline — コンポタブ・タイムルーラ(0s–10s)・30fps 表示・5層名と fx タグ | 3420×673 (@2x) |

## 環境メタデータ

- macOS arm64、AE **26.5.3x9**（`/Applications/Adobe After Effects 2026`）、UI は日本語・**ダークテーマ**
- ウィンドウ 1710×1043 pt、backing scale **2.0**（ Retina ）
- 撮影: `screencapture -l<CGWindowID>`（画面収録権限のある既存経路）。ウィンドウは別 Space にあるため `is_on_screen:false` だが off-screen capture は正常
- パネル境界は画素プロファイル（境界線 rgb 差分）で検出: 左 dock x≈688-695、右 dock x≈2824-2831、Timeline 上端 y≈1448-1451、workspace 上端 y≈166-169（すべて @2x px）
- 終了: `close-requested` ファイルで `ae.close({unsavedChanges:"discard"})` → owned pid 回収を確認（詳細は #93 コメント）

## #152 への引き継ぎ

- これで Timeline（複数選択・fx・無効層）・Effect Controls（展開パラメータ）・Project（comp 一覧+fps）が**充填状態**で取得できた。残る未取得: Project のフォルダ階層・検索、Properties/レイヤーパネル相当、ScriptUI 補助例、ロック/非表示スイッチの個別状態、ウィンドウ内幅変更時の再配置。
- AE 26.5.3 は**ダークテーマ**。#152 の既存比較画像（main3.png 等）はライトテーマの AE 2027 系と推定され、テーマ差は比較条件として明記が必要。aepic 側の再現がライト/ダークどちらを対象にするかは #149/#152 の判断事項。
- px→pt は scale 2.0 で確定的に換算可能（このキャプチャに限る）。絶対寸法の #149 反映はこの実測値を使える。
