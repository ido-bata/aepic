# ADR-0006: Delivery model と release planning の deviation

- Status: accepted
- Date: 2026-12-04

## Context

aude-skills v0.15.3 の release-driven-solo profile は、GitHub Issues/PR を durable SoT とし、`main` を released 状態、`release-x-y-z` を統合線とし、merge commit のみ・`main` 保護・release merge の explicit authorization を要求する。また release planning の標準は Linear Projects/Initiatives である。

aepic は public OSS であり、開発者は外部の個人・組織 planning 基盤（Linear、個人 Infisical 等）を必須条件にできない（foundation の OSS 初期条件）。

## Decision

- GitHub delivery（Issue=SoT、番号のみ ticket branch、stacked PR、merge commit only、`main` ruleset 保護、release merge の explicit authorization）は profile どおり採用する。
- **Deviation**: release planning は Linear を使わず、GitHub Milestone（`v0.1.0`）+ [docs/release.md](../release.md) + Issue dependency graph で代替する。Constitution の Canonical Consistency（field ownership の分離）と Progress は維持される: implementation/dependency の SoT は GitHub Issue のまま、planning/health の SoT は Milestone/docs に一意化する。Linear を将来導入する場合も GitHub Issue の mirror は行わない。
- `secrets-management` Skill（self-hosted Infisical 前提）と `linear-release-control` Skill（Linear 前提）は public repo の必須依存にしないため vendoring しない（[ADR-0007](ADR-0007-skill-selection.md)）。

## Consequences

- 公開 repo の contributor は GitHub のみで計画・delivery を完結できる。
- portfolio/health view は Linear ほどリッチではないため、release review 時に docs/release.md を人手で更新する運用負荷が残る。Issue 数が増えた場合は GitHub Projects の read-only view 等を再検討する。
