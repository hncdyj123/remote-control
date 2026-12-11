# RemoteControl Mobile Client（Android & iOS — 手机控电脑）

基于 **Flutter + Rust (`crates/rc-core` + `crates/rc-mobile-ffi`)** 构建的跨平台移动端主控客户端，100% 复用桌面端信令、UDP P2P 打洞直连、TCP 中继回退以及 X25519 + ChaCha20-Poly1305 端到端加密协议栈，视觉配色与桌面端玫瑰粉浅色/深色主题保持一致。

---

## 一、功能清单

- **账号与设备同步**
  - 账号密码登录（通过 `21115` 认证端口自动同步服务端下发的信令与中继端口）。
  - 查看同账号在线电脑并一键发起免密/验证码连接，支持设备备注修改、设备解绑、伙伴设备簿与远程控制历史记录。
- **手机控电脑专属交互**
  - **触控板模式（默认）**：单指滑动精准移动虚拟鼠标光标、单击左键、双击、长按或双指轻点右键、双指上下滑滚轮、双指捏合缩放与平移、一键“拖拽锁”按住左键拖选窗口或文字。
  - **直触模式**：指哪点哪，适合大屏设备或放大画布后直接点击与拖拽。
  - **悬浮快捷键栏**：粘滞修饰键（`Ctrl` / `Alt` / `Shift` / `Win`）、方向键、`Esc` / `Tab` / `Enter` / `BS` / `Del`、常用 PC 组合键（`Ctrl+C/V/X/Z/A`、`Win+D`、`Alt+Tab`、`Alt+F4`、`F5`、`Ctrl+Alt+Del`）。
  - **输入法文本直传**：点击“输入”呼出系统输入法发送中文/英文/符号至远端电脑。
  - **剪贴板文本双向同步**：自动将远端电脑复制的文本同步到手机剪贴板，支持一键推送手机剪贴板文本至远端。
  - **画质与帧率调节**：支持 `720P / 1080P / 2K / 4K / 8K` 与 `15 / 30 / 45 / 60 FPS` 实时切换、横竖屏锁定与屏幕常亮。

---

## 二、目录结构

```text
client-mobile/
├── pubspec.yaml                  # Flutter 依赖声明（ffi / path_provider / wakelock_plus）
├── lib/
│   ├── main.dart                 # 应用入口与路由切换
│   ├── theme/app_theme.dart      # 与桌面端一致的玫瑰粉浅色/深色主题配置
│   ├── ffi/rc_bindings.dart      # dart:ffi 绑定（Android .so / iOS DynamicLibrary.process）
│   ├── models/app_state.dart     # 状态快照模型与 Windows 虚拟键码常量
│   ├── controllers/rc_controller.dart  # 状态轮询、RGBA 帧纹理更新与剪贴板桥接
│   └── screens/
│       ├── login_screen.dart     # 登录与服务器认证端口配置页
│       ├── home_screen.dart      # 远程协助 / 设备列表 / 控制记录 / 设置页
│       └── remote_viewer_screen.dart   # 全屏远控画布与手势/快捷键工具栏
├── android/                      # Android 工程配置与粉色启动图标
└── test/widget_test.dart         # 基础单元测试
```

---

## 三、打包与安装指南（无需付费开发者账号）

### 1. Android APK

Android 的 `applicationId`（`com.rc.mobile`）仅在本地 `build.gradle.kts` 中定义，无需注册或付费申请应用商店账号。

**方式 A：Windows 本地一键编译**

前置环境：JDK 21、Rust 工具链 + `cargo install cargo-ndk`、Flutter SDK、Android SDK（含 Platform 36 / Build-Tools 36 / NDK）。

```powershell
# 默认仅编译主流 64 位 arm64-v8a；如需同时包含 32 位 armeabi-v7a 请加 -Abi all
powershell -ExecutionPolicy Bypass -File .\scripts\build-android-apk.ps1
```

脚本会自动完成：
1. 调用 `cargo ndk` 将 `crates/rc-mobile-ffi` 编译为 `librc_mobile_ffi.so`；
2. 首次运行自动用 `keytool` 生成免费本地自签名证书（`android/rc-release-keystore.jks` 与 `android/key.properties`，均已被 `.gitignore` 忽略，可通过环境变量 `RC_KEYSTORE_PASS` 自定义口令，未设置时自动随机生成）；
3. 输出正式包至 `dist/mobile/RemoteControl-app-arm64-v8a-release.apk`。

**方式 B：GitHub Actions 云端打包（本机无需安装 Android SDK / Flutter）**
- 打开仓库 `Actions -> Build Mobile Apps (Android APK & iOS Unsigned IPA) -> Run workflow`。
- 构建完成后下载 `RemoteControl-Android-APK` Artifact，将 `.apk` 发送到手机点击安装（允许“安装未知来源应用”）或通过 `adb install -r` 安装，**永久有效**。

---

### 2. iOS 无签名 IPA（无 Mac、无 $99 付费开发者账号）

1. **云端编译无签名 `.ipa`**
   - 在 GitHub 仓库进入 `Actions -> Build Mobile Apps (Android APK & iOS Unsigned IPA)` 手动触发（或推送 `v*` 标签自动触发）。
   - 工作流在 `macos-latest` Runner 上交叉编译 `aarch64-apple-ios` 静态库 `librc_mobile_ffi.a`，注入局域网权限说明与粉色 AppIcon，执行 `flutter build ios --release --no-codesign`，输出 `RemoteControl-unsigned.ipa`（Artifact：`RemoteControl-iOS-Unsigned-IPA`）。
2. **安装到 iPhone**
   - **Sideloadly（Windows/macOS 通用，最简单）**：下载 [Sideloadly](https://sideloadly.io/)，USB 连接 iPhone，拖入 `RemoteControl-unsigned.ipa`，使用**普通免费 Apple ID** 签名安装（每 7 天续签一次，单机最多 3 个自签应用）。
   - **SideStore（免电脑无线续签）**：首次用电脑装好 [SideStore](https://sidestore.io/) 后，可在 iPhone 本地导入 `.ipa` 并一键续签。
   - **TrollStore（旧系统永久免签）**：若设备为支持的旧版 iOS，可直接免签永久安装，无需 Apple ID。
3. **首次运行配置**
   - 前往 iPhone `设置 -> 通用 -> VPN与设备管理` 信任对应证书后即可启动；首次在局域网直连电脑时请允许“本地网络”权限。

---

## 四、本地校验命令

```powershell
cd client-mobile
flutter pub get
dart analyze
flutter test
```
