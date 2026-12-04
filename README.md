# Agent Launcher

一个专为 **Windows** 打造的轻量级本地 AI Agent 统一启动与管理工具，基于 **Tauri v2 + React + TypeScript + Rust** 构建。

当电脑里安装了越来越多桌面端 AI 工具、CLI 编程助手与本地服务时，Agent Launcher 可以帮你**自动发现、集中管理、实时查看运行状态，并实现一键启动 / 关闭 / 强制清理 / 重启**。

---

## 核心特性

- **四层自动扫描识别**
  - 自动扫描 Windows **开始菜单快捷方式（`.lnk`）**、**Microsoft Store 应用（Appx）**、**系统 `PATH` 命令** 以及 **自定义软件安装目录**。
  - 首次启动自动导入检测到的 Agent，后续新装工具也可随时点击「扫描本机」增量导入。
- **内置主流 Agent 特征库**
  - **桌面端 / AI IDE**：Antigravity、Claude Desktop、Codex (Microsoft Store)、Cursor、Windsurf、Trae、Kiro、WorkBuddy、DeepSeek Harness、Cherry Studio、LM Studio、AnythingLLM
  - **CLI 终端类**：Claude Code (`claude`)、Antigravity CLI (`agy`)、Codex CLI (`codex`)、Gemini CLI (`gemini`)、OpenCode、Aider、Qwen Code
  - **本地服务类**：Ollama、OpenClaw
- **手动添加与自定义**
  - 支持选择任意 `.exe` / `.cmd` / `.bat` / `.ps1` 或输入 CLI 命令手动录入，支持自定义启动参数、默认工作目录与个人备注。
- **生命周期一键管控**
  - 每 2 秒自动刷新运行状态、实例数与内存占用（MB）。
  - 支持 **启动 / 优雅关闭（自动兜底强杀残留进程树）/ 强制终止 / 一键重启**。
  - CLI 类 Agent 启动时支持快速选择或记忆最近使用的项目工作目录，自动在 Windows Terminal / PowerShell 中拉起。
- **系统托盘常驻 & 全局快捷键**
  - 关闭窗口自动最小化到系统托盘，点击托盘图标随时呼出。
  - 默认支持全局快捷键 `Alt+Shift+A` 一键唤起或隐藏到托盘，可在右上角「设置」中自由录制或关闭快捷键。

---

## 技术栈

- **桌面壳 & 后端**：[Tauri v2](https://v2.tauri.app/) (Rust)、`sysinfo`、`tauri-plugin-dialog`
- **前端**：React 19 + TypeScript + Vite + Tailwind CSS v4 + Lucide Icons

---

## 本地开发与构建（Windows）

### 前置环境
- [Node.js](https://nodejs.org/) (LTS)
- [Rust](https://www.rust-lang.org/tools/install) (MSVC toolchain)
- Visual Studio Build Tools（包含「使用 C++ 的桌面开发」工作负载）
- Windows 系统自带 WebView2 运行时（Windows 10/11 通常已预装）

### 安装依赖与运行

```bash
# 1. 安装前端依赖
npm install

# 2. 启动开发模式（热更新）
npm run tauri dev

# 3. 编译生产版本（单文件可执行程序）
npm run tauri build -- --no-bundle
```

编译完成后，可执行文件位于：
`src-tauri/target/release/agent-launcher.exe`

---

## 项目结构

```text
.
├── src/                        # React + TypeScript 前端界面
│   ├── App.tsx                 # 主界面、筛选与状态轮询
│   ├── components/
│   │   ├── AgentCard.tsx       # Agent 状态卡片与启停控制
│   │   ├── AddEditModal.tsx    # 手动添加 / 编辑弹窗
│   │   ├── ScanModal.tsx       # 自动扫描与目录管理弹窗
│   │   ├── CliLaunchModal.tsx  # CLI 项目工作目录选择弹窗
│   │   └── SettingsModal.tsx   # 全局快捷键与设置弹窗
│   └── types/agent.ts          # TypeScript 类型定义
├── src-tauri/                  # Rust / Tauri v2 后端
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   └── src/
│       ├── lib.rs              # Tauri 命令注册与系统托盘
│       ├── models.rs           # 数据模型与默认配置
│       ├── registry.rs         # 内置 Agent 特征库
│       ├── scanner.rs          # Windows 多维度扫描引擎
│       ├── process.rs          # 进程状态监控与启停控制
│       └── storage.rs          # 本地配置读写
├── LICENSE
└── README.md
```

---

## 隐私与数据存储

- 本工具为纯本地桌面应用，**无任何遥测、无联网上传行为**。
- 所有配置与个人备注均保存在当前用户的本地目录：`%APPDATA%\AgentLauncher\config.json`。

---

## License

[MIT](./LICENSE)
