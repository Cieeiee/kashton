# Mihomo Desktop

面向 Windows 和 macOS 的 Mihomo 管理客户端，使用 Tauri 2、Vue 3、TypeScript 和 Vite。

桌面应用会启动随包安装的 [Mihomo v1.19.36](https://github.com/MetaCubeX/mihomo/releases/tag/v1.19.36)。浏览器预览独立使用演示数据，不启动内核，也不会请求订阅链接。

## 使用桌面端

运行 `npm run tauri dev`。右上角显示内核版本和运行状态。点击版本可查看代理地址，电源按钮只控制这个应用启动的内核。

1. 在「订阅」添加可信的 HTTP 或 HTTPS 节点订阅，建议使用 HTTPS。内核直接获取订阅，只导入节点，不应用订阅中的系统配置和规则。
2. 在「代理」选择节点及规则、全局或直连模式。没有订阅时默认直连。规则模式下，localhost、127.0.0.0/8 和 192.168.0.0/16 直连，其余请求使用所选节点。
3. 在要代理的应用中指定 HTTP 或 SOCKS5 代理 `127.0.0.1:7890`。当前未启用系统代理或 TUN，不会自动接管其他程序的网络。端口被占用时会提示启动失败，不会终止其他进程。
4. 「连接」支持查看和断开指定连接。「日志」显示最近 500 条记录，流量每秒采样。尚无延迟测量结果的节点显示横线。

订阅信息仅用于本次应用会话。内核把节点文件缓存在会话临时目录，重启内核可恢复节点和模式，正常退出应用后删除缓存。下次打开应用需要重新导入订阅。

## 开发环境

- Node.js 22.12+ 和 npm，推荐使用 Node.js 24 LTS。
- 桌面开发需要稳定版 Rust 和对应平台的 [Tauri 依赖](https://v2.tauri.app/start/prerequisites/)。Windows 需要 MSVC C++ 构建工具和 WebView2，macOS 需要 Xcode 命令行工具。

在项目根目录运行 `npm ci` 安装前端依赖。桌面开发和打包前会自动用 curl 下载目标平台的内核并校验 SHA-256。Windows 解压使用系统 tar。切换操作系统或 CPU 架构时，在目标机器上重新安装依赖。

| 命令 | 用途 |
| --- | --- |
| `npm run dev` | 在浏览器预览前端，监听 0.0.0.0:8416，本机访问 http://localhost:8416 |
| `npm run build` | 执行 Vue 类型检查并构建前端 |
| `npm run core:prepare` | 单独准备当前 Rust 目标的内核，首次下载后使用本地校验缓存 |
| `npm run tauri dev` | 启动桌面应用，自动启动 Vite，无需另开前端服务 |
| `npm run tauri build` | 在目标平台构建桌面安装包 |

如果已单独启动 Vite，请先关闭占用 8416 端口的预览进程再运行桌面开发命令。

## 内核与验证

- `scripts/prepare-core.mjs` 固定官方发布版本和校验值。Tauri 使用 [externalBin](https://v2.tauri.app/develop/sidecar/) 打包内核，生成文件位于 `src-tauri/binaries`，不提交到仓库。
- `src-tauri/core` 管理子进程，使用标准输入传入配置，并通过带随机密钥的本机 [Mihomo API](https://wiki.metacubex.one/api/) 读取状态和执行操作。控制端口不对局域网开放，密钥不传给前端。
- `src-tauri/src/lib.rs` 只接收预定义操作。Vue 通过 `src/stores/client.ts` 选择桌面 IPC 或浏览器演示数据。前端入口在 `src/App.vue`，路由在 `src/router/index.ts`。
- `cargo test --manifest-path src-tauri/core/Cargo.toml` 运行普通测试。真实内核测试会在回环地址分配临时端口，并启动本机测试订阅源，不依赖外部订阅。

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

- Tailwind CSS 4 通过 `@tailwindcss/vite` 加载，主题变量和全局样式在 `src/assets/main.css`。
- shadcn-vue 使用 New York 风格，配置见 `components.json`。组件源码放在 `src/components/ui`，例如 `import { Button } from "@/components/ui/button"`。在项目根目录执行 `npx shadcn-vue@latest add dialog` 可添加对话框组件。
- Vue Router 使用哈希路由，启动默认打开代理页。主题跟随系统，固定使用鼠尾草绿、展开侧栏、MB/s 和一秒刷新间隔。
