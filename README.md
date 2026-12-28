# RemoteControl

> **免责声明 / Disclaimer**：本项目仅供学习研究、个人多设备管理及合法授权远程协助使用，严禁用于任何非法用途；一切使用行为与风险责任由使用者自行承担，作者不承担连带责任。基于 [MIT License](./LICENSE) 开源。
>
> For learning, research, personal multi-device management, and authorized remote assistance only; any illegal use is strictly prohibited. Users assume full responsibility for their usage. Licensed under [MIT License](./LICENSE).

一套自托管、端到端加密（E2EE）、支持 **UDP P2P 打洞直连优先 + TCP 中继无缝回退** 的跨平台远程控制套件。

- **Windows 桌面端 (`client-rust/`)**：基于 **Rust + egui/eframe + Tokio**，控制端与被控端二合一，单文件独立运行、低内存占用，内置 LocalSystem 特权服务以支持锁屏与 UAC 弹窗操作。
- **Android & iOS 移动端 (`client-mobile/`)**：基于 **Flutter + Rust Core (`crates/rc-mobile-ffi`)**，100% 复用桌面端信令、P2P 打洞、中继与加密协议栈，当前支持**手机控电脑**，界面采用与桌面端一致的玫瑰粉浅色/深色主题。
- **信令与中继服务端（双语言等价实现，协议 100% 互通）**：
  - **Rust 服务端 (`server-rust/`)**：基于 **Rust + Tokio**，支持交叉编译为 **零依赖 Linux 静态二进制 (`x86_64-unknown-linux-musl`)**，适合轻量云服务器直接运行。
  - **Java 服务端 (`server-java/`)**：基于 **JDK 21 + Spring Boot 3 + Netty 4**，内置同款 Web 管理后台与完整 REST API，方便与企业 Java 体系集成。

---

## 核心特性

### 1. 网络传输与端到端安全
- **局域网直连 > 公网 UDP P2P 打洞 > TCP 中继自动回退**：客户端通过服务端 UDP 探测端口识别公网映射地址并上报局域网/IPv6 候选地址；发起远控时并发打洞，超时（默认 `2.8s`）或处于对称型 NAT / UDP 阻断网络时无缝切换至服务端 TCP 中继。
- **X25519 + ChaCha20-Poly1305 端到端加密**：每次会话动态协商会话密钥，中继服务器仅零拷贝转发密文数据帧，无法读取屏幕画面、键鼠输入、剪贴板或文件内容。
- **全链路账号登录与防扫描鉴权（`21115–21117`）**：
  - 首次启动自动生成随机强管理员密码与 HMAC 签名密钥并持久化至 `data/store.json`（也可通过环境变量注入）。
  - 客户端通过 `21115` 认证端口登录获取访问令牌后，服务端自动下发信令与中继端口；`21116`（TCP/UDP）与 `21117`（TCP 中继）均校验令牌，并内置 IP 失败限流拦截恶意扫描。

### 2. 三重鉴权、账号同步与无人值守
- **9 位设备识别码**（`XXX XXX XXX`）+ **6 位数字字母混合单次验证码**（剔除 `B/I/L/O/S/Z` 易混淆字符，会话结束后自动轮换失效）。
- **长期验证码（无人值守密码）**：支持 6~32 位字母 + 数字 + 特殊符号组合（区分大小写，本地哈希保存）。
- **同账号设备同步**：登录同一账号的桌面与移动设备自动同步在线状态，支持备注、解绑以及可选的**同账号免密直连**。

### 3. 桌面端深度体验（Windows 10 / 11）
- **锁屏 / UAC / `Ctrl+Alt+Del` 支持**：安装包自动注册 `RemoteControlService`（LocalSystem），支持在锁屏界面、管理员权限窗口和 UAC 提示框下正常采集画面与注入键鼠。
- **DXGI 桌面复制 + 多显示器 + 远程音频**：优先使用 Windows DXGI Desktop Duplication 高性能抓屏（支持多显示器独立/合并视图切换与 GDI 自动回退），并支持被控端系统音频（WASAPI Loopback + IMA-ADPCM 4:1 压缩）实时回传。
- **全屏系统组合键透传与本地键鼠优先**：全屏模式下支持将 `Win+`、`Alt+Tab`、`Win+L` 透传至远端（顶部悬浮栏可一键切换「远端 / 本机」）；同时基于低级钩子精准区分本地物理输入，本机用户操作时自动进入保护窗口（默认 `1.5s`）。
- **双栏可靠文件传输、剪贴板与弱网重连**：支持本地/远端文件浏览、断点续传、SHA-256 校验、跨机剪贴板同步，以及弱网断线自动指数退避重连（保留远控界面与最后画面）。
- **自适应画质与脏矩形分块传输**：支持 `720P / 1080P / 2K / 4K / 8K` 画质预设、P2P 高帧率调节、开机静默自启、系统托盘与双向控制历史审计。

### 4. 移动端专属交互（Android & iOS，手机控电脑）
- **触控板模式 / 直触模式一键切换**：默认提供虚拟指针与平滑相对移动，支持单击、双击、长按/双指轻点右键、焦点双指捏合缩放与平移、一键左键拖拽锁，以及右下角可拖拽悬浮飞梭滚轮（顺时针下滚、逆时针上滚、中心中键）。
- **实时键盘直输、快捷键栏与文件/音频支持**：点击「输入」直接呼出系统输入法实时键入中英文；内置 `Ctrl` / `Alt` / `Shift` / `Win` 粘滞修饰键与常用 PC 组合键、剪贴板双向同步、手机↔电脑双向文件传输、多显示器切换与 Android 远程音频播放。

---

## 系统架构与目录结构

```mermaid
flowchart LR
    M["Flutter 移动端 (控制端)\nAndroid / iOS + Rust FFI"] -- "1. HTTP 登录 (21115) / 信令 (21116)" --> S["信令 + 中继 + 认证服务器\nRust (Tokio) 或 Java (Netty)"]
    C1["Windows 桌面端 (控制端)\nRust + egui"] -- "1. HTTP 登录 (21115) / 信令 (21116)" --> S
    C2["Windows 桌面端 (被控端)\nRust + LocalSystem 服务"] -- "1. 注册心跳 / UDP 探测 (21116)" --> S
    C1 <-- "2. 优先: UDP P2P 打洞直连 (E2EE)" --> C2
    M <-- "2. 优先: UDP P2P 打洞直连 (E2EE)" --> C2
    C1 -. "3. 失败回退: TCP 中继透传 (21117, E2EE)" .-> S
    M -. "3. 失败回退: TCP 中继透传 (21117, E2EE)" .-> S
    S -. "3. 失败回退: TCP 中继透传 (21117, E2EE)" .-> C2
```

```text
remote-control/
├── Cargo.toml                    # Rust Workspace（rc-core / rc-mobile-ffi / client-rust）
├── README.md                     # 项目总览、架构、构建与部署文档
├── LICENSE                       # MIT 开源许可
├── .github/workflows/
│   ├── release.yml               # GitHub Actions 全平台发版（Windows / Linux / Android / iOS）
│   └── build-mobile.yml          # GitHub Actions 移动端单独打包（Android APK + iOS 无签名 IPA）
├── crates/
│   ├── rc-core/                  # 跨平台核心库（协议、E2EE、P2P/中继引擎、文件传输、音频编解码）
│   └── rc-mobile-ffi/            # 移动端 C-ABI FFI 桥接库（Android .so / iOS .a）
├── client-rust/                  # Windows 桌面客户端（控制端 + 被控端二合一 + 安装包脚本）
├── client-mobile/                # Flutter 移动端客户端（Android & iOS，手机控电脑）
├── server-rust/                  # Rust 版信令、中继与认证服务端（支持 Linux musl 静态编译）
├── server-java/                  # Java 版信令、中继与认证服务端（JDK 21 + Spring Boot 3 + Netty 4）
│   ├── pmd-ruleset.xml           # PMD 7 静态代码检查规则集
│   ├── rc-common/                # 公共封装、常量、枚举、DTO/VO/Param 与签名工具
│   ├── rc-service/               # 账号与设备持久化、设备注册表、中继会话服务
│   └── rc-web/                   # Netty 信令/UDP/中继网关、HTTP API 与内置 Web 后台
├── scripts/                      # Windows (.bat / .ps1) 与 macOS/Linux (.sh) 一键构建与演示脚本
└── dist/                         # 构建输出目录（二进制与安装包已被 .gitignore 忽略）
```

---

## 通信端口与协议说明

Java 版与 Rust 版服务端实现完全一致的协议，客户端可无缝切换任意服务端：

| 端口（默认） | 协议 | 用途 | 帧格式 |
| :--- | :--- | :--- | :--- |
| `21115` | HTTP | **认证、设备管理与 Web 后台 (`/admin`)**：账号登录、令牌续期、同账号设备查询、管理员用户/设备管理 | `JSON (AjaxResult)` / HTML |
| `21116` | TCP | **信令通道**：携带访问令牌注册设备、心跳、在线查询、会话鉴权、候选地址交换、中继令牌签发 | `4 字节大端长度 + UTF-8 JSON` |
| `21116` | UDP | **NAT 探测通道**：客户端复用 P2P UDP Socket 发送带签名探测包，服务端返回公网反射 `IP:Port` | `UTF-8 JSON` 数据报 |
| `21117` | TCP | **中继转发通道**：P2P 超时回退时校验一次性 HMAC `relayToken`，双向零拷贝透传密文帧 | `4 字节大端长度 + 二进制密文载荷` |

---

## 环境要求（本地编译时才需要）

> **提示**：如果你只通过 **GitHub Actions 云端打包**，本机**无需安装**任何编译环境，直接看下方「方式 A：GitHub Actions 一键全平台打包」即可。

| 目标产物 | 本地构建前置环境 |
| :--- | :--- |
| Windows 桌面端 (`rc-client.exe`) | Rust 工具链（MSVC） |
| Windows `.exe` / `.msi` 安装包 | 额外安装 [Inno Setup 6](https://jrsoftware.org/isinfo.php) 与 [WiX Toolset v3](https://wixtoolset.org/) |
| Rust 服务端 (`server-rust`) | Rust 工具链（Windows 交叉编译 Linux 静态版需 `rustup target add x86_64-unknown-linux-musl` + `zigbuild`/musl 链接器） |
| Java 服务端 (`server-java`) | JDK 21 + Maven 3.9+ |
| Android APK (`client-mobile`) | Flutter SDK + JDK 21 + Android SDK/NDK + `cargo install cargo-ndk` |
| iOS 无签名 IPA (`client-mobile`) | macOS + Xcode + Flutter SDK + `rustup target add aarch64-apple-ios`（Windows 用户直接用 GitHub Actions） |

---

## 一键脚本一览（`scripts/`）

Windows 下所有 PowerShell 脚本均提供同名 **`.bat` 快捷启动器**：支持**直接在资源管理器中双击运行**，或在**任意目录**的 CMD / PowerShell 中直接调用（无需手动设置 PowerShell 执行策略，且支持透传参数）。

| Windows 快捷脚本（推荐直接双击或调用） | 对应 PowerShell / Shell 脚本 | 可选参数示例 | 输出产物路径 |
| :--- | :--- | :--- | :--- |
| `scripts\build-windows-installers.bat` | `scripts\build-windows-installers.ps1` | `-Format all\|exe\|msi\|portable`、`-SkipCargoBuild` | `dist\windows\` |
| `scripts\build-android-apk.bat` | `scripts\build-android-apk.ps1` | `-Abi arm64-v8a\|all`、`-SkipRustBuild`、`-DebugApk` | `dist\mobile\` |
| `scripts\build-linux-servers.bat` | `scripts\build-linux-servers.ps1` | 无 | `dist\linux\` |
| `scripts\run-local-demo.bat` | `scripts\run-local-demo.ps1` | `-ServerType rust\|java` | 启动本地服务端 + 双客户端 |
| *(macOS 专用)* | `scripts/build-ios-rust.sh` | 无 | `client-mobile/ios/Runner/librc_mobile_ffi.a` |

---

## 快速构建与部署

> 下方所有命令均已明确标注**执行目录**，请按提示先 `cd` 到对应目录再执行。

### 方式 A：GitHub Actions 云端一键全平台打包（推荐，本机零环境依赖）

1. **全平台发版（Windows + Linux 服务端 + Android APK + iOS 无签名 IPA）**：
   - 在 GitHub 仓库打开 `Actions -> Release All Platforms -> Run workflow` 手动触发；
   - 或在**项目根目录 `remote-control/`** 推送 `v*` 标签自动触发并生成 GitHub Release：
     ```bash
     # 执行目录: 项目根目录 remote-control/
     git tag -a v1.0.3 -m "Release v1.0.3"
     git push origin v1.0.3
     ```
2. **仅打包移动端（Android APK + iOS 无签名 IPA）**：
   - 在 GitHub 仓库打开 `Actions -> Build Mobile Apps (Android APK & iOS Unsigned IPA) -> Run workflow` 手动触发。
   - 构建完成后在页面底部下载 `RemoteControl-Android-APK` 与 `RemoteControl-iOS-Unsigned-IPA`（iOS 免付费账号安装教程见 [`client-mobile/README.md`](./client-mobile/README.md)）。

---

### 方式 B：Windows 本地构建与运行

#### 1. 构建 Windows 桌面客户端（Windows 10 / 11）

- **仅编译单文件便携版**（执行目录：**项目根目录 `remote-control/`**）：
  ```powershell
  cd D:\path\to\remote-control
  cargo build --release -p rc-client
  # 输出: target\release\rc-client.exe
  ```
- **直接运行桌面客户端调试**（执行目录：**项目根目录 `remote-control/`**）：
  ```powershell
  cd D:\path\to\remote-control
  cargo run --release -p rc-client
  ```
- **一键打包 `.exe` 安装包 + `.msi` 安装包 + 便携版**：
  > 首次打包需安装 [Inno Setup 6](https://jrsoftware.org/isinfo.php)（`winget install --id JRSoftware.InnoSetup --exact`）与 [WiX Toolset v3](https://wixtoolset.org/)（`winget install --id WiXToolset.WiXToolset --exact`）。如安装于自定义目录，可通过环境变量 `INNO_SETUP_DIR` / `WIX` 指定路径。

  - **双击运行**：直接双击 `scripts\build-windows-installers.bat`（默认打包 `all`）。
  - **命令行运行**（执行目录：**项目根目录 `remote-control/`**，也支持在任意目录用完整路径调用）：
    ```bat
    cd /d D:\path\to\remote-control
    scripts\build-windows-installers.bat
    REM 可按需只打某一种格式:
    scripts\build-windows-installers.bat -Format exe
    scripts\build-windows-installers.bat -Format msi
    scripts\build-windows-installers.bat -Format portable
    ```
  - 产物位于 `dist\windows\`：`RemoteControl-Setup-<ver>-x64.exe`、`RemoteControl-<ver>-x64.msi`、`rc-client-<ver>-x64-portable.exe`。

#### 2. 本地构建 Android APK（Windows）

详见 [`client-mobile/README.md`](./client-mobile/README.md)（无需付费开发者账号，首次运行会自动生成本地自签名密钥）。

- **双击运行**：直接双击 `scripts\build-android-apk.bat`（默认打包 `arm64-v8a`）。
- **命令行运行**（执行目录：**项目根目录 `remote-control/`**）：
  ```bat
  cd /d D:\path\to\remote-control
  scripts\build-android-apk.bat
  REM 同时打包 64 位 + 32 位:
  scripts\build-android-apk.bat -Abi all
  REM 仅重新打 Flutter 层（跳过 Rust NDK 编译）:
  scripts\build-android-apk.bat -SkipRustBuild
  ```
- 产物位于 `dist\mobile\RemoteControl-app-arm64-v8a-release.apk`。

#### 3. 本地构建 Linux 服务端发行包（Windows）

- **双击运行**：直接双击 `scripts\build-linux-servers.bat`。
- **命令行运行**（执行目录：**项目根目录 `remote-control/`**）：
  ```bat
  cd /d D:\path\to\remote-control
  scripts\build-linux-servers.bat
  ```
- 产物位于 `dist\linux\`：`rc-server-rust-linux-amd64.tar.gz` 与 `rc-server-java-linux.tar.gz`。

#### 4. 本地单独启动服务端（Windows / macOS / Linux 开发调试）

- **启动 Rust 服务端**（执行目录：**`server-rust/`**，注意它不在根目录 Cargo workspace 内）：
  ```powershell
  cd D:\path\to\remote-control\server-rust
  cargo run --release
  ```
- **启动 Java 服务端**（执行目录：**`server-java/`**）：
  ```powershell
  cd D:\path\to\remote-control\server-java
  mvn -B package
  java -jar rc-web\target\rc-web-1.0.0.jar
  ```

#### 5. 本地双客户端一键联调（Windows）

自动启动本地服务端，并同时打开两个隔离数据目录的桌面客户端实例（连接到 `127.0.0.1`）：

- **双击运行**：直接双击 `scripts\run-local-demo.bat`（默认使用 Rust 服务端）。
- **命令行运行**（执行目录：**项目根目录 `remote-control/`**）：
  ```bat
  cd /d D:\path\to\remote-control
  scripts\run-local-demo.bat
  REM 若需改用 Java 服务端（需先在 server-java/ 执行过 mvn -B package）:
  scripts\run-local-demo.bat -ServerType java
  ```

---

### 方式 C：在 Linux 服务器部署服务端

从 GitHub Releases 或本地 `dist/linux/` 获取对应 `.tar.gz` 上传到 Linux 服务器后执行：

#### 1. 部署 Rust 版（推荐，零依赖单文件）

```bash
# 执行目录: 你上传压缩包的目录（例如 /opt）
tar -xzf rc-server-rust-linux-amd64.tar.gz

# 进入解压后的服务端目录执行启动
cd rc-server-rust-linux-amd64
chmod +x rc-server-rust start.sh stop.sh
./start.sh

# 查看日志与首次自动生成的 admin 初始密码
cat logs/rc-server-rust.log

# 停止服务
./stop.sh
```

> **注册为 systemd 开机自启（可选）**：将目录放到 `/opt/rc-server-rust`，编辑 `rc-server-rust.service` 修改 `RC_RELAY_SECRET` 后执行：
> ```bash
> sudo cp /opt/rc-server-rust/rc-server-rust.service /etc/systemd/system/
> sudo systemctl daemon-reload && sudo systemctl enable --now rc-server-rust
> ```

#### 2. 部署 Java 版（需 JRE 21+）

```bash
# 执行目录: 你上传压缩包的目录（例如 /opt）
tar -xzf rc-server-java-linux.tar.gz

# 进入解压后的服务端目录执行启动
cd rc-server-java-linux
chmod +x start.sh stop.sh
./start.sh

# 查看日志与首次自动生成的 admin 初始密码
cat logs/stdout.log

# 停止服务
./stop.sh
```

#### 服务端环境变量配置

| 环境变量 | 默认值 | 说明 |
| :--- | :--- | :--- |
| `RC_BIND_HOST` | `0.0.0.0` | 监听地址（Java 版默认留空即全网卡监听） |
| `RC_HTTP_PORT` | `21115` | HTTP 认证接口与 Web 管理后台端口 |
| `RC_SIGNAL_PORT` | `21116` | TCP 信令与 UDP NAT 探测端口 |
| `RC_RELAY_PORT` | `21117` | TCP 中继转发端口 |
| `RC_DATA_DIR` | `./data` | 账号、设备与密钥持久化目录（`store.json`） |
| `RC_ADMIN_PASSWORD` | 自动随机生成 | 首次初始化 `admin` 账号密码（建议首次登录后在后台修改） |
| `RC_AUTH_SECRET` | 自动随机生成 | 登录 Access Token 的 HMAC 签名密钥 |
| `RC_RELAY_SECRET` | 自动随机生成 | 单次中继令牌的 HMAC 签名密钥 |

> **防火墙与安全建议**：
> 1. 云服务器安全组需放行 **`TCP 21115`**（登录认证）、**`TCP 21116`**、**`UDP 21116`** 与 **`TCP 21117`**。
> 2. 公网部署强烈建议在 `21115` 前挂 Nginx / Caddy 反向代理启用 **HTTPS**，并及时修改首次自动生成的 `admin` 密码。
> 3. 切勿将包含运行期密码和密钥的 `data/store.json` 暴露或提交至公共仓库。

---

## 网页版客户端（PWA / WebSocket 免签名永久可用）

Rust 与 Java 双服务端均内置了网页版主控端（源码位于 [`client-web/`](./client-web/)），通过现有 **`21115`** 端口的 WebSocket 桥接（`/ws/signal`、`/ws/relay`）与 Windows 被控端建立 **X25519 + ChaCha20-Poly1305 端到端加密**会话，**无需额外开放防火墙端口**，也不依赖 Apple ID 自签名：

- **访问入口**：浏览器直接打开 `http://<server-ip>:21115/` 或 `/web`（配域名反代 HTTPS 时为 `https://<domain>/`）
- **iPhone 永久免签名用法**：在 iOS Safari 打开 `http://<server-ip>:21115/` → 点击底部「分享」→「**添加到主屏幕**」，即可像原生 App 一样全屏运行、永不掉签。
- **已齐平功能**：账号登录与同账号设备管理、Tile-JPEG 硬件加速画布渲染、触控板/直触/双指缩放、飞梭滚轮、方案 A 分组毛玻璃自定义快捷键与多步宏、系统键盘直输、多屏切换、画质/帧率切换、剪贴板互通、双向文件传输、IMA-ADPCM 远程音频回传。
- **可选 Nginx HTTPS / WSS 反代示例**（启用 HTTPS 后 iOS 剪贴板一键读取更顺畅）：
  ```nginx
  location / {
      proxy_pass http://127.0.0.1:21115;
      proxy_http_version 1.1;
      proxy_set_header Upgrade $http_upgrade;
      proxy_set_header Connection "upgrade";
      proxy_set_header Host $host;
      proxy_read_timeout 3600s;
  }
  ```

---

## Web 管理后台与 HTTP / WebSocket 接口

启动服务端后，在浏览器打开 `http://<server-ip>:21115/admin` 即可登录管理后台，进行用户管理、设备绑定/备注/禁用与强制下线。常用接口如下（除登录与静态页外均需请求头 `Authorization: Bearer <accessToken>` 或 `?token=<accessToken>`）：

| 方法 | 路径 | 权限 | 说明 |
| :--- | :--- | :--- | :--- |
| `GET` | `/web` | 公开 | 内置网页版远程控制客户端（PWA，支持 iOS 添加到主屏幕） |
| `WS` | `/ws/signal` | 已登录 | WebSocket 信令桥接通道（透传至本机 `21116`） |
| `WS` | `/ws/relay` | 已登录 | WebSocket 加密中继桥接通道（透传至本机 `21117`） |
| `GET` | `/admin` | 公开 | 内置单页 Web 管理后台 |
| `POST` | `/api/auth/login` | 公开 | 账号密码登录，返回 Token 及服务端下发的信令/中继端口 |
| `GET` | `/api/auth/me` | 已登录 | 获取当前登录账号信息 |
| `POST` | `/api/auth/refresh` | 已登录 | 刷新访问令牌 |
| `POST` | `/api/auth/change-password` | 已登录 | 修改当前用户密码 |
| `GET` | `/api/user/devices` | 已登录 | 查询当前账号名下设备及在线状态 |
| `PATCH` / `DELETE` | `/api/user/devices/{id}` | 已登录 | 修改本账号设备备注 / 解绑设备 |
| `GET` | `/api/server/status` | 管理员 | 查询服务端实现类型、端口、在线设备数、活跃中继数与运行时长 |
| `GET` / `POST` / `PUT` / `DELETE` | `/api/admin/users` | 管理员 | 账号增删改查与启停控制 |
| `GET` / `PUT` / `DELETE` | `/api/admin/devices` | 管理员 | 全量设备审计、归属调整与启停 |
| `POST` | `/api/server/kick` | 管理员 | 按 9 位识别码强制踢下线 |

---

## 本地测试与代码检查

> 请务必切换到对应的子目录执行各自模块的校验命令：

- **Rust Workspace（`rc-core` / `rc-mobile-ffi` / `client-rust`）** — 执行目录：**项目根目录 `remote-control/`**：
  ```powershell
  cd D:\path\to\remote-control
  cargo check --workspace --all-targets
  cargo test --workspace
  ```
- **Rust 服务端（`server-rust`，独立包）** — 执行目录：**`remote-control/server-rust/`**：
  ```powershell
  cd D:\path\to\remote-control\server-rust
  cargo check --all-targets
  cargo test
  ```
- **Flutter 移动端（`client-mobile`）** — 执行目录：**`remote-control/client-mobile/`**：
  ```powershell
  cd D:\path\to\remote-control\client-mobile
  flutter pub get
  flutter analyze --no-fatal-infos
  flutter test
  ```
- **Java 服务端（`server-java`，含 PMD 7 静态检查）** — 执行目录：**`remote-control/server-java/`**：
  ```bash
  cd /path/to/remote-control/server-java
  mvn -B package verify
  ```

---

## 开源协议

- 本项目基于 [MIT License](./LICENSE) 开源，使用前请遵守顶部免责声明与所在地区法律法规。
