# Agent Hub

通用的多智能体资产管理器，基于 **Tauri v2 + React 19（TypeScript + Vite + Tailwind v4）+ Rust Workspace** 构建。

A universal desktop asset manager for AI coding agents — manage **Skills, Subagents, MCP servers, Hooks, Global Prompts**, and multi-device **Git / WebDAV / S3 sync** from one lightweight app.

## 下载安装

前往 [Releases](https://github.com/Terrytan0707/Agent-Hub/releases/latest) 下载最新的 Windows 安装包 `Agent-Hub-Setup-x.y.z.exe`。

- **一步式覆盖安装**：安装新版本会自动静默卸载旧版、清理旧的 WebView2 缓存目录并完成覆盖安装，用户资产库保留在 `~/.agent-hub/` 中。
- **应用内自动更新**：内置官方更新源 `Terrytan0707/Agent-Hub`，启动时自动检查新版本，支持在软件内查看更新说明、下载、SHA-256 校验并重启安装。

## 核心功能

- **零硬编码智能体注册表**：探测规则与格式驱动参数全部声明在 `registry/agents/*.json`（内置 12 份常见智能体清单，支持在 `~/.agent-hub/registry/` 自行扩展或从远程清单刷新）。
- **Skills 管理**：集中入库、分类筛选、排序、左右分栏详情弹窗、按需分发（复制 / 目录联接 / 软链接）。
- **子代理（Subagents）**：支持拉取官方角色库（中文 / English）、导入本地目录、新建角色、自动去表情并按分类筛选安装到各智能体。
- **MCP 服务管理**：自动扫描各端现有 MCP、支持 `serverUrl` / `httpUrl` / `endpoint` 等别名解析、卡片限高折叠环境变量/请求头、单卡选择分发目标与变更 Diff 预览。
- **Hooks 管理**：自动扫描智能体及插件缓存中的 Hooks，统一矩阵开关与一键全端分发。
- **全局提示词**：多套全局提示词档案切换、一键同步到全部智能体或批量追加规则片段。
- **多设备同步**：支持 **Git / WebDAV / S3** 双向三路合并同步，提供 6 类「允许同步的内容」开关（Skills、子代理、MCP、Hooks、全局提示词、智能体清单），本机设置与同步凭据仅保存在本地。
- **桌面体验与外观**：支持中/英文切换、4 套主题预设、自定义强调色、开机自启、关闭最小化到托盘与单击恢复、代理设置与 SSH 远程主机连通测试。

## 目录结构

| 路径 | 说明 |
| --- | --- |
| `registry/agents/` | 12 份声明式智能体清单 |
| `crates/core/` | Rust 核心引擎（注册表、探测、各资产驱动、多后端同步、定时调度、应用内更新） |
| `crates/cli/` | 伴生命令行工具 `agent-hub-cli` |
| `src-tauri/` | Tauri v2 桌面壳、系统托盘、IPC 命令与自定义 NSIS 安装模板 |
| `src/` | React 19 + TypeScript + Zustand + Tailwind v4 前端（8 个核心页面） |

## 本地开发与构建

环境要求：Node.js 20+、`pnpm`、Rust 工具链（Windows 下建议 MSVC）。

```bash
# 安装前端依赖
pnpm install

# 前端类型检查与构建
pnpm run build

# 运行 Rust 隔离测试（不触碰真实用户配置目录）
cargo test --workspace

# 打包 Windows NSIS 安装包
pnpm tauri build --bundles nsis
```

## License

[MIT](./LICENSE) © 2026 Terrytan0707
