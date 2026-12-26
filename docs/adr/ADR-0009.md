# ADR-0009: AE 2027 における AEGP プラグイン形式と install 契約

- Status: accepted（Spike A 実機検証で確定）
- Date: 2026-12-12

## Context

初期の設計・Spec は After Effects プラグインを `.plugin` バンドルとして記述し、install を symlink 配置として想定していた。Issue #1 / PR #13 の実機 E2E（AE 2027 27.0.0 / macOS 27.2.1 / arm64）で、これらの前提が実機と矛盾することが判明した。

## Decision

実機検証済みの事実を正本として採用する。

- **バンドル形式は `.bundle`（`MH_BUNDLE`）**。AE 2026/2027 のローダは `.plugin` 接尾辞の AEGP バンドルを "No loaders recognized this plugin" として拒否する。出荷されているサードパーティ AEGP（SDK Panelator、MochaAEAEGP 等）も全て `.bundle` である。Mach-O は `ld -bundle`（`aepic-panel` の `plugin-bundle` feature が `-Wl,-bundle` を付与）でリンクする。
- **発見経路は `PluginDataEntryFunction3` export**。AE 2027 はバンドル内 `.rsrc` だけでなく `PluginDataEntryFunction`(1-3) を通じて PiPL identity を取得し、entry point として `AEGPEntryPointFunc` を呼ぶ（出荷 AEGP の慣習）。PiPL の `Name` には `AEGPEntryPointFunc` を記す。
- **install は実ディレクトリコピー**。`~/Library/Application Support/Adobe/Common/Plug-ins/7.0/MediaCore/` 配下に symlink を置くと AE はプラグインを silent にロードしない。`aepic-build` の `install()` は再帰コピーで置き換え、同名の既存 file/symlink/dir を置き換える。配置先は user-level とし system `/Library` は対象外（検証済みは user-level のみ）。
- **Window メニューコマンドは `AEGP_RegisterCommandHook` をコマンド毎に登録**する（SDK Panelator と同じ方式）。UpdateMenuHook でも全コマンドを enable しないと menu item が disabled のまま発火しない。

## Consequences

- `docs/specs/spike-a-*.md`・`docs/specs/template-and-cli.md` の `.plugin` / 配置リンク記述は本 ADR の事実へ更新済み。`aepic build --link` は `aepic build --install`（実コピー）へ改称する。
- 開発ループでは build の度にコピーが走る。ホットリロードや差分コピーは post-v0.1.0 の検討事項とする。
- `.plugin` 表記が残るのは「Adobe 出荷物の一般名称」など歴史的・外部契約の文脈のみ。自社成果物は常に `.bundle` と呼ぶ。
- 元設計書（`docs/aepic-design-v0.1.md`）は要求原文の保存物であり、本 ADR による上書きは行わない。
