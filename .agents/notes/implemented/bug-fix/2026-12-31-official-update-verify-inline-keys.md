# 官方更新离线工具 verify 支持内联受信公钥

- **Date**: 2026-12-31
- **Status**: done
- **相关**: `docs/specs/2026-12-27-official-update.md`、`docs/architecture.md`、`docs/verification.md`

## 背景

按既有「官方更新」通道补齐（源固定为 `liminshanlm/efto` 稳定 Release）做本机串联时，维护者工具
`efto-official-update verify --trusted-keys` 的报错提示写的是「id:base64 or a JSON array」，
但实现只把参数当文件路径 `fs::read_to_string` 读取，直接传内联 `id:base64` 会在 Windows 上报
`os error 123`（文件名、目录名或卷标语法不正确），导致按文档操作无法完成发布前验签。

## 改动

- `crates/app/src/bin/efto-official-update.rs`：新增 `read_trusted_keys`：参数能按文件读出内容
  时读内容；读不到时，只有在不像路径（不含 `\`、非 `/` 开头、不以 `.json` 结尾、非盘符路径）
  且每一段都是 `id:key` 时才按内联 `id:base64[,id2:base64]` 解析；其余情况仍返回原始读取错误。
- 同文件新增回归测试 `trusted_keys_accept_inline_or_existing_file_only`（内联单键/多键、JSON
  数组文件、缺失文件、盘符路径、非公钥串）。
- `docs/architecture.md`、`docs/verification.md` 补说明与本机复测记录。

## 验证

- `scripts/cargo.ps1 -Cmd "test -p efto-app --offline --features official-update --bin efto-official-update"`：1 passed。
- 用临时 Ed25519 密钥与 `dist/plugins` 的 `ai-chat-0.2.1.zip`、`markdown-0.3.0.zip` 实跑
  `keygen → manifest → sign → verify`：生成清单 4 个资产（2 app + 2 plugin），`verify` 退出 0；
  篡改清单 notes 字段后退出 1「没有受信密钥的有效签名」；不存在路径与乱串仍报错。
- 未验证：真实生产密钥签名、GitHub Release 正式发布（v0.1.6 的 release 工作流因 macOS 作业
  被取消而未发布；仓库变量 `EFTO_UPDATE_PUBLIC_KEYS` 未配置）。
