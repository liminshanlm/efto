# spec 目录迁到 `docs/specs/`

- **Date**: 2026-11-29
- **Status**: done
- **相关**: `AGENTS.md`（SDD 一节、硬性约定 13、参考文档）、`docs/todo.md`、`docs/specs/`

## 背景

SDD 落地时把 spec 放在仓库根的 `specs/`，与 `docs/`（architecture / verification / roadmap /
plugin-development / macos-parity-todo）分处两处。查需求规格与查架构、验证记录要跑两个目录，
检索和链接都得跨层。

## 决策

所有 spec 一律放 `docs/specs/`，仓库根不再有 `specs/`。约束写进 `AGENTS.md` 的 SDD 一节：

- 「放在哪」改为 `docs/specs/yyyy-mm-dd-<slug>.md`；
- 明写「所有 spec 一律放 `docs/specs/`，不在仓库根另建 `specs/`、也不散落到 `docs/` 其它位置」，
  并说明理由（需求规格与架构/验证/路线文档同处 `docs/` 下，便于一并检索）。

同步改动的引用点：`AGENTS.md` 的目录树、硬性约定 13、「与 todo.md、notes 的分工」、
「一个事实只有一个家」、「参考文档」；`docs/todo.md` 的 SDD 指针说明；已迁移的 spec 内的自引用路径。

## 未改动

`.agents/notes/` 里 2026-11-29 的两条历史 note 仍写 `specs/`——它们记录的是迁移之前的
事实（当时目录确实在根），改写会让历史与实际对不上。新 note 在此说明变更，两者不冲突。

## 影响

- 已迁移：`specs/2026-11-29-system-status-tool.md` → `docs/specs/2026-11-29-system-status-tool.md`。
- 无代码引用：`specs/` 不被任何构建脚本、测试或 Rust 源码读取，迁移不影响编译与验证。