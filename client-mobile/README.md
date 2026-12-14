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

- 直接双击 `scripts\build-android-apk.bat`，或在**项目根目录 `remote-control/`** 执行：

```bat
cd /d D:\path\to\remote-control
REM 默认仅编译主流 64 位 arm64-v8a；如需同时包含 32 位 armeabi-v7a 请加 -Abi all
scripts\build-android-apk.bat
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

#### 第一步：云端编译并下载无签名 `.ipa`

- 在 GitHub 仓库进入 `Actions -> Build Mobile Apps (Android APK & iOS Unsigned IPA) -> Run workflow` 手动触发（或推送 `v*` 标签自动触发）。
- 工作流在 `macos-latest` Runner 上交叉编译 `aarch64-apple-ios` 静态库 `librc_mobile_ffi.a`，自动注入局域网权限说明与粉色 AppIcon，执行 `flutter build ios --release --no-codesign`，生成 Artifact `RemoteControl-iOS-Unsigned-IPA`。
- 下载后解压得到 `RemoteControl-unsigned.ipa`（注意使用解压后的 `.ipa` 文件，而不是外层 `.zip`）。

#### 第二步：高版本 iOS（iOS 17.1+ / 18+ / 26+ / 27+）安装方法

高版本 iOS 无法使用 TrollStore 永久免签，在没有 $99 付费开发者账号和 Mac 的情况下，推荐以下方案：

**方案 A：Windows + Sideloadly 免费 Apple ID 自签（最稳妥、推荐）**

> 免费 Apple ID 签名每 **7 天**需续签一次，单台 iPhone 最多同时安装 3 个自签应用；建议使用备用免费 Apple ID 与主力 iCloud 隔离。

1. **安装工具与驱动**：下载并安装 [Sideloadly](https://sideloadly.io/)。若电脑尚未安装 Apple 驱动，按官网提示安装 **Apple 官网独立安装包版 iTunes 与 iCloud**（**不要安装 Microsoft Store 商店版**），安装后登录一次 iCloud 以初始化本地组件。
2. **连接设备**：用数据线将 iPhone 连接至 Windows，手机弹窗点击“信任此电脑”并输入锁屏密码，确认 Sideloadly 的 `iDevice` 栏已识别到设备。
3. **选择本地验证模式（防网络超时）**：展开 `Advanced Options`，将 `Anisette Option` 设为 **Local Anisette**（直接利用本机 iTunes/iCloud 生成验证数据，不依赖远程验证服务器）。
4. **签名并安装**：将 `RemoteControl-unsigned.ipa` 拖入左侧 IPA 区域，填入免费 Apple ID，勾选 `Automatically refresh`（同 Wi-Fi 下自动续签，后续无需插线），点击 **Start** 并按提示输入密码及双重认证（2FA）验证码，等待进度条显示 `Done.`。

**方案 B：SideStore（脱离电脑、手机端无线续签）**

- 适合经常外出、电脑不在身边续期的场景。
- 首次在 Windows 上使用 [SideStore](https://sidestore.io/) 配套的 `iLoader` + 免费 Apple ID 将 SideStore 装到 iPhone，之后把 `RemoteControl-unsigned.ipa` 传到手机导入 SideStore，开启配套 `LocalDevVPN` 即可直接在手机端完成 7 天无线续签。

**方案 C：其他可选方案**

- **第三方个人 UDID 证书分签**：购买绑定本机 UDID 的个人签名证书（通常一年有效、无 3 个应用上限，适合长期免续签自用）。
- **TrollStore（仅限旧版系统）**：若测试机为 iOS 14.0–16.6.1 / 部分 17.0，可直接导入无签名 `.ipa` 永久免签安装，无需 Apple ID。

#### 第三步：高版本 iOS 首次启动必做配置

1. **信任开发者证书**：打开 iPhone `设置 -> 通用 -> VPN与设备管理`，点开对应 Apple ID 证书并点击 **信任**。
2. **开启开发者模式（高版本 iOS 必做）**：前往 `设置 -> 隐私与安全性`，滑到底部打开 **开发者模式**，按提示重启手机并在重启后的弹窗中点击 **打开**（若此前看不到该选项，完成连电脑安装后即会自动出现）。
3. **授予本地网络权限**：打开桌面粉色图标的 **RemoteControl**，首次弹出“想查找并连接到本地网络上的设备”时点击 **允许**（用于局域网 UDP P2P 直连），随后填入服务器地址、认证端口（默认 `21115`）及账号密码登录。

#### 常见报错排障：`Failed to get anisette data` / `tls handshake eof`

使用 `iLoader`（底层 `isideload`）登录 Apple ID 时，如遇到如下报错：

```text
Failed to get anisette data for login
Timed out connecting to provisioning socket. Try a different anisette server.
IO error: tls handshake eof
```

说明程序连接远程 Anisette v3 验证服务器在 TLS 握手阶段超时或被中断，可按以下任一方式解决：

1. **开启代理 TUN 模式并切换 Anisette 节点**：Rust 命令行/GUI 工具默认不走 Windows 系统 HTTP 代理，请在代理客户端中开启 **TUN / 虚拟网卡模式**，然后在 iLoader 右上角 `Settings -> Anisette Server` 更换其他 v3 服务器（如 `https://ani.sidestore.app`、`https://ani.sidestore.zip`、`https://ani.jkcoxson.com`、`https://ani.npeg.us`），重启 iLoader 后重试登录。
2. **改用 Sideloadly 的 `Local Anisette` 模式**：按上方 **方案 A** 使用本机独立版 iTunes + iCloud 进行本地验证，彻底绕开远程 Anisette 服务器。

---

## 四、本地校验命令

```powershell
cd client-mobile
flutter pub get
dart analyze
flutter test
```
