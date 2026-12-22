# 构建与部署

使用 Rustup 安装仓库锁定的 Rust 1.100.1。图形版基于 GPUI-CE 和 gpui_ce_components，使用 `Cargo.lock` 中的依赖版本。

```sh
cargo test --locked --no-default-features
cargo build --locked --release --bin LDFCL
```

图形程序位于 `target/release/`。Linux 开发环境需要 X11 或 Wayland、Vulkan 驱动、`xdg-desktop-portal` 和 `fontconfig`。Debian 系发行版可安装 `pkg-config`、`libfontconfig1-dev`、`libfreetype-dev`、`libx11-xcb-dev`、`libxcb1-dev`、`libxkbcommon-dev`、`libxkbcommon-x11-dev`、`libwayland-dev`、`libvulkan1` 和 `fonts-noto-cjk`。macOS 使用系统 Metal 和 Xcode 命令行工具。

Windows 使用 `x86_64-pc-windows-msvc` 和 Windows SDK。构建图形版时将 `GPUI_FXC_PATH` 指向 SDK 的 x64 `fxc.exe`。GitHub Actions 使用 Inno Setup 打包并验证 Windows x64 安装程序。

## 安装与迁移

Windows 安装向导提供简体中文和英文。可新建游戏目录，也可选择 PCL 或 HMCL 的 `.minecraft` 或其上级目录。

```text
LDFCL/
├── LDFCL.exe
├── Uninstall.exe
├── config/        用户设置和游戏目录配置
├── cache/         启动器缓存，首次运行时创建
└── runtime/       命令行程序、卸载程序和许可证
```

安装后从根目录运行 `LDFCL.exe`。首次启动会导入已有设置。复制整个安装目录可以带走配置和缓存，安装目录内的 Java 和游戏路径随目录移动。外部路径继续指向原位置。全新安装默认使用 `%LOCALAPPDATA%\LDFCL\game`。升级和卸载保留游戏数据和配置。

启动器在后台扫描本地 Java。自动模式按游戏版本要求匹配 Java，手动模式点击选择栏展开版本和路径。可用「手动添加 Java」添加可执行文件。游戏输出保存在游戏目录的 `ldfcl-launch.log`。

## 命令行版

```sh
cargo build --locked --release --no-default-features --bin ldfcl-cli
./target/release/ldfcl-cli list --game-dir "/path/to/.minecraft"
./target/release/ldfcl-cli launch 1.21.1 --game-dir "/path/to/.minecraft" --java "/path/to/jdk-21/bin/java"
```

桌面版和命令行版都支持启动依赖齐全的本地游戏版本。自动隔离读取 PCL 的版本隔离设置和 HMCL 的实例目录标记。隔离实例使用自己的存档和模组目录，读取游戏根目录下共享的资源和库。需额外安装或修补的加载器及 HMCL 外部自定义运行路径由相应启动器管理。 [HMCL 版本隔离说明](https://docs.hmcl.net/launcher/isolation.html)

## 桌面版在线功能

左下角的账号列表支持切换、添加和移除角色。点击「添加正版账号」后，启动器复制设备码并在默认浏览器打开微软登录页。请手动粘贴设备码。关闭弹窗能继续浏览其他页面，重新打开可复制设备码或取消登录。微软登录需要允许公共客户端设备码流程的应用注册、Minecraft 服务 API 访问资格以及有效的 Java 版角色。刷新令牌交给 Windows 凭据管理器、macOS 钥匙串或 Linux Secret Service 保存。Linux 桌面需要已解锁的凭据服务。命令行仍使用默认离线身份。

从「下载」进入「原版游戏」，按分类搜索版本。每次安装只能选择一个加载器。Forge 和 NeoForge 安装程序在临时目录运行，下载来源为官方 Maven 仓库。LiteLoader 使用 BMCLAPI 的历史索引，校验不通过时隐藏。可在首页版本右侧打开单版本设置并执行「检查并修复」。修复依赖有效的版本 JSON，有校验值时按校验值检查，缺少下载地址的第三方组件可能需要重新安装。

自动选择 Java 时，缺少对应运行环境可从首页安装，文件保存在游戏目录的 runtime 子目录。支持 Mojang 提供运行环境的 Windows 和 Linux x64 平台，其他平台请手动添加。

联网测试默认跳过。可用以下命令检查在线目录和 Java 21 安装，后者会将官方运行环境下载到临时目录。

```sh
cargo test --locked --no-default-features --lib live_ -- --ignored
```

### 高清修复

在「下载 → 原版游戏」选择游戏版本后，启动器读取 OptiFine 官网的 HD U 正式版列表。未选加载器时会调用安装包自带的补丁工具，并为高清修复创建单独的版本。搭配 Forge 或 NeoForge 时，只匹配官网对应行明确标注的版本或构建号。加载器和高清修复可并排选择。先选高清修复时，兼容构建排在前面。当前游戏可用但与选择冲突的加载器、构建和补丁会置灰，取消对应选项可解除限制。

Fabric 必须搭配 OptiFabric 才能加载高清修复。启动器根据游戏版本和 Fabric Loader 版本选择兼容组件，也可手动选择其他匹配版本。组合安装使用独立实例的 mods 目录，不改动共享 mods。OptiFabric 未声明每个 OptiFine 补丁的兼容范围，仍可能存在运行时冲突。

维护 OptiFabric 版本时，更新 rust/launcher/install/optifabric.json。索引记录 CurseForge 项目 322385 的具体发布文件、SHA-256 和包内 fabric.mod.json 声明的游戏版本与 Fabric Loader 要求。旧版未声明游戏版本时以发布页标签为准。更新后执行 cargo test --locked --no-default-features。

### 单版本设置

点击首页启动按钮左侧的设置图标打开四个模块。版本隔离可跟随全局设置，也可选择自动识别、共享目录或独立目录。内存支持滑条和精确输入，单位为 MB。旧配置的 GB 数值会在读取时换算。每个版本可单独开启自动分配。启动时取系统可用物理内存的一半，向下取整到 256 MB 的倍数，限制在 512 至 8192 MB。读取不到内存时使用 2048 MB。自动模式锁定滑条与输入框，关闭后恢复手动设置。

Mod 管理使用当前版本实际运行的目录。共享目录下的更改会影响其他使用此目录的实例。停用会追加 .disabled 后缀，再启用时移除后缀。确认删除会直接移除文件。可以导入本地 JAR，或对已识别加载器的版本使用 Modrinth 搜索并选择兼容的发行文件。下载文件使用 SHA-512 校验，前置 Mod 需手动核对并补全。

### 版本说明与更新

发布前同步 Cargo.toml 和 Cargo.lock 的版本号，新增 releases/版本号.md，仅写本版变动。关于页和 GitHub Release 共用该文件。推送 release/betaX.Y.Z 生成预发布，release/vX.Y.Z 生成正式版。GitHub 自动提供对应标签的源代码压缩包，发布时保留源码下载与编译脚本。

启动器按 GitHub 的 prerelease 字段筛选，比较语义版本，同版本正式版优先于测试版。Windows x64 安装包需命名为 LDFCL-标签-Windows-x64-Setup.exe，必须提供 GitHub API 返回的 SHA-256 摘要。该摘要用于检查下载完整性，不能替代发布者签名。
