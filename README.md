# Kashton

Kashton 是一款适用于 **macOS 和 Windows** 的桌面代理客户端，内置 Mihomo。你可以按策略组切换节点、比较延迟，也可以直接从菜单栏或系统托盘切换代理模式。

![Kashton 浅色界面，展示策略组、节点延迟、实时流量和代理开关](docs/images/kashton-light.png)

*浅色模式下的分组视图（演示数据）。展开 Video 组即可比较节点延迟，左侧能同时查看实时流量和代理状态。*

## 使用桌面端

### 下载与安装

从 [GitHub Releases 下载最新版](https://github.com/Cieeiee/kashton/releases/latest)，按设备选择安装包。

| 系统 | 处理器 | 安装包后缀 |
| --- | --- | --- |
| macOS | Apple Silicon（M 系列） | `macOS-arm64.dmg` |
| macOS | Intel | `macOS-x64.dmg` |
| Windows | Intel 或 AMD 64 位 | `Windows-x64.exe` |
| Windows | ARM64 | `Windows-arm64.exe` |

**macOS** 用户打开磁盘映像，将 Kashton 拖入「应用程序」后启动。**Windows** 用户运行安装程序，按提示完成安装。

### 首次使用

1. **添加订阅**　打开「Subscriptions → Add subscription」，填写名称，粘贴可信的订阅链接并点击「Add」。节点、策略组和规则会一起导入。已有多个订阅时，点击「Use」切换。
2. **选择节点**　在「Proxies → All nodes」点击「Test all」测速，再点击「Latency」按延迟排序。点击节点名称即可切换。订阅包含策略组时，还可以在「Groups」中单独测速和选点。
3. **选择模式**　日常使用可选「Rule」按规则分流。要让 Kashton 接管的连接都使用同一策略，选择「Global」。要让连接直接访问目标，选择「Direct」。
4. **开启代理**　打开侧栏的「System proxy」，让使用系统代理的应用通过 Kashton 连接。需要接管忽略系统代理的应用时，可开启「TUN mode」并按系统提示授权。

在「Connections」可以查看每条连接使用的节点，也可以断开连接。遇到问题时，打开「Logs」查看最近的记录。

## 应用更新

Kashton 支持内置更新。

## 设置

在侧栏「Settings」中编辑，点击「Save settings」生效。内核运行时会立即应用并核对配置，停止时会保存供下次启动使用。点击「Reset defaults」后仍需保存，点击「Discard」可回到上次保存的值。

| 设置 | 默认值 | 说明 |
| --- | --- | --- |
| 混合端口 | `7890` | HTTP 和 SOCKS5 共用，范围 1 至 65535。本应用管理的系统代理会跟随此端口。 |
| HTTP 端口 | `0` | 独立的 HTTP 代理端口，0 表示关闭。 |
| SOCKS5 端口 | `0` | 独立的 SOCKS5 代理端口，0 表示关闭。 |
| IPv6 | 开启 | 允许内核解析和使用 IPv6 地址。本机代理仍只对本机开放。 |
| 日志级别 | 信息 | 支持调试、信息、警告、错误和静默。只影响新产生的内核日志，客户端记录独立保留。 |

启用的端口不能重复。混合端口和 SOCKS5 端口同时检查 TCP 和 UDP 占用，HTTP 端口只检查 TCP。若启动时端口被占用，可在停机状态下更换端口，保存后点击电源按钮启动。手动指定代理的应用需要自行更新端口。

桌面端将设置与订阅一起保存在 `subscriptions.json` 中，旧版数据首次加载时使用默认设置。浏览器预览单独将这五项偏好保存在浏览器本地存储中，不启动监听，也不修改系统代理。

## 节点测速和健康检查

- 在「Proxies → All nodes」点击节点右侧的仪表图标进行单节点测速，或点击「Test all」检查当前订阅。搜索后，批量操作仅检查匹配的节点。测速不会改变所选节点、代理模式或系统代理。
- 低于 150 ms 的延迟显示为绿色，达到 150 ms 后显示为黄色。「Timeout」「Unavailable」和「Check failed」显示为红色。
- 在「Proxies → Groups」展开分组，点击名称切换节点，点击右侧的延迟值或「—」重新测速。收起所有组时，「Test all」测试全部分组。展开一组后，「Test group」只测该组。搜索时，「Test matches」测试所有组中的匹配项。
- 分组测速会展开嵌套组、合并同名节点，并跳过 DIRECT、REJECT 等内置策略。测速结果与「All nodes」共享。
- 桌面端通过各节点请求 `https://www.gstatic.com/generate_204`，测量 HTTP 请求延迟，单次超时为 5 秒。最多同时检查 6 个节点。「Stop tests」会取消排队任务，忽略尚未返回的结果，已发出的请求可能仍会完成。
- 「Auto check」默认关闭。开启后立即检查当前订阅的全部节点，之后每 5 分钟检查一次，忽略搜索条件。内核忙碌或正在测速时跳过该轮。停止内核或退出应用后关闭自动检查。浏览器预览仅模拟测速。
- 点击「Latency」可在升序、降序和订阅原始顺序之间切换。测速中保持行顺序，结束后重新排序。延迟相同的节点按订阅顺序排列，未测、超时和失败的节点在升序和降序中都排在最后。横线表示尚未测速。若大量节点同时失败，也请检查测试地址的可达性。

## 订阅和本地数据

### 使用订阅策略组和规则

没有订阅时默认直连。订阅不含规则时，内置规则让 `localhost`、`127.0.0.0/8` 和 `192.168.0.0/16` 直连，其余请求使用所选节点。更新订阅后，端口、局域网访问、控制接口、DNS、日志级别、代理模式和 TUN 仍由本地设置控制。

- 「Subscriptions」显示每个订阅的节点、策略组及规则数量。只有当前订阅的分组和规则会生效，切换订阅时会一起切换。新添订阅时，如已有当前订阅，请点击「Use」激活。
- 在「Proxies → Groups」搜索组名或成员。展开手动组可选择节点、其他组或订阅指定的直连等策略。每个订阅分别保存选择，更新后仅恢复仍存在的组和成员。
- 订阅中的首个组作为主策略组，供全局模式及快捷节点选择使用。在「All nodes」或托盘的「All Nodes」中选择节点时，客户端会沿主组中的手动分组找到该节点。若没有可用的手动路径，请直接管理相应策略组。没有策略组时仍可通过默认 PROXY 组选择节点。
- 「Rules」按订阅顺序显示内核实际加载的规则，支持按策略筛选、全文搜索及每页 100 条的分页。订阅规则替换内置规则。若另行配置了本地直连域名规则集，会优先匹配该规则集。全局和直连模式会跳过规则。
- 支持 Clash YAML 的 `select`、`url-test`、`fallback` 和 `load-balance` 策略组。自动组使用客户端测速地址，最小间隔 60 秒。GEOIP 等规则首次加载时可能需要 Mihomo 联网下载对应地理数据库。

### 独立使用 GFWList

在「Rules → GFWList」打开开关即可启用。默认关闭。首次启用会下载并解析 [GFWList](https://github.com/gfwlist/gfwlist)，成功后显示域名数量、生效策略组和更新时间。仅「Rule」模式使用这些规则。

- 点击「Configure」可选择策略组、更新周期或可信的 HTTPS 镜像。「Primary」跟随当前订阅的主组。指定的组在新订阅中不存在时，Kashton 暂时使用主组，原组恢复后自动切回。
- 内核运行时默认每 6 小时更新一次，也可选 1、12、24 或 72 小时。最小化到托盘仍会更新，也可以点击「Update now」。更新失败时保留原有配置和缓存，到期更新失败后 15 分钟再试。
- 自定义直连域名和排在前面的订阅规则优先。GFWList 插入到首条 `GEOIP,CN,DIRECT`、`MATCH` 或 `FINAL` 之前，没有这些规则时追加到末尾。订阅原有顺序保持不变。`@@` 域名例外跳过 GFWList，继续匹配后续规则。
- 支持 Base64 和明文 AutoProxy。仅包含主机名的 HTTP 或 HTTPS 条目按精确域名处理，域名后缀覆盖其子域名。路径、正则和无法转换的通配符会跳过，可在「Configure」查看统计。
- 如果旧版「Direct domain rule set」里填了可识别的 GFWList 官方或 jsDelivr 地址，Kashton 会将它预填为规则源，停止按直连列表加载，待启用成功后再清空旧字段。其他直连规则集保持不变。

### 外部节点、规则集与子规则

- 支持仅含 `proxy-providers` 的订阅，也可与 `proxies` 混用。策略组可以用 `use`、`include-all` 或 `include-all-providers` 引用集合。客户端从 Mihomo 读取过滤和改名后的成员。在「Proxies → All nodes」按集合筛选和测速。全部节点按名称去重，同名节点使用首个集合测速，建议通过 `override.additional-prefix` 区分。
- `RULE-SET` 可引用 `rule-providers` 中的 `domain`、`ipcidr` 和 `classical` 集合。支持 YAML、文本及适用于 domain 和 ipcidr 的 MRS 文件。在「Rules」展开「Subscription rule sets」可查看实际加载的规则数量。
- `SUB-RULE` 按原顺序执行 `sub-rules`，支持嵌套。通过「Rules」顶部的下拉框查看和搜索各子规则组。在主规则表开关入口，不会把子规则序号当作主规则序号。
- 点击「Subscriptions」中的单项更新、「Update all」或「Rules → Update subscription」会重新读取主订阅及其全部引用，即使主文件没有变化。资源随订阅一起更新，忽略各集合独立的定时刷新间隔。新配置应用并保存后才清理旧缓存。失败时尝试恢复上一份配置，无法恢复时停止内核。
- 集合支持 `type: http` 和 `type: inline`。外部地址支持 HTTP(S) 绝对地址或相对订阅地址。跨来源请求会过滤本机和内网目标。订阅不能指定本机文件作为来源，远端指定的缓存路径也不会生效。主文件最多 16 MiB，单个外部文件最多 64 MiB。请仅使用可信订阅，外部资源可能改变流量去向。

### 本地缓存

桌面端会保存订阅名称、链接、当前订阅、各订阅手动选择的节点及代理模式。重启后可从缓存加载节点，点击「Update subscription」可重新获取。更换链接或删除订阅后会清理对应的节点文件。内核停止时仍可重命名或删除订阅。如果缓存丢失且订阅失效，可删除失效项后重新启动内核。

数据位于 Tauri 本地应用数据目录的 `runtime` 子目录。macOS 默认位于 `~/Library/Application Support/com.liupeihang.mihomo.desktop/runtime`，Windows 默认位于 `%LOCALAPPDATA%\com.liupeihang.mihomo.desktop\runtime`。**`subscriptions.json` 和 `providers` 中的链接、节点凭据以明文保存在本机**，请勿分享。应用独占数据目录，避免多个实例互相覆盖。配置损坏时会提示错误并保留原文件。

## 系统代理

如果只想让某个应用使用代理，可以在该应用中手动设置 HTTP 或 SOCKS5 代理，默认地址为 `127.0.0.1:7890`。

开关默认关闭，仅管理本应用设置的代理。macOS 使用开启时的主网络服务，设置 HTTP、HTTPS 和 SOCKS，可能需要授权。Windows 使用当前用户的 WinINet 默认连接。开启期间会暂停自动代理配置和自动发现，保留原有绕过列表。更换主网络服务后，如需继续使用请关闭再开启。

开启前会把原设置写入 `system-proxy.json`。关闭开关、停止内核、检测到内核退出或正常退出应用时，会尝试恢复仍由本应用管理的设置。如恢复失败，请检查系统网络权限后重试。强制结束应用后，独立的保护进程会尝试恢复代理。若保护进程也被终止，下次启动会再次检查备份。

## 系统托盘与开机自启动

- macOS 在其他应用全屏时，将鼠标移到屏幕顶部，点击 Kashton 菜单栏图标即可在当前桌面打开菜单。选择「Show Kashton」或点击程序坞图标可恢复主窗口。
- macOS 使用独立的菜单栏进程，主窗口仍保留程序坞图标。菜单进程通过管道接收菜单状态和返回操作，主进程退出或意外中断后会一并退出。正常使用无需授予辅助功能或屏幕录制权限。
- Windows 左键点击托盘图标显示窗口，右键打开菜单。再次启动 Windows 客户端也会唤起已有窗口。
- 通过「Proxy Mode」切换规则、全局或直连。「Select Node」按当前订阅的策略组展开，勾选当前成员，每页最多 24 项。手动组可独立切换，标注「Auto」的组仅供查看。「All Nodes」保留主组快捷选点，启用自动选路时从这里选点会切回手动。没有策略组的订阅直接列出节点。直连模式下选择节点会恢复规则模式。订阅更新后如菜单已失效，请重新打开菜单选择。
- 「System proxy」和「TUN mode」与侧栏共用开关和授权流程。隐藏窗口后内核继续运行。选择「Stop Core」可保留托盘，选择「Quit Kashton」会停止内核并退出。两者都会关闭 TUN 并尝试恢复系统代理。
- 在「Settings → System tray」中可分别关闭「Minimize to tray」和「Close to tray」，两项默认开启。关闭后，最小化会使用系统默认行为，关闭窗口会退出应用。偏好保存到本地应用数据目录下的 `desktop.json`。托盘创建失败时会显示主窗口并保留系统默认行为。
- 「Launch at login」默认关闭，开启后为当前用户注册登录启动项。macOS 使用 LaunchAgent，Windows 使用当前用户的 Run 注册表项。建议安装到固定位置后再开启。登录时应用携带 `--autostart` 参数启动内核并隐藏主窗口，系统代理和 TUN 仍需手动开启。可在托盘菜单或设置页关闭自启动。
- 浏览器演示只在本地存储中保存开关状态，不创建系统托盘或登录项。

## 网络恢复和异常退出保护

- 只关闭 TUN 时，助手会关闭虚拟网卡并退出专用内核，主内核解除本次会话的出站绑定。单独开启的系统代理保持原状。
- 「Settings → Network repair → Repair network」会关闭 TUN、恢复本应用接管前的系统代理、停止主内核并检查孤儿进程。修复会断开现有代理连接，保留订阅、节点选择和偏好设置。完成后按需重新启动内核。
- TUN 开启前在运行目录写入 `tun-recovery.json`，记录原出站绑定、默认出口和计划使用的设备。网卡创建后补记实际设备标识。关闭后检查助手确认、设备释放、IPv4 和 IPv6 路由及默认出口可用性。未能确认时显示待恢复提示，保留记录供重试。恢复不重写物理网卡的网关或 DNS，不清空路由表，也不删除其他 VPN 的网卡。更换 Wi-Fi 后以系统当前的有效出口为准。
- 主程序、内核和授权助手通过控制连接及进程退出保护联动。macOS 使用独立保护进程，Windows 为主内核、临时升级内核和网关创建退出时回收子进程的作业对象。运行期间可见额外的保护进程。正常退出时会一并结束，无需安装系统服务。
- 主程序崩溃后，网络保护进程取得运行目录锁才会尝试恢复。启动和手动修复也会检查旧版遗留进程，核对父进程、可执行文件和完整启动参数。Windows 在找到候选进程后通过系统 PowerShell 查询命令行。无法确认归属时跳过，避免影响其他客户端。
- 如果应用与保护进程同时被强制终止，恢复可能延迟到下次启动。若恢复一直失败，请先确认网络已连接，再查看设置中的错误。不要直接删除备份文件。

## TUN 模式

在 macOS 或 Windows 桌面端启动内核，点击侧栏「TUN mode」，按系统提示授权。也可以在「Settings → TUN」查看授权状态、实际设备名与出站网卡。浏览器预览只模拟开关和保存设置。

- macOS 通过系统管理员授权窗口启动独立助手。设备名留空时自动分配，也可填写未使用的 `utun` 加数字，例如 `utun9`。
- Windows 通过 UAC 启动助手，默认使用 `MihomoDesktop`。如名称已被占用，请指定新名称。系统安全策略可能限制虚拟网卡驱动加载。
- 授权仅用于本次会话。应用不保存管理员密码，不安装常驻服务。关闭开关、停止或重启内核、开始内核升级、正常退出应用都会结束 TUN 会话。下次启动时保持关闭。
- 桌面进程在开启前检测出站网卡，主内核绑定该网卡以避免流量回环。独立助手使用构建时嵌入的 Mihomo，管理虚拟网卡并通过回环 SOCKS5 将 TCP 和 UDP 流量交回主内核。订阅、节点选择和规则继续由主内核管理。维护页升级仅更新主内核，TUN 助手随桌面应用更新。
- 主内核的混合端口、IPv6 和虚拟网卡设置在开启期间锁定。更改这些参数或切换 Wi-Fi、有线网络和其他 VPN 后，请关闭 TUN，确认出站网卡后重新开启。检测到网卡消失或助手断开时，应用会尝试恢复主内核的默认出站设置。

### 网卡参数

| 选项 | 默认值 | 说明 |
| --- | --- | --- |
| 出站网卡 | 自动检测 | 多网卡环境可填写系统接口名，例如 `en0` 或 `Wi-Fi`。 |
| 协议栈 | Mixed | 可选 Mixed、System 或 gVisor。 |
| MTU | 1500 | 支持 1280 至 9000 的整数。 |
| 自动路由 | 开启 | 开启 TUN 后接管系统路由。关闭此选项时需另行配置路由。 |
| 绕过局域网 | 开启 | 自动路由时排除 `10.0.0.0/8`、`172.16.0.0/12`、`192.168.0.0/16` 及启用 IPv6 时的 `fc00::/7`。 |
| 严格路由 | 关闭 | 需要自动路由，可能影响 Windows 虚拟机及多网卡应用。 |
| DNS 劫持 | 关闭 | 手动开启后，将进入 TUN 的 TCP/UDP 53 端口请求交给指定的 IPv4 DNS 服务器，预填 `1.1.1.1`。局域网 DNS 和加密 DNS 可能不会被捕获。 |

网卡设置保存在 `subscriptions.json` 的 `tun` 字段中。保存参数不会立即创建网卡。更多选项说明见 [Mihomo TUN 文档](https://wiki.metacubex.one/en/config/inbound/tun/)。

### 真机验收

在可以临时更改网络的测试设备上分别验证两个平台。先关闭自动路由和 DNS 劫持并保存，测试取消授权后开关保持关闭，再授权并检查虚拟网卡创建和释放。随后开启自动路由，确认未设置应用代理的流量会出现在「Connections」中，切换节点后新连接使用所选出站。最后关闭 TUN 并检查默认路由和 DNS 是否恢复。自动化测试覆盖参数、会话关闭、恢复记录、进程保护、出站绑定和本机双内核转发，不会创建真实网卡。可通过 `cargo test --manifest-path src-tauri/Cargo.toml --test recovery` 单独验证正常退出、异常断开和运行目录互斥。

## 开发环境

Kashton 使用 Tauri 2、Vue 3、TypeScript 和 Vite。浏览器预览使用演示数据，不启动内核，也不会请求订阅链接。

- Node.js 22.12+ 和 npm，推荐使用 Node.js 24 LTS。
- 桌面开发需要稳定版 Rust 和对应平台的 [Tauri 依赖](https://v2.tauri.app/start/prerequisites/)。Windows 需要 MSVC C++ 构建工具和 WebView2，macOS 需要 Xcode 命令行工具。

在项目根目录运行 `npm ci` 安装前端依赖。桌面开发和打包前会自动用 curl 下载目标平台的内核并校验 SHA-256。Windows 解压使用系统 tar。切换操作系统或 CPU 架构时，在目标机器上重新安装依赖。

| 命令 | 用途 |
| --- | --- |
| `npm run dev` | 在浏览器预览前端，监听 0.0.0.0:8416，本机访问 http://localhost:8416 |
| `npm run build` | 执行 Vue 类型检查并构建前端 |
| `npm test` | 测试延迟排序、批量测速、自动健康检查与设置校验及保存 |
| `npm run core:prepare` | 单独准备当前 Rust 目标的内核，首次下载后使用本地校验缓存 |
| `npm run tauri dev` | 启动桌面应用，自动启动 Vite，无需另开前端服务 |
| `npm run tauri build` | 在目标平台构建桌面安装包 |

如果已单独启动 Vite，请先关闭占用 8416 端口的预览进程再运行桌面开发命令。

## GitHub Actions 自动打包与发布

[Release Kashton](.github/workflows/release.yml) 为每种架构分别打包客户端和对应的 Mihomo。首次使用前，将工作流、应用源码、图标、测试和依赖锁文件一并提交并推送到默认分支。构建时会自动下载并校验内核，无需提交二进制文件。

| 平台 | 架构 | 安装包 |
| --- | --- | --- |
| macOS | Apple Silicon / Intel | `Kashton-<version>-macOS-arm64.dmg`、`Kashton-<version>-macOS-x64.dmg` |
| Windows | x64 / ARM64 | `Kashton-<version>-Windows-x64.exe`、`Kashton-<version>-Windows-arm64.exe`（NSIS） |

**试打包**　进入 [Actions → Release Kashton](https://github.com/Cieeiee/kashton/actions/workflows/release.yml)，点击 **Run workflow** 并选择分支。工作流使用 `src-tauri/tauri.conf.json` 中的版本号，构建产物可在运行页面的 **Artifacts** 下载，保留 14 天。手动运行不会发布 Release。

**自动发布**　在已确认的提交上创建并推送新标签。例如发布 0.2.0 时，执行以下命令。

```sh
git tag -a v0.2.0 -m "Kashton 0.2.0"
git push origin v0.2.0
```

标签 `vX.Y.Z` 发布正式版。`vX.Y.Z-alpha.N`、`vX.Y.Z-beta.N` 和 `vX.Y.Z-rc.N` 发布预发布版，不更新 Latest。标签中的版本号会在构建时写入应用和安装包，不修改仓库内的开发版本。

发布前，在 [CHANGELOG.md](CHANGELOG.md) 中添加与标签对应的二级标题，例如 `## 0.2.0`。GitHub Release 和应用内更新提示会使用该节内容。如果没有对应条目，工作流会回退到 GitHub 自动生成的说明。

前端测试、原生平台内核测试及四个构建全部成功后，工作流会核对标签指向的提交，并将安装包、更新文件、`SHA256SUMS.txt` 和版本说明发布到 [GitHub Releases](https://github.com/Cieeiee/kashton/releases)。macOS 更新使用 `Kashton-<version>-macOS-<arch>.app.tar.gz`，Windows 复用 NSIS 安装包。每个更新文件都有同名的 `.sig` 签名。客户端按文件名匹配，请保留这些文件的原名。

正式版还会发布 `latest.json`，包含更新日志、发布时间和四个平台的下载地址、文件大小与签名。客户端通过 [GitHub Releases 的固定下载地址](https://docs.github.com/en/repositories/releasing-projects-on-github/linking-to-releases) 读取清单，无需个人令牌。旧客户端仍可通过独立的 `.sig` 文件验证更新。要在本地校验整份清单，将 `KASHTON_RELEASE_DIR` 指向含清单和四个更新包的目录，运行 `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib verify_release_manifest -- --ignored`。

**更新签名**　推送标签构建时，工作流读取仓库 Actions Secret `TAURI_SIGNING_PRIVATE_KEY`。当前密钥使用空密码，公钥固定在 `src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey`。请加密备份私钥，切勿提交到仓库。更换密钥会导致旧客户端无法验证新签名。手动试打包不读取签名密钥。仅发布任务需要内置 `GITHUB_TOKEN` 的 `contents: write` 权限。建议限制版本标签的创建和修改权限。已发布的版本请使用新标签迭代。

**系统签名**　默认使用 macOS 临时签名（ad hoc），未做 Apple 公证，Windows 安装包没有 Authenticode 签名。系统可能提示无法验证发布者。校验下载文件时，将全部发布附件放入同一目录后，在 macOS 运行 `shasum -a 256 -c SHA256SUMS.txt`。在 Windows PowerShell 可用 `Get-FileHash .\Kashton-*.exe -Algorithm SHA256` 对照校验值。

## 控制接口与页面入口

按 [Mihomo API 文档](https://wiki.metacubex.one/en/api/) 的请求方法和路径统计，共 40 个 HTTP 操作。以下表格将 WebSocket 传输和调试页面单独列出。路径中的 `:name`、`:node`、`:key`、`:id` 为变量。

| 页面入口 | 控制接口 |
| --- | --- |
| 页头版本、设置、代理模式、订阅重载 | `GET /version`、`GET /configs`、`PATCH /configs`、`PUT /configs?force=true` |
| 日志、侧栏流量与内存 | `GET /logs`、`GET /traffic`、`GET /memory` |
| 连接 | `GET /connections`、`DELETE /connections`、`DELETE /connections/:id` |
| 代理、工具 → 代理详情 → 策略组 | `GET /group`、`GET /group/:name`、`GET /group/:name/delay` |
| 代理、工具 → 代理详情 → 全部代理 | `GET /proxies`、`GET /proxies/:name`、`PUT /proxies/:name`、`DELETE /proxies/:name`、`GET /proxies/:name/delay` |
| 订阅、工具 → 代理详情 → 代理集合 | `GET /providers/proxies`、`GET /providers/proxies/:name`、`PUT /providers/proxies/:name`、`GET /providers/proxies/:name/:node` |
| 代理测速、集合健康检查 | `GET /providers/proxies/:name/healthcheck`、`GET /providers/proxies/:name/:node/healthcheck` |
| 规则 | `GET /rules`、`PATCH /rules/disable`、`GET /providers/rules`、`PUT /providers/rules/:name` |
| 工具 → 网络诊断 | `GET /dns/query`、`POST /cache/dns/flush`、`POST /cache/fakeip/flush` |
| 工具 → 存储 | `GET /storage/:key`、`PUT /storage/:key`、`DELETE /storage/:key` |
| 工具 → 维护 | `POST /restart`、`POST /upgrade`、`POST /upgrade/ui`、`POST /upgrade/geo`、`POST /configs/geo` |
| 工具 → 调试 | `PUT /debug/gc` |
| 工具 → 网络诊断 → 实时监控 | 可切换到 WebSocket 的四条路径为 `/logs`、`/traffic`、`/memory`、`/connections` |
| 工具 → 调试 → pprof | `/debug/pprof/`、`/debug/pprof/heap`、`/debug/pprof/allocs`，支持文本查看和导出原始文件 |

### 使用说明

- 实时监控默认使用 HTTP。内核每秒推送流量与内存，日志使用结构化消息，连接列表按秒读取。切换到 WebSocket 后，连接数据尚未到达时会回退到 HTTP 快照。停止后重新启动会恢复默认传输。
- 未筛选时「Disconnect all」会关闭确认时的所有连接。筛选后仅断开打开弹窗时匹配的连接 ID。
- 「Built-in DNS」和「Automatic routing」默认关闭。前者使用系统 DNS 且不对外监听，后者为当前订阅创建 AUTO 测速组并接管节点选择。整组测速保留固定项。切换这些功能或保存规则集会重载配置，临时规则开关和手动固定项随之重置。
- 「Rules」支持一个可选的直连域名规则集，接受 Mihomo 的 domain 类型 YAML 列表。匹配后直接出站，请仅使用可信来源。规则集地址与其他应用配置一起保存在 `subscriptions.json`。工具中的键值存储由内核单独管理。
- 升级由用户确认后触发。应用复制当前内核到临时目录，由副本调用上游升级接口，通过启动检查后再安装到应用数据目录。可在维护页恢复随包内核。外部 Web 面板资源存放在内核工作目录的 `ui` 下。两个 GEO 更新入口对应同一更新功能。
- 调试功能要求以调试日志级别启动。Mihomo 的调试端点在回环地址上独立于常规接口鉴权，请在完成后切回常规日志级别并重启。导出文件保存在下载目录，不会自动上传。
- 真实内核集成测试使用本机订阅、规则集、测速及 DNS 服务和临时工作目录。测试不会实际下载升级、替换安装包或修改本机系统代理。

## 内核与验证

- `scripts/prepare-core.mjs` 下载并校验目标平台的 Mihomo 内核。Tauri 使用 [externalBin](https://v2.tauri.app/develop/sidecar/) 打包内核，生成文件位于 `src-tauri/binaries`，不提交到仓库。
- `src-tauri/core` 管理子进程，使用标准输入传入配置，并通过带随机密钥的本机 [Mihomo API](https://wiki.metacubex.one/api/) 读取状态和执行操作。控制端口不对局域网开放，密钥不传给前端。
- `src-tauri/src/lib.rs` 只接收预定义操作。Vue 通过 `src/stores/client.ts` 选择桌面 IPC 或浏览器演示数据。前端入口在 `src/App.vue`，路由在 `src/router/index.ts`。
- 在有图形会话的 Mac 上运行 `cargo test --manifest-path src-tauri/Cargo.toml --test menu_agent -- --ignored`，验证菜单栏进程在主进程管道关闭后退出。全屏回归时，在内建屏和外接屏分别让另一个应用进入全屏，移到屏幕顶部并点击 Kashton。确认菜单在点击的屏幕可见，悬停「Proxy Mode」能展开子菜单，按 Esc 收起后原应用仍在全屏前台。图标高亮或收到菜单跟踪事件都不足以确认菜单可见。
- `cargo test --manifest-path src-tauri/core/Cargo.toml` 运行普通测试。真实内核测试会在回环地址分配临时端口，并启动本机测试订阅源，不依赖外部订阅。系统代理写入与恢复测试使用模拟设置。以下完整测试还会在 macOS 和 Windows 上只读检查系统代理，需要可用的网络服务。

在 macOS 或 Linux 上运行真实内核测试，先执行 `npm run core:prepare`，再执行以下命令。

```sh
target=$(rustc -vV | awk '/^host:/ {print $2}')
MIHOMO_BIN="$PWD/src-tauri/binaries/mihomo-$target" cargo test --manifest-path src-tauri/core/Cargo.toml -- --include-ignored
```

在 Windows PowerShell 中运行同一组测试。

```powershell
npm run core:prepare
$target = ((rustc -vV | Select-String '^host: ').Line -split ' ')[1]
$env:MIHOMO_BIN = (Resolve-Path "src-tauri/binaries/mihomo-$target.exe").Path
cargo test --manifest-path src-tauri/core/Cargo.toml -- --include-ignored
```

## 前端开发

- 浏览器标签页和侧栏共用 `public/mark.svg`。修改图标后，运行 `npm run icons` 重新生成 `src-tauri/icons` 下的桌面资源。macOS 菜单栏使用 `orbit` 图层生成的透明模板，Windows 托盘使用 32 像素彩色图标。
- Tailwind CSS 4 通过 `@tailwindcss/vite` 加载，主题变量和全局样式在 `src/assets/main.css`。
- shadcn-vue 使用 Reka UI 的 Lyra 风格、Geist Mono 本地字体和 Slate 明暗主题，配置见 `components.json`。组件源码放在 `src/components/ui`，例如 `import { Button } from "@/components/ui/button"`。业务页面用组件的原生变体表达状态，布局使用 Tailwind 工具类。
- Vue Router 使用哈希路由，启动默认打开代理页。主题跟随系统，侧栏可折叠，窄窗口通过左上角按钮展开导航。流量以 MB/s 显示，每秒刷新。
