# x-api

[English](README.en.md)

本地优先的 API 调试桌面应用，使用 Tauri 2、Rust、React、TypeScript 和 SQLCipher。macOS 使用原生标题栏和窗口按钮。

## 下载与安装

| 平台 | GitHub 下载 | 安装方式 |
| --- | --- | --- |
| macOS 13+（Apple Silicon / Intel） | [通用 DMG](https://github.com/airtab-cn/x-api/releases/latest/download/x-api_macOS-universal.dmg) | 退出旧版，将 x-api 拖入「应用程序」并替换。 |
| Windows 10/11 x64 | [Windows 安装程序](https://github.com/airtab-cn/x-api/releases/latest/download/x-api_Windows-x64-setup.exe) | 运行安装程序。系统缺少 WebView2 时，安装程序会下载它。 |

两个平台的安装包也可以从 [Gitee 发行版](https://gitee.com/lytcreate/x-api/releases) 下载。可用 [SHA-256 校验文件](https://github.com/airtab-cn/x-api/releases/latest/download/SHA256SUMS) 核对下载。macOS 安装包采用临时签名，尚未公证。Windows 安装程序尚未进行 Authenticode 签名。

从 0.2.x 试用版首次升级到 1.0.0 时，请手动下载安装。安装 1.0.0 后，可在「设置 → 关于与更新」检查并直接下载后续版本。应用从 GitHub Releases 获取更新，显示下载进度并在安装前校验发布签名。

macOS 版通过固定的存储助手读写现有 SQLCipher 数据。已有用户首次升级后，若看到「解锁本地存储」，请点击并在 macOS 钥匙串窗口选择「始终允许」。之后常规 x-api 更新沿用同一个助手和授权。系统钥匙串被锁定或已撤销授权时，仍由 macOS 按系统设置处理。

## 使用

「设置 → 主题与背景」可选择深色、浅色或跟随系统，并设置配色和本机背景图片。选择配色会同步调整按钮、面板与选中态；经典红保留默认深色外观。内置蓝色为道奇蓝 `#1E90FF`，绿色为 `#72F54A`。深色的默认透明度为 0%，浅色为 100%；滑块只改变底色对图片的遮盖，文字保持不透明。图片保存在本机，不随项目备份导出。

将鼠标移到左侧项目或接口行，即可点击右侧垃圾桶。删除需要确认；删除项目会同时删除其下的接口，不影响临时目录。
右键点击项目可编辑或删除；编辑打开与右上角齿轮相同的项目设置。右键点击接口可复制或删除，副本保存在原目录，名称末尾加 ` Copy`。

1. 新建项目，选默认标签，分别填写 iOS、Android、iPad 或 Web 各环境的 Base URL。每个标签最多 10 个环境。选标签图标时可预览；左侧项目栏可收起为图标栏。
2. 点击「＋」新建接口。未选中项目时，侧栏会自动展开「临时目录」，新接口显示在其下，使用完整 HTTP(S) URL，不需要标签或环境。保存后重启仍可打开；临时目录没有接口时自动隐藏。项目内接口仍使用标签的环境和相对路径。列表的环境标记显示环境名称首字，悬停查看全名。可用 `Cmd/Ctrl+S` 保存、`Cmd/Ctrl+Enter` 发送、`Cmd/Ctrl+F` 搜索。
3. 打开的接口各有一个标签页，重复点击会跳回原标签。标签之间切换保留草稿、响应和编辑视图。「设置 → 接口编辑」可开启失焦自动保存，默认关闭；关闭时发送不会顺便保存请求。
4. 规则库分为 Header 和请求参数两组。每个接口可各选一条，按「请求参数 → Header」执行。函数入口固定为 `process_request`，点击规则库旁的「？」可看输入输出示例。JS 使用受限 QuickJS；Python 和 Bash 需配置本机解释器。脚本按版本授予信任，Python / Bash 不是 OS 沙箱。
5. 「设置 → 数据与备份」导出或恢复密码加密的 `.xapi` 快照。整个工作区备份包含临时目录接口，按项目导出不包含。导入作为副本，脚本默认停用。默认不导出标记为密钥的值。数据库密钥分别由 Keychain / Credential Manager 保存。

产品路线和界面稿见 [设计文档](docs/design/README.md)。

## 开发

```sh
npm ci
npm run tauri -- dev
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
bash scripts/build-macos.sh
bash scripts/build-windows.sh
```

macOS 需要 Xcode 命令行工具。Windows 交叉打包从 macOS 运行，需要 `cargo-xwin`、LLVM 的 `clang-cl` / `lld-link` / `llvm-rc`、NSIS。脚本下载并校验用于 SQLCipher 的 Windows OpenSSL 静态库。也可在原生 Windows 上用相同的 OpenSSL headers 和 `libcrypto.lib` 目录构建。

| 目录 | 用途 |
| --- | --- |
| `src/renderer/` | React 工作台、接口编辑器与设置 |
| `src/shared/` | 前端共享数据类型与默认值 |
| `src-tauri/` | Tauri 命令、请求执行、本地存储与应用内更新 |
| `assets/branding/`、`docs/` | 应用标识、设计稿与版本说明 |
| `scripts/` | 双平台打包与更新清单生成 |

## 发布

同步更新 `package.json`、`package-lock.json`、`src-tauri/Cargo.toml` 和 `src-tauri/Cargo.lock` 中的应用版本，并在 `docs/release-notes/` 添加对应的 `v版本.md`。Tauri 配置直接读取 `package.json` 的版本。

打包时通过 `TAURI_SIGNING_PRIVATE_KEY` 指定与客户端公钥配套的原始签名私钥，再运行两个打包脚本和 `python3 scripts/release-assets.py`。将同一份 `release/` 产物上传到 GitHub Releases 和 Gitee 发行版，tag 使用 `v版本`。GitHub 的 `latest.json` 和它指向的更新包、签名应随同发布。后续 macOS 版本沿用发布的存储助手和仓库内固定的 SHA-256。私钥和仓库凭证只存放在本机受保护的位置。更新制品格式见 [Tauri 更新文档](https://v2.tauri.app/plugin/updater/)。

代码沿用仓库的 [Apache License 2.0](LICENSE)。
