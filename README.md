# Agent Launcher

Windows x64 上的本地启动器。把桌面 Agent、命令行工具和常用软件放在一个窗口里，按项目目录启动 CLI，查看运行状态，整理重复入口。

[下载最新便携版](https://github.com/adolfsu/Agent-Launcher/releases/latest/download/agent-launcher.exe) · [所有版本](https://github.com/adolfsu/Agent-Launcher/releases) · [更新记录](CHANGELOG.md) · [发布指南](docs/portable-release.md)

## 第一次使用

1. 下载 <kbd>agent-launcher.exe</kbd>，保存到有写入权限的固定目录，双击打开。需要 Windows 10 / 11 x64 和 WebView2 运行时。手动使用只需这一个文件。
2. 在工作台点「雷达扫描」，勾选要管理的 Agent。也可以点「添加」，指定程序、脚本或 CLI 命令，设置参数和工作目录。
3. 切到「软件」，点「发现已装软件」。单击图标启动，右键可以打开所在位置、修复路径或整理入口。
4. 关闭主窗口后程序留在托盘。要彻底退出，请使用托盘菜单。重复启动会唤起已运行的实例。

| 默认快捷键 | 操作 |
| --- | --- |
| <kbd>Alt</kbd> + <kbd>Shift</kbd> + <kbd>A</kbd> | 显示或隐藏启动器 |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>H</kbd> | 隐藏已纳管程序的窗口，进程继续运行 |
| <kbd>Ctrl</kbd> + <kbd>K</kbd> | 搜索 Agent、软件和操作 |
| <kbd>/</kbd> | 聚焦当前页的搜索框 |

前两项是全局快捷键，可在设置里修改或关闭。

## 工作台

- 把常用工具钉在快捷栏，拖动图标整理文件夹。工作台显示运行数量、实例状态和内存占用。
- 启动 CLI 时可以选择最近使用的项目目录。清空目录后，本次使用 Windows 用户目录。
- 可以逐项启动、关闭或重启。使用「停空闲」前先保存工作，重要程序可加入白名单。批量操作只请求正常退出。
- 设置中可以启用开机静默启动、调整主题和动效，配置本机代理。移动 EXE 后，请在新位置重新保存开机启动选项。

## 软件整理与卸载

扫描会合并可确定为同一程序的入口，过滤卸载快捷方式，默认把运行库和系统工具放进「系统组件」。找不到某个程序时，可先勾选「显示全部」，再检查「已隐藏」。

- 切换「按分类」和「按分组」查看列表。新建分组后，拖入软件即可。工作台的 Agent 文件夹单独管理。
- 右键可改名、改分类、隐藏、合并或拆分打开方式。重新扫描会保留人工调整。「软件选项」中的「清除人工修正」另行确认。
- **卸载前请先保存工作并关闭目标软件。** 右键选择「卸载软件」，核对产品和路径。点击卸载方式即开始执行，厂商可能另行要求确认或管理员权限。

| 软件类型 | 普通卸载 | 干净卸载 |
| --- | --- | --- |
| 可确认的安装版或 MSI | 运行官方卸载器，数据保留取决于厂商选项 | 官方卸载后，按归属证据清理专属残留 |
| 可确认的独立便携程序 | 只移除列表入口 | 将整个专属目录移入回收站，可能包含个人文件 |
| 商店应用或归属不明确的入口 | 转到 Windows 已安装应用 | 由 Windows 处理 |

疑似残留默认保留。部分卸载器已损坏的程序会提供需要再次确认的「强制移除」。启动器清理的文件可到回收站查找，注册表备份位置见结果页。备份不覆盖厂商卸载器自行删除的数据。

## 更新与本机数据

在「设置 → 版本与更新」中检查更新。点击「更新并重启」后，启动器验证更新清单签名和文件哈希，再原位替换程序。手动升级时，先退出托盘实例，再替换原路径的 EXE。

配置和软件目录位于 `%APPDATA%\AgentLauncher\`。迁移前请先退出程序并备份。检查更新会访问 CNB 或 GitHub，可以关闭启动时自动检查。

| 位置 | 内容 |
| --- | --- |
| `config.json` | Agent、启动参数、目录和偏好设置 |
| `software.json` | 本机软件目录 |
| `workspace.json` | 分组、隐藏和人工识别修正 |
| `UninstallBackups\` | 卸载前快照和相关备份，可能包含本机路径 |

请勿将上述目录随问题报告或源码公开。使用 Windows 当前账户保护的凭据在换机后可能需要重新填写。

## 本地开发

使用 React、TypeScript、Vite、Tailwind CSS 和 Tauri 2。请在 Windows x64 安装 Node.js 24 或更新版本、Rust 稳定版 MSVC 工具链、Visual Studio C++ 桌面生成工具和 WebView2。

```powershell
npm ci
npm run tauri dev
```

启动开发版前请从托盘退出已运行的实例。前端位于 `src/`，Windows 集成和软件管理位于 `src-tauri/src/`，版本和发布脚本位于 `scripts/`。

```powershell
npm run lint
npm test
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
npm run release:build
```

默认产物为 `src-tauri/target/release/agent-launcher.exe`。本地构建不需要发布私钥。常规测试会跳过依赖本机软件、真实 Windows 环境或签名产物的检查，详见[发布指南](docs/portable-release.md)。

## 许可

[MIT](LICENSE)。卸载残留分级与备份流程参考 [Bulk Crap Uninstaller](https://github.com/BCUninstaller/Bulk-Crap-Uninstaller)、Revo Uninstaller 和 Geek Uninstaller 的使用方式。
