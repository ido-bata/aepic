# 未保存 project 同一性の評価と誤操作防止（issue #50）

> `docs/evidence/2026-12-15-handle-identity.md` の残余「未保存 project
> 同士の遷移で item ID 衝突時に理論上 rebind し得る」を、実機計測に
> 基づいて評価し、防止策を実装・検証した記録。

## 実機計測（AE 2027、`aepic_core::harness::project_snapshot` /
`project_switch_probe`、examples/layerbatch e2e）

`AEGP_NewProject` で未保存 project A → 未保存 project B へ切替えた前後の
観測値（2 回の実行で同じ傾向を確認）:

| 信号 | project A | project B | 判定 |
| --- | --- | --- | --- |
| `AEGP_GetProjectByIndex` の `AEGP_ProjectH` | `0x…1400` | `0x…1400`（**同一**） | AE が slot を再利用。単独では識別不可 |
| `AEGP_GetProjectPath` | `""` | `""` | 識別不可 |
| `AEGP_GetProjectName` | `名称未設定プロジェクト` | `名称未設定プロジェクト` | 定数。識別不可 |
| index / `AEGP_GetNumProjects` | 0 / 1 | 0 / 1 | 識別不可 |
| `AEGP_GetProjectRootFolder` の `AEGP_ItemH` | `0x…1410` | `0x…0510`（**相違**） | project 毎の新規割当。project 開放中は dispatch 間で安定 |
| item ID（flat stream） | `{0,1,13,14,16,18,42,44,56}` | `{0,1}` に**再開・衝突** | project scope の連番。A の comp id=1 と B の comp id=1 は別 object |
| 各 item の `AEGP_ItemH` | 個別 ptr | 全て相違 | project 開放中は安定（複数 snapshot で一致） |

結論: **item ID の衝突は例外ではなく確実に起きる**（project 毎に採番が
リセットされ、root folder が常に id=0・先頭 item が id=1）。「未保存
project を閉じて別の未保存 project を開く」操作は、保持 handle が**別
object を指す silent な誤操作**を現行モデルで許していた。残余は理論上の
ものではなく実在した。

## 採用した防止策: compare-only pointer anchor

AEGP に project 永続 ID・close 通知・project event は存在しない
（ProjSuite6 / ItemSuite9 / LayerSuite9 の監査、handle-identity 記録）。
利用可能な識別信号のうち、誤検知なく使えるのは pointer *値* のみ:

- `Project`（path が空 = untitled の場合のみ）に `UntitledAnchor { proj_ptr,
  root_ptr }` を取得時に記録。`AEGP_ProjectH` は slot 再利用で無意味な
  ため補助とし、判別信号は **root folder の `AEGP_ItemH` 値**。
  `Project::resolve` は毎回 `AEGP_GetProjectRootFolder` を呼び値を照合
  （pointer は決して dereference しない → stale pointer リスクを持ち込ま
  ない）
- `Item` の `ItemKey::Id` に取得時の `AEGP_ItemH` 値を `ptr` として保持。
  untitled project に限り、ID 一致に加えて ptr 一致を要求（第 2 層の防御:
  root folder ptr が malloc レベルで再利用される残余を狭める）
- 保存済み project は従来どおり path 照合のみ（anchor は付かない）

### 設計上の性質

- **fail-closed**: 不一致は `project was replaced by a different project`
  / `project item no longer exists` の clean `AeError`。誤った object へ
  の mutation は起きない
- **誤検知の評価**: untitled project で item を追加・削除・rename しても
  root folder ptr と各 item ptr は不変（別 allocation）なので handle は
  生存する。実 e2e 全区間が untitled project 上で動作し誤検知ゼロを確認
- **save との関係**: untitled project を保存すると path が付くが、保持
  handle の token は `path=""` + anchor のまま。root folder ptr は同一
  project で不変なので handle は保存後も正しく解決される
- **残余**: 新 project の root folder が解放済み block を同 address で
  再利用する malloc 巧合、かつ item ptr も一致する場合のみ rebind し得る。
  AEGP が提供する情報ではこれが限界であり、pointer 値の比較のみで実現
  できる最強の heuristic

## 検証（実 AE 2027、examples/layerbatch e2e）

- `untitled_rebind_probe`: project A（untitled）で `Comp` を safe API で
  作成し static に保持 → `project_probe {action:"switch"}` が
  `AEGP_NewProject` で project B（untitled、ProbeB comp のみ）へ切替 →
  保持 handle の `num_layers` が
  `project was replaced by a different project` で失敗。**誤った object
  への作用は発生しない**
- probe データが切替の事実を裏付け: A/B で item ID が衝突（共に id=1 の
  comp が存在）、`AEGP_ProjectH` は同一値に再利用、root folder ptr は
  相違 → anchor がまさにこの信号差で検出した
- 回帰: 全 e2e 区間（route B/C・UI click/key・OS undo・background
  duplicate・native selection・stale handle・session lifecycle）が
  untitled project 上で PASS — anchor/ptr 検査による誤検知なし
