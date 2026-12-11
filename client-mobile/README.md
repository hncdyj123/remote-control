# RemoteControl Mobile Client (Android & iOS — 手机控电脑)

基于 **Flutter + Rust (`rc-core` + `rc-mobile-ffi`)** 的跨平台移动端主控客户端，100% 复用桌面端信令、UDP P2P 打洞直连、TCP 中继回退与 X25519 + ChaCha20-Poly1305 端到端加密协议栈。

---

## 功能清单

* **账号与设备同步**：支持账号密码登录（自动同步服务端下发的信令与中继端口）、查看同账号在线设备并一键发起免密/验证码连接、设备备注与解绑、伙伴设备簿与控制历史审计。
* **手机控电脑专属交互**：
  * **触控板模式（默认）**：单指滑动控制虚拟鼠标光标、单击左键、双击、长按或双指轻点右键、双指上下滑滚轮、双指捏合缩放与平移、一键“拖拽锁”按住左键拖选窗口/文字。
  * **直触模式**：指哪点哪，适合大屏或放大画布后的直接点击与拖拽。
  * **悬浮快捷键栏**：粘滞修饰键（`Ctrl` / `Alt` / `Shift` / `Win`）、方向键、`Esc`/`Tab`/`Enter`/`BS`/`Del`、常用组合键（`Ctrl+C/V/X/Z/A`、`Win+D`、`Alt+Tab`、`Alt+F4`、`F5`、`Ctrl+Alt+Del`）。
  * **中文/英文输入法直传**：点击“输入”呼出系统输入法发送 UTF-8 文本至远端 PC。
  * **剪贴板文本双向同步**：自动接收远端电脑复制的文本到手机剪贴板，支持一键推送手机剪贴板文本至远端。
  * **画质与帧率切换**：支持 `720P / 1080P / 2K / 4K / 8K` 与 `15 / 30 / 45 / 60 FPS` 实时调整、横竖屏锁定与屏幕常亮。

---

## 无 AppID / 无付费开发者账号打包与安装指南

### 1. Android（Windows 本地或 GitHub Actions 一键出 APK）

Android 不需要注册或付费申请任何 AppID（包名 `com.rc.mobile` 仅本地配置）。

**方式 A：Windows 本地打包（需安装 Flutter SDK + Android SDK/NDK + `cargo-ndk`）**

```powershell
# 首次安装 cargo-ndk
cargo install cargo-ndk

# 一键交叉编译 Rust .so + 自动生成本地免费自签名证书 + 输出 APK 到 dist/mobile/
powershell -ExecutionPolicy Bypass -File .\scripts\build-android-apk.ps1
```

**方式 B：GitHub Actions 云端打包（本机无需安装 Android SDK / Flutter）**
* 推送仓库到 GitHub，进入 `Actions -> Build Mobile Apps -> Run workflow`，构建完成后直接下载 `RemoteControl-Android-APK` Artifact。
* 将 `RemoteControl-app-arm64-v8a-release.apk` 发至手机点击安装（允许“安装未知来源应用”）或 `adb install` 安装，**永久有效**。

---

### 2. iOS（无 Mac、无 $99 付费开发者账号：云端编无签 IPA + Windows 自签安装）

1. **云端编译无签名 `.ipa`**：
   * 推送代码至 GitHub，手动触发 `Actions -> Build Mobile Apps`（或在打 `v*` 标签时自动触发）。
   * 工作流会在免费的 `macos-latest` Runner 上编译 `aarch64-apple-ios` 静态库 `librc_mobile_ffi.a`，执行 `flutter build ios --release --no-codesign`，并输出 `RemoteControl-unsigned.ipa`（位于 `RemoteControl-iOS-Unsigned-IPA` Artifact）。
2. **Windows 本地安装到 iPhone**：
   * **方案 A — Sideloadly（最简单）**：Windows 安装 [Sideloadly](https://sideloadly.io/)，USB 连接 iPhone，拖入 `RemoteControl-unsigned.ipa`，登录**普通免费 Apple ID** 即可签名安装（每 7 天续签一次，单机最多 3 个自签 App）。
   * **方案 B — SideStore（免电脑自动续签）**：首次用电脑在 iPhone 装好 SideStore 后，即可在手机上导入 `RemoteControl-unsigned.ipa` 并在局域网内一键 7 天续签。
   * **方案 C — TrollStore（旧系统永久免签）**：若测试机为 iOS 14.0–16.6.1 / 17.0，可直接导入无签名 `.ipa`，无需 Apple ID 且永久不过期。
3. **首次打开信任证书**：在 iPhone `设置 -> 通用 -> VPN与设备管理` 中点击信任你的 Apple ID 证书后即可启动；首次局域网直连请允许“本地网络”权限。
