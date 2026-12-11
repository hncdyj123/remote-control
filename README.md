# RemoteControl — P2P 直连 + 中继回退远程控制套件

一套支持 **UDP P2P 打洞直连优先、失败自动回退 TCP 中继转发** 的跨平台远程控制软件系统：

- **客户端（控制端 + 被控端二合一）**：基于 **Rust** 原生开发，优先深度兼容 **Windows 10 / Windows 11**，单文件独立运行、低内存占用、支持端到端加密（E2EE）。
- **信令与中继服务器（双语言等价实现，协议 100% 互通）**：
  - **Java 版服务端 (`server-java/`)**：基于 **JDK 21 + Spring Boot 3 + Netty 4** 构建，严格遵循团队 `java-dev-standards` 开发规约与 PMD 静态检查，提供管理与健康检查 HTTP 接口。
  - **Rust 版服务端 (`server-rust/`)**：基于 **Rust + Tokio** 异步运行时构建，支持编译为 **零依赖 Linux 静态二进制 (`x86_64-unknown-linux-musl`)**，可直接部署至任意 Linux 发行版而无需安装任何 SDK/运行时。

---

## 一、核心特性

1. **P2P 打洞优先 + 自动回退中继**
   - 客户端注册时自动通过服务端 UDP 探测端口识别公网映射地址（类似 STUN），同时上报局域网候选地址。
   - 发起远控时优先并发探测 **局域网直连 > 公网 UDP P2P 打洞**；若在超时窗口（默认 `2.8s`）内打洞失败或处于对称型 NAT / UDP 阻断环境，**无缝回退至服务端 TCP 中继通道**。
   - 全程采用 **X25519 密钥协商 + ChaCha20-Poly1305 端到端加密**，中继服务器仅转发密文数据帧，无法窥探屏幕画面或键鼠输入。
2. **三重安全识别与无人值守**
   - **本机识别码**：9 位唯一数字识别码（格式 `XXX XXX XXX`）。
   - **单次验证码（短期验证码）**：6 位**数字 + 字母**混合动态码（自动剔除 `B/I/L/O/S/Z` 等易与数字混淆的字母），支持手动刷新；**使用单次验证码建立的远控会话在断开后自动刷新失效**，杜绝二次复用。
   - **长期验证码（无人值守密码）**：支持 **6~32 位字母 + 数字 + 特殊符号组合**（本地 SHA-256 哈希存储，区分大小写），满足个人多设备无人值守直连。
3. **被控端本地键鼠优先（防抢占保护）**
   - 被控端通过 Windows 底层低级输入钩子（`WH_MOUSE_LL` / `WH_KEYBOARD_LL`）与注入标记（`LLMHF_INJECTED` / `dwExtraInfo`）精准区分**本地物理键鼠操作**与**远控注入指令**。
   - 当被控端用户移动物理鼠标或敲击键盘时，自动进入本地优先保护期（默认 `1.5s`，可配置），期间自动屏蔽控制端发来的键鼠操作并向控制端实时提示“被控端正在使用键鼠”。
4. **开机自启动（Windows 10+）**
   - 二合一客户端支持一键开启/关闭 Windows 登录自启动（`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`），支持静默后台待命。
5. **双向控制记录审计**
   - 本地持久化记录 **主控记录（我控制的设备）** 与 **被控记录（连接本机的伙伴）**，完整记录时间、伙伴识别码、设备名称、传输模式（`P2P 直连` / `中继转发`）、验证方式（`单次验证码` / `长期验证码` / `鉴权拦截`）与会话时长。
6. **清爽经典三栏交互界面**
   - 借鉴经典远控布局并去除冗余广告，提供 **远程协助**、**设备列表（含本机无人值守配置与伙伴设备簿）**、**控制记录**、**网络与中继设置** 四大工作区及独立远控视窗。

---

## 二、系统架构与目录结构

```mermaid
flowchart LR
    C1["Rust 二合一客户端 (控制端)\nWindows 10+"] -- "1. TCP 信令 (21116) / UDP 探测 (21116)" --> S["信令 + 中继服务器\nJava (Netty) 或 Rust (Tokio)"]
    C2["Rust 二合一客户端 (被控端)\nWindows 10+"] -- "1. TCP 注册心跳 / UDP 探测" --> S
    C1 <-- "2. 优先: UDP P2P 打洞直连 (E2EE)" --> C2
    C1 -. "3. 失败回退: TCP 中继透传 (21117, E2EE)" .-> S
    S -. "3. 失败回退: TCP 中继透传 (21117, E2EE)" .-> C2
```

```text
remote-control/
├── Cargo.toml                    # Rust Workspace（rc-core / rc-mobile-ffi / client-rust）
├── README.md                     # 项目架构、协议与构建部署文档
├── AGENTS.md / CLAUDE.md         # 团队 Java 开发规范入口
├── .agents/ / .claude/           # java-dev-standards 规范与自动检查脚本
├── .github/workflows/
│   └── build-mobile.yml          # GitHub Actions 双端打包（Android APK + iOS 无签名 IPA）
├── crates/
│   ├── rc-core/                  # 跨平台核心库（协议、E2EE、P2P/中继引擎、文件传输、平台抽象）
│   └── rc-mobile-ffi/            # 移动端 C-ABI FFI 桥接库（Android .so / iOS .a）
├── client-rust/                  # Rust 控制端+被控端二合一桌面客户端 (Windows 10+)
├── client-mobile/                # Flutter 移动端主控客户端 (Android & iOS，手机控电脑)
├── server-rust/                  # Rust 版信令与中继服务器 (Tokio, 支持 Linux musl 静态编译)
├── server-java/                  # Java 版信令与中继服务器 (JDK 21 + Spring Boot 3 + Netty 4)
│   ├── pmd-ruleset.xml           # 团队 PMD 7 静态代码检查规则集
│   ├── rc-common/                # 公共响应封装、异常、常量、枚举、DTO/VO/Param
│   ├── rc-service/               # 设备注册表、会话鉴权协调、中继令牌与统计服务
│   └── rc-web/                   # Netty 信令/UDP探测/TCP中继服务与 HTTP 管理接口
├── scripts/                      # Windows / Android / iOS / Linux 一键构建与打包脚本
└── dist/
    ├── linux/                    # 在 Windows 下预编译生成的 Linux 信令与中继服务器部署包
    │   ├── rc-server-rust-linux-amd64/   # 零依赖 Linux 静态二进制 + 启动脚本/systemd 配置
    │   └── rc-server-java-linux/         # 可执行 JAR + Linux 启停脚本/systemd 配置
    ├── windows/                  # Windows 客户端安装包与便携版
    └── mobile/                   # Android APK 与 iOS 无签名 IPA 输出目录
```

---

## 三、统一跨语言通信协议

Java 版服务端与 Rust 版服务端实现完全一致的网络协议，客户端可随时切换任意服务端：

| 端口 | 协议 | 用途 | 帧格式 |
| :--- | :--- | :--- | :--- |
| `21116` | TCP | **信令通道**：设备注册、心跳、在线状态查询、会话鉴权、候选地址交换、中继令牌签发 | `4 字节大端长度 + UTF-8 JSON` |
| `21116` | UDP | **NAT 探测通道**：客户端复用 P2P UDP Socket 发送探测包，服务端返回公网反射 `IP:Port` | `UTF-8 JSON` 数据报 |
| `21117` | TCP | **中继转发通道**：P2P 超时回退时校验 HMAC `relayToken`，配对双向 `Channel` 零拷贝透传密文帧 | `4 字节大端长度 + 二进制密文载荷` |
| `21115` | HTTP | **管理与健康检查（Java 版默认开启 / Rust 版可选，当前无鉴权，建议仅限内网访问）**：查看在线设备数、活跃中继会话与服务健康状态 | `JSON (AjaxResult)` |

---

## 四、构建与运行指南

### 1. 编译与打包客户端（Windows 10+）

**方式 A：仅编译单文件绿色版**

```powershell
cargo build --release -p rc-client
# 产物路径: target\release\rc-client.exe
```

**移动端打包（Android APK / iOS 无签名 IPA，无需付费开发者账号）**

详见 [`client-mobile/README.md`](./client-mobile/README.md)：
- Android 本地打包：`powershell -ExecutionPolicy Bypass -File .\scripts\build-android-apk.ps1`
- Android + iOS 云端打包：推送至 GitHub 后在 Actions 运行 `Build Mobile Apps`，下载 `RemoteControl-Android-APK` 与 `RemoteControl-iOS-Unsigned-IPA`（iOS 使用 Sideloadly / SideStore 搭配免费 Apple ID 自签安装）。

**方式 B：一键打包 Windows `.exe` 安装包 + `.msi` 安装包 + 便携版**

> 依赖工具（首次安装一次即可）：
> - Inno Setup 6（生成 `.exe` 安装包）：`winget install --id JRSoftware.InnoSetup --exact`
> - WiX Toolset v3（生成 `.msi` 安装包）：`winget install --id WiXToolset.WiXToolset --exact`

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build-windows-installers.ps1
# 也可按需只打某一种格式: -Format exe | msi | portable | all
```

构建产物位于 `dist/windows/`：
- `dist/windows/RemoteControl-Setup-<version>-x64.exe`（Inno Setup 图形化安装程序，支持桌面快捷方式与开机自启选项）
- `dist/windows/RemoteControl-<version>-x64.msi`（WiX 标准 Windows Installer 安装包，适合静默部署与企业分发）
- `dist/windows/rc-client-<version>-x64-portable.exe`（免安装单文件绿色版）

### 2. 在 Windows 上构建 Linux 信令与中继服务器发行包

执行一键打包脚本即可同时生成 **Rust 零依赖 Linux 静态版** 与 **Java Linux 发行包**：

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build-linux-servers.ps1
```

构建产物位于 `dist/linux/`：

- **Rust 版（无需任何 SDK / 运行时，直接上传 Linux 运行）**：
  - `dist/linux/rc-server-rust-linux-amd64/rc-server-rust`（`x86_64-unknown-linux-musl` 纯静态 ELF 可执行文件）
  - `dist/linux/rc-server-rust-linux-amd64/start.sh` & `rc-server-rust.service`
  - `dist/linux/rc-server-rust-linux-amd64.tar.gz`
- **Java 版（需 Linux 安装 JRE 21+）**：
  - `dist/linux/rc-server-java-linux/rc-web-1.0.0.jar`
  - `dist/linux/rc-server-java-linux/start.sh` & `rc-server-java.service`
  - `dist/linux/rc-server-java-linux.tar.gz`

### 3. Linux 服务器部署命令

**部署 Rust 版（推荐低配服务器，零依赖）：**
```bash
tar -xzf rc-server-rust-linux-amd64.tar.gz
cd rc-server-rust-linux-amd64
chmod +x rc-server-rust start.sh
./start.sh
```

**部署 Java 版（推荐需要集成后台管理 API 的环境，需 Java 21）：**
```bash
tar -xzf rc-server-java-linux.tar.gz
cd rc-server-java-linux
chmod +x start.sh
./start.sh
```
> 请确保云服务器安全组/防火墙放行 **`TCP 21116`**（信令）、**`UDP 21116`**（NAT 探测）和 **`TCP 21117`**（中继转发）；**`TCP 21115`** 为管理 HTTP 端口，当前无鉴权，建议仅限本机或内网访问，不要直接对公网放行。

### 4. HTTP 管理与监控接口调用（默认端口 `21115`）

Rust 版与 Java 版服务端均在 `21115` 端口（可通过环境变量 `RC_HTTP_PORT` 自定义）提供统一的 JSON 接口（`AjaxResult` 风格）：

| 方法 | 路径 | 适用服务端 | 说明 |
| :--- | :--- | :--- | :--- |
| `GET` | `/api/server/status` | Rust / Java | 查询服务端实现类型、端口、在线设备数、活跃中继数、运行时长 |
| `GET` | `/api/server/devices` | Rust / Java | 查询当前所有在线设备列表（识别码、设备名、系统、公网 TCP/UDP 地址） |
| `POST` | `/api/server/kick` | 仅 Java 版 | 按识别码强制指定设备断开下线 |
| `GET` | `/swagger-ui.html` | 仅 Java 版 | Swagger / OpenAPI 在线接口文档页面 |

**调用示例（在 Linux 服务器本机或内网执行）：**

```bash
# 1. 查询服务端运行状态与健康检查
curl -s http://127.0.0.1:21115/api/server/status

# 返回示例:
# {"code":200,"msg":"操作成功","data":{"serverImpl":"rust","signalPort":21116,"relayPort":21117,"onlineDeviceCount":2,"activeRelayCount":1,"uptimeSeconds":3600}}

# 2. 查询当前所有在线设备
curl -s http://127.0.0.1:21115/api/server/devices

# 3. 强制指定识别码设备下线（仅 Java 版服务端支持）
curl -s -X POST http://127.0.0.1:21115/api/server/kick \
  -H "Content-Type: application/json" \
  -d '{"deviceId":"123456789"}'
```

> 若通过环境变量修改了端口（例如 `export RC_HTTP_PORT=28080`），将上述命令中的 `21115` 替换为对应端口即可；在 Windows PowerShell 中可使用 `Invoke-RestMethod http://127.0.0.1:21115/api/server/status` 调用。

---

## 五、开发规范说明

- Java 服务端代码严格遵循仓库内置的 `java-dev-standards` 团队规范（详见 [`AGENTS.md`](./AGENTS.md) 与 [`.agents/skills/java-dev-standards/SKILL.md`](./.agents/skills/java-dev-standards/SKILL.md)）。
- 修改 Java 代码后需执行规范自查脚本：
  ```bash
  bash .agents/skills/java-dev-standards/scripts/check.sh --changed
  ```
