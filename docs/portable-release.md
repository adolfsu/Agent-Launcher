# 发布单文件更新

从 0.2.0 起只分发 Windows x64 的 `agent-launcher.exe`。双击即可使用。发布站还需要一份很小的 `latest.json`，供启动器查版本和验证文件；用户不需要下载或保留它。旧版 0.1.1 没有更新功能，首次需手动换成新 EXE。

## 制作同一份签名的两个发布目录

在原签名 Windows 账户中，从项目根目录运行。版本号以 `src-tauri/Cargo.toml` 为准；升版命令同时刷新 npm 和 Cargo 的锁文件：

```powershell
npm run version:bump -- 0.2.1
npm run tauri build -- --no-bundle
npm run release:prepare -- --notes "本次更新说明"
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib prepared_release_matches -- --ignored
```

`release-manifests/cnb/` 和 `release-manifests/github/` 各含同一份 EXE 和签名清单。原始签名覆盖产品、平台、版本、文件名、字节数、SHA-256 和更新说明。脚本校验 Windows EXE 的产品名、架构和版本。客户端根据源和签名版本构造固定的下载地址，不接受清单提供的任意链接。

## 发布顺序

1. 在 CNB 和 GitHub 的 `adolfsu/Agent-Launcher` 准备同名稳定版本标签（例如 `v0.2.1`）。
2. 在每个站上传该站目录中的 `agent-launcher.exe`，确认按标签的下载链接可用；再上传 `latest.json`，将该版本设为最新正式版。支持草稿的站点可先上传两份文件，再公开草稿。不要用不同构建覆盖相同版本。
3. 从两个站的 `releases/latest/download/latest.json` 检查返回的是清单，而非 HTML 或登录页（CNB 的路径在 `releases` 前多一段 `/-/`）。从上一个支持更新的 EXE 打开「设置 → 版本与更新」验证一次。

生成目录本身不会向两个站上传任何内容。不要把清单改写为普通 Tauri 安装包清单；这是便携 EXE 的独立更新格式。

## 密钥与故障处理

- `npm run release:key` 初始化或校验签名配置，不覆盖现有密钥。仓库只保存 `src-tauri/update-public-key.hex`；签名私钥位于 `%LOCALAPPDATA%\AgentLauncher-Signing\release-key.dpapi`，由 Windows 当前账户保护。请保留原签名账户及其可恢复的系统备份。只复制这个加密文件到另一台电脑不能恢复密钥；不要用生成一把新钥匙代替恢复旧钥匙。
- CNB 超时或取不到文件会切换到 GitHub；文件下载失败也可按同一个签名版本和哈希换源。签名或哈希不符时停止，不会用另一份内容替换本机 EXE。
- 点击「更新并重启」后，启动器在原目录替换 EXE。新版托盘初始化、主界面读取配置后，监护进程才会删除旧版。新版在确认前退出时，监护进程会恢复原路径并重新启动旧版。若系统关机中断恢复，可在启动器目录双击 `AgentLauncher-previous-<编号>.exe`。
- 损坏配置的备份 `config.json.corrupt.<时间>.dpapi.bak` 由原 Windows 账户加密。需要取回原始字节时，在该账户下使用 .NET `ProtectedData.Unprotect`，作用域选择 `CurrentUser`，附加熵传入 `null`。
- 开机时只检查，不弹窗、不下载。要取消自动检查，请在设置中取消勾选并保存。手动检查会再次显示此前跳过的版本。
