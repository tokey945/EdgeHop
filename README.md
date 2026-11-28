# EdgeHop

Tauri 2 桌面原型。Windows 和 macOS 共用一套界面，各自实现原生输入适配器。支持跨屏键鼠、文字与图片剪贴板同步，以及双向文件传输。[验收用例及评审门槛](docs/acceptance.md)。

## 构建与运行

需要 Node.js 22.12+、npm、Rust 1.85.1 或更高版本。Windows 构建需要 MSVC C++ 生成工具、Windows SDK 和 WebView2；Mac 构建需要 Xcode Command Line Tools。请在对应平台构建。

```sh
npm ci
npm run build
cargo test --locked --manifest-path src-tauri/Cargo.toml
npm run tauri -- dev
```

双机测试使用嵌入前端资源的桌面程序。在 Windows 运行 `npm run tauri -- build --debug --no-bundle`，启动 `src-tauri/target/debug/kmshare.exe`。在 Mac 运行 `npm run tauri -- build --debug --bundles app`，打开 `src-tauri/target/debug/bundle/macos/EdgeHop.app`。调试时固定应用位置，便于检查系统授权。

## 双机操作

1. 两台电脑接入同一局域网。Windows 和 Mac 均支持扩展桌面。在接收端打开应用，选择「接收端 → 开始监听」，记下界面显示的 IPv4 地址。Windows 防火墙如有提示，仅按实际需要允许专用网络。
2. 在主控端填写接收端 IP，按两台屏幕的实际位置选择「本机左侧」或「本机右侧」。接收端监听 TCP 47682。
3. 两边核对完整配对码后分别确认。Mac 按角色允许「系统设置 → 隐私与安全性 → 辅助功能」，作为主控还需「输入监控」。授权后若系统提示，退出并重新打开应用。若系统提示访问本地网络，允许 EdgeHop 连接。
4. 松开键盘和鼠标按键，从指定边缘移出。键鼠输入随光标切换；拖动操作请在目标电脑内开始并结束。返回时从相邻边缘向回移。Windows 键对应 Command，Alt 对应 Option，中文输入法使用接收端当前设置。
5. 按主控实体键盘上的 F12（部分 Mac 为 Fn + F12）可紧急收回。任一端也可点「停止共享」。交换角色时先停止现有会话。

每台电脑将整组显示器视为一个桌面。例如 Mac 放在 Windows 右边，只有最右侧屏幕的右边缘连接 Mac。上下堆叠的多块屏幕若共享同一最外边缘，按从上到下的有效高度映射到 Mac 屏幕。插拔显示器或调整排列后重新连接。

## 剪贴板与文件

配对后，「传输中心」的「自动同步剪贴板」默认开启。在一端复制纯文本或截图后，可在另一端粘贴。单次纯文本上限为 40 KiB，图片按解码后的 RGBA 像素计算，上限为 64 MiB。两端都需要支持图片同步。

将文件拖入传输中心或点击选择文件，每个文件最多 4 GiB。接收端保存到系统下载目录下的 `EdgeHop` 文件夹。同名文件会提示冲突。成功接收后可点击「打开保存位置」，文件已移动或删除时会提示。

## 原型边界

原型使用 Noise XX 会话加密，每次连接都生成临时身份与新的核对码；关闭窗口或断开会话会释放已注入的按键。仅支持普通登录桌面、常见键盘键位和鼠标左/右/中键。Mac 系统保留快捷键、Windows 提权窗口及特殊设备需单独验证。当前界面采用 shadcn 风格。托盘、保存受信设备、正式分发与签名在真机原型评审后进入开发。
