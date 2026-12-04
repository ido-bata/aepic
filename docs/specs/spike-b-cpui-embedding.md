# Spec: Spike B — CPUI 埋め込み結合

Status: accepted (foundation)。Tracking Issue: [#2](https://github.com/ido-bata/aepic/issues/2)。
Target release: v0.1.0 (`release-0-1-0`)
出典: 元設計書 §8 Spike B。要求原文は [../design/aepic-design-v0.1.md](../design/aepic-design-v0.1.md)。

## 目的

`cpui` / `cpui-render`（採用ライブラリは Spike 内で確定。Zed 系 `gpui` 系か独立 `cpui` かは未決定事項）を AE の親 `NSView` 内に埋め込み、描画・入力・ショートカット透過を実機で証明する。

## User stories / acceptance

- US1: `CreatePanelHook` が渡す `AEGP_PlatformViewRef`（macOS では親 `NSView*`）にカスタム `NSView` サブクラスを `addSubview:` し、その上で CPUI フレームを描画できる。
- US2: CPUI のボタン・テキストが鮮明に描画され、ボタン押下で AEGP 操作（例: 導線 B のヌルレイヤー作成）が発火する。
- US3: テキスト入力にフォーカスがない限りキーイベントを `nextResponder` へ流し、Space 再生・Cmd+Z が AE 本体へ届く。
- US4: 入力イベント・リサイズ・状態変更時のみフレーム評価・転送し、アイドル時 CPU 負荷を抑える（定性的確認。性能値の断定はしない）。

## Scope / non-scope

- In: `aepic-panel` の埋め込みアダプタ（`AepicPanelView`、`CALayer`/`IOSurface` 転送、入力変換）、ショートカット透過ルール、描画のオンデマンド化。
- Out: 日本語 IME（`NSTextInputClient` 実装は PoC 後）、Windows `HWND` バックエンド、ホットリロード。

## 検証すべき仮説（未実証）

- `cpui`/`cpui-render` の埋め込みに必要な API が公開されているか。未公開なら薄い patch/fork でオフスクリーン描画出力と入力注入口だけ露出させる（元設計書 §7）。
- `IOSurface` / ピクセルバッファ → `CALayer.contents` 転送の具体的経路。
- AE の親ビューに対するサブビュー追加がドッキング・リサイズ・アンカード時に破綻しないか。
- Cocoa メインランループ上での CPUI フレーム評価の駆動方法。

## 受入条件

- パネル上に CPUI ウィジェットが描画され、ボタン → AEGP 操作が実機で確認できる。
- 非フォーカス時に Space / Cmd+Z が AE 本体へ届くことを実機で確認する。
- 採用した UI ライブラリと版、patch/fork の有無と理由が ADR/Issue に記録される。

## 依存

- Spike A（パネル土台・AEGP 経路）。hard dependency（Issue #1）。
