# Spec: テンプレート & CLI 完成

Status: accepted (foundation)。Tracking Issue: [#4](https://github.com/ido-bata/aepic/issues/4)。
Target release: v0.1.0 (`release-0-1-0`)
出典: 元設計書 §5・§8「PoC 完成」。要求原文は [../aepic-design-v0.1.md](../aepic-design-v0.1.md)。

## 目的

`aepic new` / `aepic build --install` / `aepic test` とプロジェクトテンプレートを切り出し、新規ディレクトリから 3 コマンドで初期プラグインの起動と E2E 成功を再現できる状態にする。

## User stories / acceptance

- US1: `aepic new <name>` が `aepic.toml`・`AGENTS.md`・`Cargo.toml`・`build.rs`・`src/`（lib/ui/actions/logic/generated）・`scripts/`・`tests/` を持つプロジェクトを生成し、セットアップ直後がビルド可能な初期状態になる。
- US2: `aepic build --install` が TS 検証・ES3 変換・スタブ生成・PiPL 生成・`cargo build`・`.bundle` 組立・ad-hoc 署名・開発用プラグインディレクトリ（user-level MediaCore）への実コピー install までを 1 コマンドで行う（AE 2027 は symlinked bundle を無視するためコピー必須。ADR-0009）。
- US3: `aepic test`（フラグなし = `--unit`、AE 非依存）/ `--e2e` が生成プロジェクトで動作し、導線 A/B/C のスモークが通る。
- US4: テンプレート同梱の `AGENTS.md` が、編集可/不可ファイル・AEGP 優先と TS 逃がしの判断基準・検証手順（`test --unit` → `build --install` → `test --e2e`）を明記し、会話履歴なしの AI/開発者が実装を開始できる。

## `aepic.toml` 最小スキーマ（元設計書 §5.2 を正本として採用）

```toml
[plugin]
name = "My Tool"
match_name = "AEPIC_MyTool"
identifier = "com.example.mytool"
version = "0.1.0"

[panel]
title = "My Tool"
menu = "Window"
default_size = [320, 480]

[scripts]
entry = "scripts/ae.ts"
target = "es3"

[dev]
ae_plugins_dir = "auto"
```

## `aepic.toml` 消費契約（v0.1.0）

`aepic.toml` が plugin identity・panel・scripts の**唯一の設定源**である。CLI（`aepic build` / `aepic test`）と生成プラグインの `build.rs` が同一の validator（`aepic_build::project`）で読み、未対応の値・未知のキー・不正な名前は build 時に明示的なエラーで拒否する。plugin の Rust ソースに identity の第二のコピーを置かない。

| キー | 消費先 | 制約 |
| --- | --- | --- |
| `plugin.name` | PiPL `name`、bundle 表示名、`CFBundleName` | 1–255 bytes、制御文字不可 |
| `plugin.match_name` | AEGP match name（panel 登録・表示切替・`$$$/AE/AEGP/Name/` リソース） | `[A-Za-z0-9_]+`、1–255 chars |
| `plugin.identifier` | `CFBundleIdentifier` | reverse-DNS 形式（`.` を含む `[A-Za-z0-9._-]`） |
| `plugin.version` | `CFBundleVersion` / `CFBundleShortVersionString` | `x.y.z` 形式 |
| `panel.title` | Window メニューコマンド名・パネル内ヘッダ（`generated::config::PANEL_TITLE`）。AE ドックタブの表示名は host 管理であり本設定では変えられない | 省略時は `plugin.name`。1–255 bytes |
| `panel.menu` | AE メニュー配置 | v0.1.0 は `"Window"` のみ受理 |
| `panel.default_size` | パネル初期サイズ・`GetSnapSizes` の snap size | `[w, h]`、各 1–4096 |
| `scripts.entry` | TS ブリッジパイプラインの entry | project 相対 `.ts` パス、`..` 不可、ファイル実在必須 |
| `scripts.target` | ExtendScript ターゲット | v0.1.0 は `"es3"` のみ受理 |
| `dev.ae_plugins_dir` | `--install` 先の上書き | `"auto"` またはパス（project 相対は project dir 基準） |

`build.rs` は `aepic.toml` を検証して `src/generated/config.rs` を生成する。`aepic.toml` を変更して `cargo build` / `aepic build` すれば identity・panel 設定・bundle metadata がまとめて更新される。あわせて `src/generated/panel_view.rs` を生成し、`aepic_panel::define_panel_view!` でパネルの `NSView` サブクラスをプラグインごとに一意な Objective-C クラス名で登録する。各プラグインは `aepic-panel` を個別にリンクするため、クラス名が共通だと複数の aepic 製バンドルが同一 AE プロセスにロードされた際に ivar 配置が衝突してホストが abort し得る（#167）。一意名はプラグイン名とプロジェクトパスの hash から決定的に導出される。

Starter の「Create Null Layer」は、コンポジションがアクティブで、レイヤー選択を取得できた場合だけ有効になる。未選択や全選択レイヤーがロック中の場合でも作成できるが、作成直前の再確認でコンポジションや選択が変わっていれば何も作成しない。直近のコンポジションが表示されていても、アクティブでなければ作成先にはしない。

## E2E / 配布境界の契約（v0.1.0）

- `aepic build --e2e` と `aepic build --release` は排他。e2e feature を付けない build（`--release` を含む配布形態）は `aepic_build::bundle::check_release_boundary` が成果物バイナリに e2e プロトコルの文字列（trigger path・環境変数名）が残っていないことを検査し、混入時は build を失敗させる。
- `aepic test --e2e` は run ごとの trigger path（`$TMPDIR/aepic-e2e-run-<run>/<sanitized id>.trigger`）を使う。AE の起動時には継承された trigger 変数を除き、`AE_E2E_TRIGGER_V3_<build>_<hex UTF-8 plugin id>` で対象 panel にパスを渡す。`build` は実行ファイルの fingerprint。CLI は起動した AE の所有を確認してから、trigger の隣に `.owner` レコードを作成してその起動世代と発行した CLI プロセスの世代（pid と開始時刻）に利用を許可し、回収前に許可を取り消す。CLI が異常終了して発行元プロセスが消えた場合は期限内でも許可しない。panel は ID・build・ファイル名に加え、run 固有の `.owner` と自身の audit token が一致するときだけ ready marker の作成・コマンドの実行・結果の書き込みを行う。同一 ID・同一 build の環境変数を継承した別 AE への誤配送は防ぐが、同じ AE プロセス内の重複 panel は区別せず、悪意あるプロセスからの隔離は提供しない。接尾辞のない `AE_E2E_TRIGGER` は Node の `tests/smoke.mjs` にだけ渡す。CLI と panel はこのバインディングに対応する版を揃え、古い panel はビルドし直す。
- 所有 process は run 固有のログを標準エラー（書き込み可能な FD 2）として保持する唯一の AE と起動時刻で照合する。ready marker（`ready <plugin id> <version> <build hash> <host pid>`）は配送先の照合にのみ使い、単独では終了の根拠にしない。強制終了または回収不明は失敗とし診断を残す。送信直前に起動対象の実行ファイルパスも確認し、PID 一覧が取得できなければ終了とは判定しない。起動世代の照合とシグナル送信には macOS の audit token を使う。候補一覧が不完全な場合や token が取得できない場合は配送・終了を拒否し、PID だけの送信には切り替えない。
- AE ホストの排他利用には、`TMPDIR` に左右されない Darwin のユーザー別一時ディレクトリにある `aepic-e2e-v3.lock` を使い、実行と回収が完了するまでファイル記述子でロックを保持する。ロックファイルは削除しない。旧 PID ロック `aepic-e2e.lock` が同ディレクトリまたは実行用の一時ディレクトリに残っていれば変更せずに実行を拒否するため、手動で確認すること。旧バージョンとは並行実行しない。ready 待機は `AE_E2E_READY_TIMEOUT` 秒（既定は実測に基づく有限値）で打ち切り、ready marker 確認後・smoke 開始前に no-op `invoke ping` で AEGP idle hook のコマンド経路を検証する。ping の応答は改行で終わる compact JSON の `ok {"pong":true}` 1行だけを受理する。送信前の残留、余分な行、応答の消失や削除失敗では smoke を開始しない。パネルは末尾の改行と trigger の回収を確認してからコマンドを実行する。起動各段階（launch・pid 確定・ready・idle 応答）の単調時計経過を stderr に記録し、startup dialog と command path 停止を区別する。
- AE の起動時モーダル対策として、起動前に1回と起動後は run の `--stderr` ログに `CFUserNotificationDisplayAlert` が現れた時に限り、UserNotificationCenter の After Effects を含む通知だけを対象に `OK` ボタンを best-effort で押す。AX 権限がない・osascript が失敗する場合は解除せず記録のみとし、他アプリの通知には触れない。各試行は run ディレクトリの `modal-watch.log` に残し、ready/ping タイムアウトの診断には stderr ログ末尾を併記する。BirthPrefs の dvaui モーダルは AX から観測できないため自動解除せず、タイムアウト診断で区別する。
- E2E は検証物を専用領域で組み立て、既存配置の保護・公開・復元はいずれも上書き禁止で行う。配置または退避物の識別情報や内容が変わった場合、他者の配置を削除・上書きせず、失敗と保全先を報告する。
- ビルド完了後、既存バンドルの退避直前、検証用バンドルの公開直前、AE の起動前に、AE が起動していないことを確認する。各確認と操作は不可分ではなく、別経路からの AE 起動と競合する可能性は残る。
- 共有配置に入る前に単調時計で作業期限を定める。予算は ready 設定（既定 120 秒）に、配置・起動分 30 秒、PID 照合分 60 秒、ping 分 30 秒、smoke 分 300 秒を加えた時間。`open` は最大 30 秒、個別の OS 照会は最大 5 秒、PID・ready・ping は各段階の上限と作業期限の早い方、smoke は作業期限で打ち切る。期限に達した配送や遅れて得た成功は受け付けない。panel の許可レコードも期限切れとなり、実行の直前に再照合する。
- 回収は作業期限と回収開始時刻の早い方から最大 60 秒を予算とし、シグナル送信前に許可を取り消す。所有照合が一度でも失敗した AE には再送やシグナル送信をしない。期限を過ぎても配置の復元は試みるが成功終了にはしない。外部コマンドの失敗時は未回収の直接の子だけを停止し、回収確認は最大 2 秒待つ。この予算はカーネル I/O や XPC、子孫プロセスの停止を保証しない。
- AE 起動前に `AppStates` レジストリ（`com.Adobe.After Effects` defaults domain）を掃除する。死亡した pid を記録したエントリは BirthPrefs のクラッシュ修復モーダルを次回起動で再武装するため、生存 AE の pid 国勢調査に含まれないエントリを削除する（ae-a8n #466/#477 と同じ選定規則・best-effort）。AE が proven gone になった後は、その run が起動した pid のエントリだけを同じ手順で除去する。失敗は診断に記録するが実行の成否にはしない。
- 終了要求はまず OS 仲介の正常終了要求を 1 回だけ送る。macOS では `NSRunningApplication` を記録した pid で解決し、配送スクリプト内で bundle・実行ファイルのパスと launch date が確認時の記録と一致することを確認してから `terminate()` を呼ぶため、名前解決で別インストールへは配送せず、同一 `.app` の即時再起動で再利用された pid にも配送しない。送信は所有照合と「AE 本体プロセスがこの run の候補だけ」の国勢調査の両方が成立した時に限り、再送しない。応答待ちの猶予を過ぎても残る場合やモーダルが応答を止めた場合は、確認操作をせず TERM→KILL の既存経路へ進む。配送スクリプト内の照合拒否・国勢調査の不成立・所有喪失では終了要求を一切送らない。終了要求の受理とプロセス消失だけでは正常終了を証明しない（受理後のクラッシュと区別できない）ため、消失後にクラッシュ痕跡の監視を行う。
- Starter は macOS の Node（libuv 1.48 以上、メジャーバージョン 1）でのみ CLI が渡す期限を使い、各リクエスト発行前に確認する。Node の時計はスリープ時間を含むため、復帰後は panel の uptime 期限より早く送信を止めることがある。実行可否は panel 側の許可レコードで判定する。
- 終了コード `0` は smoke・配置復元が成功し、かつ正常終了を独立に確認した場合に限る。AE を起動した run で `0` が返るのは、quit 要求が検証済み世代へ配送され、猶予内に消失し、さらに消失後 10 秒の監視で新しいクラッシュ痕跡（`~/Library/Logs/DiagnosticReports` の `After Effects*` レポート、`~/Documents` の `After Effects Crash_*.aep`）が観測されなかった場合だけである。痕跡のスナップショットが読めない・窓内に痕跡が出た場合は未証明に留まる。実行後の `2` は smoke 成功かつ終了要求後または TERM 後の消失のみ確認した結果（終了理由未証明）で、受入の PASS にしない。引数の誤りでも `2` を返すが、その場合は実行せず usage を表示する。`1` は失敗・KILL・終了未確認・回収失敗。起動結果や終了を確認できない場合は再試行せず、保存された診断を調べ、AE と起動側の子プロセスが残っていないこと、バンドルが正しく復元されていることを確認してから再実行する。
- `key` は通常の plugin 内 dispatch（CPUI / responder chain）を使う。`key_text` はフォーカスのあるパネルのテキスト入力にだけ配送し、フォーカスがなければ拒否して AE の responder chain に転送しない。Starter では Labels ビューの名前欄に限定する。menu equivalent が必要な実 Undo などの検証は OS レベル経路の `key_os`（`CGEventPostToPid`）を使う。Starter のパネルは Undo を含むすべての OS レベルの Z キー入力について、名前欄のフォーカスが外れていることを求める。smoke も Undo の送信前にフォーカスが外れたことを確認する。

Starter の E2E は `session_begin` で空かつ未保存のプロジェクトだけを受け入れ、`new_comp` で作成したコンポジションを同じプロジェクトの項目一覧から特定する。その後の操作と `session_end` は実行時の `Project` / `Comp` の同一性と未保存状態を確認し、プロジェクトが保存された場合や照合に失敗した場合は操作と終了を拒否する。`session_end` は保存せずに閉じ、AE が明示的に成功を返した場合だけ成功とする。再試行はしない。フッテージやフォルダーなどコンポジション以外の項目がアクティブな場合は編集を拒否する。直近のコンポジションを編集対象にできるのは、AEGP と ExtendScript の両方でアクティブ項目がない場合に限る。表示名やパスだけでは判定せず、アドレスや項目 ID を永続化しない。AE が同一性の手掛かりをすべて再利用した場合や、同じコンポジション内のユーザー編集は検出できない。実行中はプロジェクトの切り替えや編集を行わない。

## CLI 導入と依存解決の契約

- CLI の導入経路は v0.2.0 以降 `cargo install aepic-cli`（crates.io）。template は CLI バイナリへ compile 時に埋め込まれ、`aepic new` は repo checkout 無しで動作する。`aepic --version` が導入版を返す。公開前の release candidate では `cargo install --git <repo> --rev <freeze SHA> aepic-cli` を使う（v0.1.0 は `--tag v0.1.0`）。
- 生成 `Cargo.toml` の framework 依存は crates.io `version`（`= CLI version` 系の caret req）に pin し、利用者環境の絶対パスを manifest に書き込まない。生成プロジェクトは移動後も同じ依存を解決できる。v0.1.0 では git tag pin だったが、crates.io 公開に伴い v0.2.0 から version pin に切り替えた（未公開期間の scaffold 検証は隔離 local registry で行う — `docs/release.md`）。

## Scope / non-scope

- In: `aepic-cli` の `new`/`build`/`test` 完成、テンプレート一式、`.bundle` プラグイン仕様（Info.plist/PkgInfo/MacOS/Resources.rsrc）、署名・実コピー配置。
- Out: `aepic package`（署名・公証の本格化）、Windows 配置、ホットリロード、パブリッシュ用クレート公開の自動化。

## 依存

- Spike A/B/C の全て（hard dependency の連鎖（#1 → #2 → #3））。
