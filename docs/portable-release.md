# Windows 便携版发布指南

仓库保存源码、锁文件和更新公钥。每个正式版的 Release 附件只有两个文件。普通用户只需下载第一个。

| Release 附件 | 用途 |
| --- | --- |
| `agent-launcher.exe` | Windows x64 单文件程序 |
| `latest.json` | 启动器验证版本、文件大小、SHA-256 和更新说明所需的签名清单 |

## 构建

从项目根目录打开 PowerShell。首次准备环境见 [README](../README.md)。版本以 `src-tauri/Cargo.toml` 为准，Tauri 沿用 Cargo 版本。开始新版本时运行一次以下命令，同步 npm 和 Cargo 清单与锁文件，再补充[更新记录](../CHANGELOG.md)。已有目标版本时跳过升版。

```powershell
npm run version:bump -- 0.8.2
```

使用默认 Cargo 输出路径时，以下命令在 `src-tauri/target/release/` 生成 EXE。构建脚本锁定 Rust 依赖并替换编译诊断中可能带出的用户目录和项目路径。发布前请先退出从该输出路径启动的实例。

```powershell
npm ci
npm run lint
npm test
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
npm run release:build
```

常规测试含便携更新接管和回退测试。带有忽略标记的用例需要特定环境。不要一次性运行全部忽略用例。软件卸载集成测试会创建临时用户登记、快捷方式及回收站项目，仅适用于隔离测试环境，测试进程的 APPDATA 须指向专用的 `target\qa-removal` 目录。

## 生成并验证签名清单

在个人签名电脑上使用 PowerShell 7，以创建密钥的 Windows 账户执行。更新清单使用 Ed25519 签名，与 Windows Authenticode 代码签名相互独立。仓库只保存公钥 `src-tauri/update-public-key.hex`，构建时会把它编入 EXE。

签名脚本从 `%LOCALAPPDATA%\AgentLauncher-Signing\release-key-personal.dpapi` 读取私钥，用 Windows DPAPI 的 CurrentUser 范围解锁并核对仓库公钥。私钥只保留在本机，禁止提交、打包或上传。旧文件 `release-key.dpapi` 如存在，请保留到新版发布并验证成功后再决定如何处理。

**首次换钥**  已发布的 0.8.1 等旧版内置旧公钥，会拒绝新私钥签发的清单。请为首次公开使用新公钥的版本升版并重新构建。退出托盘中的旧实例，手动用新版 EXE 替换一次，后续使用同一新密钥签发的更高版本即可自动更新。核对公钥后再生成清单，避免选到换钥前构建的同版本 EXE。

```powershell
npm run release:key
npm run release:prepare -- --notes "本次发布的用户可见变化"
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib prepared_release_matches -- --ignored
$batch = (Get-Content -Raw .\release-manifests\current.json | ConvertFrom-Json).batch
Get-FileHash -Algorithm SHA256 ".\release-manifests\$batch\github\agent-launcher.exe"
```

如使用独立的 Cargo 输出目录，在打包命令的 `--notes` 前加 `--exe "实际路径\agent-launcher.exe"`。脚本核对架构、产品、版本和 EXE 的 .alkey 公钥段。两站附件在临时目录写齐，用仓库公钥逐站验签并检查大小和摘要，完成后原子替换 current.json。发布时读取一次该文件的 batch，两个站点都从这一个批次取件。中断后可以直接重跑。确认签名测试实际运行了 1 项并通过。发布目录已加入 Git 忽略清单，生成附件不会上传。

## 发布到 GitHub 和 CNB

1. 先核对待发布提交和版本，将源码分支合并到主分支。以该主分支提交创建与程序版本一致的标签，例如 `v0.8.2`。不要让标签指向旧的主分支提交。
2. 在 [GitHub Releases](https://github.com/adolfsu/Agent-Launcher/releases) 准备草稿，使用更新记录填写说明。只上传 `release-manifests/<batch>/github/` 内的 EXE 和清单，文件名保持不变。GitHub 会根据标签生成源码包。
3. 在 [CNB Releases](https://cnb.cool/adolfsu/Agent-Launcher/-/releases) 使用同一版本标签和 `release-manifests/<batch>/cnb/` 下的两份附件。确认 EXE 可以按标签下载后，再将包含清单的版本设为最新正式版。已发布版本请勿替换为不同构建。
4. 分别检查 [GitHub 清单](https://github.com/adolfsu/Agent-Launcher/releases/latest/download/latest.json) 和 [CNB 清单](https://cnb.cool/adolfsu/Agent-Launcher/-/releases/latest/download/latest.json) 的版本及下载文件哈希。首次换钥时手动安装并检查清单能否通过验证。后续在使用同一公钥的上一正式版中打开「设置 → 版本与更新」验证升级。

**只在 GitHub 发布时**，用户可以手动下载。客户端优先读取 CNB，遇到网络错误或缺少清单时回退到 GitHub。若 CNB 仍返回有效的旧清单，客户端可能看不到 GitHub 的新版本。签名或文件校验不通过会停止更新。

## 升级失败时

- 新版接管失败或初始化超时，监护进程会尝试恢复并重启旧版。若关机中断恢复，可检查程序目录中的 `AgentLauncher-previous-*.exe`。
- 旧版 0.1.1 及更早版本需要手动更换 EXE。移动程序后，请重新保存开机启动设置。
- 损坏配置的 `config.json.corrupt.*.dpapi.bak` 使用原 Windows 账户加密。恢复时用该账户的 .NET ProtectedData.Unprotect，作用域 CurrentUser，附加熵为 null。
