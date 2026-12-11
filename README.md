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
- **被控端本地键鼠优先**：基于 `WH_MOUSE_LL` / `WH_KEYBOARD_LL` 与注入标记精准区分本地物理键鼠与远控输入；本机用户操作时自动进入保护窗口（默认 `1.5s`）并提示主控端。
- **双栏可靠文件传输与剪贴板同步**：支持本地/远端文件浏览、断点续传、SHA-256 校验，以及跨机文本与小文件剪贴板双向同步。
- **自适应画质与脏矩形分块传输**：支持 `720P / 1080P / 2K / 4K / 8K` 画质预设、P2P 高帧率调节、开机静默自启、系统托盘与双向控制历史审计。

### 4. 移动端专属交互（Android & iOS，手机控电脑）
- **触控板模式 / 直触模式一键切换**：默认提供虚拟指针与平滑相对移动，支持单击、双击、长按/双指轻点右键、双指上下滑滚轮、双指捏合缩放平移以及一键左键拖拽锁。
- **悬浮快捷键栏与输入法直传**：内置 `Ctrl` / `Alt` / `Shift` / `Win` 粘滞修饰键、方向键、常用 PC 组合键（`Ctrl+C/V/X/Z/A`、`Win+D`、`Alt+Tab`、`Alt+F4`、`F5`、`Ctrl+Alt+Del`）、系统输入法中文/英文直传以及文本剪贴板双向同步。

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
│   └── build-mobile.yml          # GitHub Actions 双端打包（Android APK + iOS 无签名 IPA）
├── crates/
│   ├── rc-core/                  # 跨平台核心库（协议、E2EE、P2P/中继引擎、文件传输、平台抽象）
│   └── rc-mobile-ffi/            # 移动端 C-ABI FFI 桥接库（Android .so / iOS .a）
├── client-rust/                  # Windows 桌面客户端（控制端 + 被控端二合一 + 安装包脚本）
├── client-mobile/                # Flutter 移动端客户端（Android & iOS，手机控电脑）
├── server-rust/                  # Rust 版信令、中继与认证服务端（支持 Linux musl 静态编译）
├── server-java/                  # Java 版信令、中继与认证服务端（JDK 21 + Spring Boot 3 + Netty 4）
│   ├── pmd-ruleset.xml           # PMD 7 静态代码检查规则集
│   ├── rc-common/                # 公共封装、常量、枚举、DTO/VO/Param 与签名工具
│   ├── rc-service/               # 账号与设备持久化、设备注册表、中继会话服务
│   └── rc-web/                   # Netty 信令/UDP/中继网关、HTTP API 与内置 Web 后台
├── scripts/                      # Windows / Android / iOS / Linux 一键构建与演示脚本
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

## 快速构建与部署

### 1. 构建 Windows 桌面客户端（Windows 10/11）

**仅编译单文件便携版：**

```powershell
cargo build --release -p rc-client
# 输出: target\release\rc-client.exe
```

**一键打包 `.exe` 安装包 + `.msi` 安装包 + 便携版：**

> 首次打包需安装 [Inno Setup 6](https://jrsoftware.org/isinfo.php)（`winget install --id JRSoftware.InnoSetup --exact`）与 [WiX Toolset v3](https://wixtoolset.org/)（`winget install --id WiXToolset.WiXToolset --exact`）。如安装于自定义目录，可通过环境变量 `INNO_SETUP_DIR` / `WIX` 指定路径。

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build-windows-installers.ps1
# 可按需指定格式: -Format exe | msi | portable | all
```

产物位于 `dist/windows/`：`RemoteControl-Setup-<ver>-x64.exe`、`RemoteControl-<ver>-x64.msi`、`rc-client-<ver>-x64-portable.exe`。

### 2. 构建移动端（Android APK & iOS 无签名 IPA）

详见 [`client-mobile/README.md`](./client-mobile/README.md)。无需付费开发者账号即可打包自用：

- **Android 本地构建（Windows）**：安装 Flutter SDK、Android SDK/NDK 与 `cargo install cargo-ndk` 后运行：
  ```powershell
  powershell -ExecutionPolicy Bypass -File .\scripts\build-android-apk.ps1
  # 输出: dist\mobile\RemoteControl-app-arm64-v8a-release.apk
  ```
- **Android & iOS 云端构建（GitHub Actions）**：在仓库 `Actions -> Build Mobile Apps (Android APK & iOS Unsigned IPA) -> Run workflow` 手动触发，或推送 `v*` 标签自动触发，即可分别下载 `RemoteControl-Android-APK` 与 `RemoteControl-iOS-Unsigned-IPA`（iOS 可用 Sideloadly / SideStore 搭配免费 Apple ID 自签安装，或旧系统通过 TrollStore 免签安装）。

### 3. 构建并部署 Linux 服务端

**在 Windows 上一键打包 Linux 服务端发行包（Rust 静态版 + Java 版）：**

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build-linux-servers.ps1
```

**在 Linux 服务器部署 Rust 版（推荐，零依赖单文件）：**

```bash
tar -xzf rc-server-rust-linux-amd64.tar.gz
cd rc-server-rust-linux-amd64
chmod +x rc-server-rust start.sh stop.sh
./start.sh
# 首次启动会在 logs/rc-server-rust.log 打印自动生成的 admin 初始密码
```

**在 Linux 服务器部署 Java 版（需 JRE 21+）：**

```bash
tar -xzf rc-server-java-linux.tar.gz
cd rc-server-java-linux
chmod +x start.sh stop.sh
./start.sh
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

### 4. Web 管理后台与 HTTP 接口

启动服务端后，在浏览器打开 `http://<server-ip>:21115/admin` 即可登录管理后台，进行用户管理、设备绑定/备注/禁用与强制下线。常用接口如下（除登录外均需请求头 `Authorization: Bearer <accessToken>`）：

| 方法 | 路径 | 权限 | 说明 |
| :--- | :--- | :--- | :--- |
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

### 5. 本地双客户端快速联调（Windows）

```powershell
# 启动本地服务端并同时打开两个隔离数据目录的桌面客户端实例
powershell -ExecutionPolicy Bypass -File .\scripts\run-local-demo.ps1 -ServerType rust
```

---

## 本地测试与开发规范

- **Rust Workspace 单元测试**：
  ```powershell
  cargo test --workspace
  ```
- **Flutter 移动端分析与单测**：
  ```powershell
  cd client-mobile
  dart analyze
  flutter test
  ```
- **Java 服务端构建与静态检查**：
  ```bash
  cd server-java
  mvn -B package verify
  ```

---

## 开源协议

- 本项目基于 [MIT License](./LICENSE) 开源，使用前请遵守顶部免责声明与所在地区法律法规。
