# LDFCL

LDFCL 是一个用 Rust 编写的 Minecraft Java 版启动器，桌面界面使用 GPUI-CE 和长桥 GPUI Component 的社区适配版。

- 在下载、设置和版本设置中展开卡片，同级入口会缩到侧栏旁，点击返回可恢复卡片布局。
- 在「设置 → 外观主题」选择浅色、深色或跟随系统，启动器会记住选择。
- 在左下角切换微软正版账号和离线角色。正版登录使用浏览器和设备码，刷新令牌保存在系统凭据库中。
- 按正式版、预览版、远古版和愚人节版浏览原版游戏，可选装兼容的 Forge、NeoForge、Fabric 或 LiteLoader。
- 可单独安装 OptiFine 高清修复，也可匹配官方标注的 Forge 或 NeoForge 构建。使用 Fabric 时可选配 OptiFabric。
- 沿用 PCL 和 HMCL 的游戏目录，按版本调整内存和存档隔离，检查并补全游戏文件。
- 在单版本设置里管理 Mod，支持启停、导入、删除和从 Modrinth 下载匹配的版本。
- 自动匹配本机 Java，可手动选择，缺少匹配版本时支持从 Mojang 下载。

Windows 安装程序提供简体中文和英文。配置和缓存保存在安装目录内。迁移到新电脑后，正版账号需要重新登录。

[获取发行版](https://github.com/KaMuMom/LDFCL/releases) · [构建与部署](docs/BUILD.md)

在「设置 → 关于」查看当前版本说明、切换更新渠道或打开 [GitHub 更新日志](https://github.com/KaMuMom/LDFCL/releases)。启动时向 GitHub 查询公开发行信息，点击更新后才下载安装。

本项目采用 [GNU GPL 第 3 版](LICENSE)（GPL-3.0-only）。[早期 MIT 代码的许可声明](packaging/LICENSE-MIT-legacy.txt)及第三方许可继续保留。
