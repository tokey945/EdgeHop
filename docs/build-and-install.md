# 构建和安装 EdgeHop

在 Windows 上构建 Windows 程序，在 Mac 上构建 macOS 应用。下面的命令均从项目根目录执行（该目录包含 package.json 和 src-tauri）。升级已有安装时，先在两端停止共享并退出旧版，再替换应用。

## 准备构建环境

两端均需 Node.js 22.12 或更高版本、npm 和通过 rustup 安装的稳定版 Rust。用以下命令确认工具可用并按仓库锁文件安装前端依赖。

```sh
node --version
npm --version
rustc --version
cargo --version
npm ci
```

- Windows 需要 Visual Studio Build Tools 的「使用 C++ 的桌面开发」工作负载、Windows SDK 和 Microsoft Edge WebView2 Runtime。Rust 使用 MSVC 工具链，可用 `rustc -vV` 检查 host 是否以 `windows-msvc` 结尾。
- macOS 需要 Xcode Command Line Tools。运行 `xcode-select -p` 检查，缺少时运行 `xcode-select --install` 并等待安装完成。默认产物使用当前 Rust 工具链的处理器架构。

## Windows：构建并安装 EXE

### 安装包

在 PowerShell 中运行：

```powershell
npm run tauri -- build --bundles nsis
Get-ChildItem .\src-tauri\target\release\bundle\nsis\*.exe
```

双击上一步生成的 `*-setup.exe`，按安装向导操作，完成后从开始菜单打开 EdgeHop。升级时使用同一安装位置。如果之前手动复制过程序，确认快捷方式指向本次安装的版本。

### 单独的可执行文件

如果要沿用本项目双机测试使用的手动安装方式，可直接构建应用程序。下面的命令将它安装到当前用户目录，保留固定的文件名和路径。

```powershell
npm run tauri -- build --no-bundle
if ($LASTEXITCODE -ne 0) { throw 'EdgeHop 构建失败' }
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\EdgeHop'
New-Item -ItemType Directory -Force -Path $installDir | Out-Null
$exe = Join-Path $installDir 'EdgeHop.exe'
Copy-Item -LiteralPath '.\src-tauri\target\release\kmshare.exe' -Destination $exe -Force -ErrorAction Stop
Start-Process -FilePath $exe
```

构建输出名为 `kmshare.exe`，源自 Rust 包名。该 EXE 已嵌入前端资源，目标电脑需安装 WebView2 Runtime。如果复制时提示文件正在使用，退出正在运行的 EdgeHop 后重试。

## macOS：构建并安装 APP

在 Mac 终端中运行：

```sh
npm run tauri -- build --bundles app
```

成功后可在 `src-tauri/target/release/bundle/macos/EdgeHop.app` 找到完整应用包。退出旧版后，使用下列命令安装到当前用户的「应用程序」目录并打开：

```sh
mkdir -p "$HOME/Applications" &&
ditto "src-tauri/target/release/bundle/macos/EdgeHop.app" "$HOME/Applications/EdgeHop.app" &&
open "$HOME/Applications/EdgeHop.app"
```

如果现有版本在系统的「应用程序」目录（`/Applications`），也可以在 Finder 中将新应用拖到该目录并选择替换。始终从同一个安装位置启动，以便核对权限。需要拖放安装用的磁盘映像时，运行 `npm run tauri -- build --bundles dmg`，产物位于 `src-tauri/target/release/bundle/dmg/`。对外分发 macOS 应用时，Developer ID 签名和公证需另外配置。

## 验证安装

1. 两台设备均从安装位置打开 EdgeHop。构建命令会自动编译并嵌入前端，运行安装版无需启动开发服务器。
2. 在 Mac 的 EdgeHop 工作台点「去设置」。macOS 27.3 的控制权限位于「隐私与安全性 → 系统与App保护覆盖」。检查已有条目，或点「+」从「最近请求」中选择 EdgeHop。若找不到，点「选取App…」，在悬浮窗点「复制应用路径」，回到文件选择窗口按 ⇧⌘G，粘贴路径并回车。核对应用和控制范围，按系统提示确认。旧版系统可在「设备控制与数据访问」或「辅助功能」中添加应用。使用 Mac 键鼠控制对端还需开启「输入监控」，包括接收端反向跨屏。系统要求时退出并重新打开应用。
3. 两台电脑接入同一局域网。接收端选择「开始监听」，主控端输入接收端 IPv4 地址，选好屏幕方向并连接。接收端核对来源地址后点「允许连接」。接收端需要能够接收入站 TCP 47682；Windows 出现防火墙提示时按需允许专用网络。
4. 从主控移向对端，再从相邻边缘跨回。打开「连接诊断」可查看本次连接和控制切换记录。

修改代码后，可用 `cargo test --locked --manifest-path src-tauri/Cargo.toml` 执行 Rust 测试，用 `npm run build` 单独检查前端。桌面打包应使用上面的 Tauri 构建命令。

## 发布到 GitHub Releases

将代码推到 GitHub 后，推送与 `src-tauri/tauri.conf.json` 版本一致的标签会启动打包。以当前版本 0.2.0 为例，在准备发布的提交上运行：

```sh
git push origin HEAD
git tag v0.2.0
git push origin v0.2.0
```

在 Actions 中查看 **Build release installers**。两个构建都成功后，工作流会创建 Release 草稿，并把 Windows x64 的 NSIS 安装程序（`*-setup.exe`）和兼容 Apple Silicon、Intel 的 macOS 通用安装镜像（`*.dmg`）附到 Assets。打开 Releases，核对草稿资产并选择 **Publish release**，用户即可下载。

默认工作流使用 macOS 本地签名，尚未配置 Apple Developer ID 公证或 Windows 发布者签名。下载后可能出现系统安全提示。发布后续版本时，先更新项目版本、提交，再推送新的版本标签。

已有标签但没有构建记录时，推送含手动触发入口的工作流提交，然后在 Actions → Build release installers → Run workflow 中选择默认分支，填写已有标签（例如 `v0.2.0`）。安装包会使用该标签对应的源码构建。
