use super::*;
use semver::{Version, VersionReq};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{io::Cursor, sync::LazyLock};
use zip::ZipArchive;

#[derive(Clone, Debug)]
pub struct OptiFine {
    game: String,
    pub patch: String,
    pub target: String,
}

#[derive(Deserialize)]
pub struct OptiFabric {
    pub version: String,
    games: Vec<String>,
    loader: VersionReq,
    url: String,
    sha256: String,
}
// Pinned CurseForge releases. Game and Loader requirements come from each
// fabric.mod.json (CurseForge game tags for 0.7.1, which omits minecraft).
static BRIDGES: LazyLock<Vec<OptiFabric>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("optifabric.json")).expect("embedded OptiFabric index")
});

pub fn bridges(loader: &Loader) -> impl Iterator<Item = &'static OptiFabric> + '_ {
    let version = Version::parse(&loader.version).ok();
    BRIDGES.iter().filter(move |b| {
        loader.name == "Fabric"
            && b.games.contains(&loader.game)
            && version.as_ref().is_some_and(|v| b.loader.matches(v))
    })
}
impl OptiFine {
    pub fn supports(&self, loader: &Loader) -> bool {
        if self.game != loader.game {
            return false;
        }
        if loader.name == "Fabric" {
            return bridges(loader).next().is_some();
        }
        let Some((family, required)) = self.target.split_once(' ') else {
            return false;
        };
        if family != loader.name || !matches!(family, "Forge" | "NeoForge") {
            return false;
        }
        let version = loader
            .version
            .strip_prefix(&format!("{}-", self.game))
            .unwrap_or(&loader.version);
        let release = version.split('-').next().unwrap_or_default();
        match required.strip_prefix('#') {
            Some(build) => release.rsplit('.').next() == Some(build),
            None => required == release,
        }
    }
    fn filename(&self) -> String {
        format!("OptiFine_{}_HD_U_{}.jar", self.game, self.patch)
    }
    fn download(&self, http: &Client) -> Result<Vec<u8>> {
        let name = self.filename();
        let html = http
            .get(format!("https://optifine.net/adloadx?f={name}"))
            .send()?
            .error_for_status()?
            .text()?;
        let prefix = format!("downloadx?f={name}&x=");
        let token = html
            .split_once(&prefix)
            .context("OptiFine 官网未提供下载链接")?
            .1
            .split(['\'', '"'])
            .next()
            .unwrap_or_default();
        ensure!(
            !token.is_empty() && token.bytes().all(|b| b.is_ascii_hexdigit()),
            "无效的 OptiFine 下载链接"
        );
        let data = http
            .get(format!("https://optifine.net/{prefix}{token}"))
            .send()?
            .error_for_status()?
            .bytes()?;
        let mut zip = ZipArchive::new(Cursor::new(&data))?;
        zip.by_name("optifine/Installer.class")
            .context("不是有效的 OptiFine 安装包")?;
        Ok(data.to_vec())
    }
}

fn parse_editions(id: &str, html: &str) -> Result<Vec<OptiFine>> {
    ensure!(html.contains("class='colForge'"), "官网版本列表格式已变化");
    let prefix = format!("changelog?f=OptiFine_{id}_HD_U_");
    let mut result = Vec::new();
    for row in html.split("</tr>") {
        let Some((_, rest)) = row.split_once(&prefix) else {
            continue;
        };
        let Some((patch, rest)) = rest.split_once(".jar") else {
            continue;
        };
        if patch.is_empty() || !patch.bytes().all(|b| b.is_ascii_alphanumeric()) {
            continue;
        }
        let target = rest
            .split_once("class='colForge'>")
            .and_then(|(_, s)| s.split_once('<'))
            .map(|(s, _)| s.trim())
            .unwrap_or("");
        result.push(OptiFine {
            game: id.into(),
            patch: patch.into(),
            target: target.into(),
        });
    }
    Ok(result)
}

pub fn options(game: &Game) -> Result<(Vec<Loader>, Vec<OptiFine>, String)> {
    thread::scope(|scope| {
        let extra = scope.spawn(|| -> Result<Vec<OptiFine>> {
            let html = crate::net::client()?
                .get("https://optifine.net/downloads")
                .send()?
                .error_for_status()?
                .text()?;
            parse_editions(&game.id, &html)
        });
        let (loaders, mut notice) = loaders(game)?;
        let fine = match extra.join() {
            Ok(Ok(items)) => items,
            _ => {
                notice.push_str(" 暂时无法获取 OptiFine 列表。");
                Vec::new()
            }
        };
        Ok((loaders, fine, notice))
    })
}

#[derive(Default, Clone, Copy)]
pub struct Graphics<'a> {
    pub fine: Option<&'a OptiFine>,
    pub bridge: Option<&'static OptiFabric>,
}
impl Graphics<'_> {
    pub fn check(&self, game: &str, loader: Option<&Loader>) -> Result<()> {
        ensure!(
            loader.is_none_or(|l| l.game == game),
            "加载器与游戏版本不匹配"
        );
        if let Some(fine) = self.fine {
            ensure!(fine.game == game, "高清修复与游戏版本不匹配");
            if let Some(l) = loader {
                ensure!(fine.supports(l), "没有与此加载器版本匹配的高清修复");
                if l.name == "Fabric" {
                    let bridge = self
                        .bridge
                        .context("Fabric 搭配高清修复需要选择 OptiFabric")?;
                    ensure!(
                        bridges(l).any(|b| std::ptr::eq(b, bridge)),
                        "OptiFabric 与游戏或 Fabric Loader 版本不匹配"
                    );
                    return Ok(());
                }
            }
        }
        ensure!(
            self.bridge.is_none(),
            "OptiFabric 仅适用于 Fabric 与 OptiFine 组合"
        );
        Ok(())
    }
}

impl OptiFabric {
    fn download(&self, http: &Client) -> Result<Vec<u8>> {
        let bytes = http.get(&self.url).send()?.error_for_status()?.bytes()?;
        ensure!(
            format!("{:x}", Sha256::digest(&bytes)) == self.sha256,
            "OptiFabric 文件校验失败"
        );
        let mut archive = ZipArchive::new(Cursor::new(&bytes))?;
        let manifest: Value = serde_json::from_reader(archive.by_name("fabric.mod.json")?)?;
        ensure!(
            manifest["id"] == "optifabric" && manifest["version"] == self.version,
            "OptiFabric 元数据不符"
        );
        Ok(bytes.to_vec())
    }
}

fn save_library(root: &Path, name: &str, data: &[u8]) -> Result<Value> {
    let path = maven_path(name, None)?;
    let file = root.join("libraries").join(relative_path(&path)?);
    safe_parent(root, &file)?;
    let hash = sha1(data)?;
    if file.exists() {
        ensure!(
            sha1(fs::File::open(&file)?)? == hash,
            "同名依赖内容不同，已保留原文件"
        )
    } else {
        let mut tmp = NamedTempFile::new_in(file.parent().unwrap())?;
        tmp.write_all(data)?;
        tmp.persist_noclobber(file)?;
    }
    Ok(json!({"name":name,"downloads":{"artifact":{"path":path,"sha1":hash,"size":data.len()}}}))
}
fn standalone(
    root: &Path,
    java: &Path,
    fine: &OptiFine,
    bytes: &[u8],
    stage: &Path,
) -> Result<Value> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let wrapper = if archive.file_names().any(|s| s == "launchwrapper-of.txt") {
        let mut version = String::new();
        archive
            .by_name("launchwrapper-of.txt")?
            .read_to_string(&mut version)?;
        let version = version.trim();
        ensure!(valid_segment(version), "无效的 LaunchWrapper 版本");
        let mut raw = Vec::new();
        archive
            .by_name(&format!("launchwrapper-of-{version}.jar"))?
            .read_to_end(&mut raw)?;
        save_library(root, &format!("optifine:launchwrapper-of:{version}"), &raw)?
    } else {
        json!({"name":"net.minecraft:launchwrapper:1.12"})
    };
    let base = load_version(root, &fine.game)?;
    let input = stage.join("installer.jar");
    let output = stage.join("patched.jar");
    fs::write(&input, bytes)?;
    let mut command = std::process::Command::new(java);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let status = command
        .current_dir(stage)
        .arg("-cp")
        .arg(&input)
        .arg("optifine.Patcher")
        .arg(base.jar)
        .arg(&input)
        .arg(&output)
        .stdout(std::process::Stdio::null())
        .status()?;
    ensure!(status.success(), "OptiFine 补丁工具执行失败");
    let patched = fs::read(output)?;
    ZipArchive::new(Cursor::new(&patched))?.by_name("optifine/OptiFineTweaker.class")?;
    let library = save_library(
        root,
        &format!("optifine:OptiFine:{}_HD_U_{}", fine.game, fine.patch),
        &patched,
    )?;
    let mut profile =
        json!({"mainClass":"net.minecraft.launchwrapper.Launch","libraries":[library,wrapper]});
    if let Some(legacy) = base.metadata["minecraftArguments"].as_str() {
        profile["minecraftArguments"] =
            json!(format!("{legacy} --tweakClass optifine.OptiFineTweaker"));
    } else {
        profile["arguments"] = json!({"game":["--tweakClass","optifine.OptiFineTweaker"]});
    }
    Ok(profile)
}

pub fn install_graphics(
    root: &Path,
    game: &Game,
    loader: Option<&Loader>,
    graphics: Graphics<'_>,
    runtimes: &[crate::java::JavaRuntime],
    report: Report,
) -> Result<String> {
    graphics.check(&game.id, loader)?;
    let parent = install(root, game, loader, runtimes, report)?;
    let Some(fine) = graphics.fine else {
        return Ok(parent);
    };
    let mut name = format!("{parent}-OptiFine-{}", fine.patch);
    if let Some(b) = graphics.bridge {
        name.push_str(&format!("-OptiFabric-{}", b.version))
    }
    ensure!(valid_segment(&name), "非法实例名");
    let dest = root.join("versions").join(&name);
    ensure!(!dest.exists(), "该高清修复实例已存在，已保留原文件");
    safe_parent(root, &dest)?;
    let stage = tempfile::tempdir_in(root)?;
    let instance = stage.path().join("instance");
    fs::create_dir(&instance)?;
    let http = crate::net::client()?;
    ensure!(report("正在下载 OptiFine 高清修复…".into()), "任务已取消");
    let bytes = fine.download(&http)?;
    let mut profile = if loader.is_some() {
        let mods = instance.join("mods");
        fs::create_dir(&mods)?;
        fs::write(mods.join(fine.filename()), bytes)?;
        if let Some(bridge) = graphics.bridge {
            ensure!(report("正在校验 OptiFabric…".into()), "任务已取消");
            fs::write(
                mods.join(format!("optifabric-{}.jar", bridge.version)),
                bridge.download(&http)?,
            )?;
        }
        json!({})
    } else {
        let major = load_version(root, &parent)?.java_major;
        let runtime = match crate::java::java_for_major(runtimes, major) {
            Some(path) => path.to_owned(),
            None => java(root, major, report)?,
        };
        ensure!(report("正在应用 OptiFine 补丁…".into()), "任务已取消");
        let profile = standalone(root, &runtime, fine, &bytes, stage.path())?;
        batch(
            &http,
            root,
            library_files(root, &profile)?,
            report,
            "检查高清修复依赖",
        )?;
        profile
    };
    profile["id"] = json!(name);
    profile["inheritsFrom"] = json!(parent);
    fs::write(
        instance.join(format!("{name}.json")),
        serde_json::to_vec_pretty(&profile)?,
    )?;
    ensure!(report("保存高清修复实例…".into()), "任务已取消");
    fs::rename(instance, dest)?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loader(game: &str, name: &'static str, v: &str) -> Loader {
        Loader {
            game: game.into(),
            name,
            version: v.into(),
            lite: None,
        }
    }
    fn fine(game: &str, target: &str) -> OptiFine {
        OptiFine {
            game: game.into(),
            patch: "I6".into(),
            target: target.into(),
        }
    }
    #[test]
    fn exact_forge_targets_and_legacy_build_numbers() {
        let id = "1.20.1";
        let edition = fine(id, "Forge 47.2.18");
        assert!(edition.supports(&loader(id, "Forge", "1.20.1-47.2.18")));
        assert!(!edition.supports(&loader(id, "Forge", "1.20.1-47.2.180")));
        assert!(!edition.supports(&loader(id, "NeoForge", "1.20.1-47.2.18")));
        assert!(!edition.supports(&loader(id, "LiteLoader", "47.2.18")));
        assert!(!fine(id, "Forge N/A").supports(&loader(id, "Forge", "1.20.1-47.2.18")));
        assert!(fine("1.7.10", "Forge #1614").supports(&loader(
            "1.7.10",
            "Forge",
            "1.7.10-10.13.4.1614-1.7.10"
        )));
        assert!(fine("26.3", "NeoForge #119").supports(&loader(
            "26.3",
            "NeoForge",
            "26.3.0.119-beta"
        )));
    }
    #[test]
    fn bridge_required_for_fabric_only() {
        let id = "1.20.1";
        let fabric = loader(id, "Fabric", "0.16.10");
        let edition = fine(id, "Forge 47.2.18");
        let mut options = Graphics {
            fine: Some(&edition),
            bridge: None,
        };
        assert!(options.check(id, None).is_ok());
        assert!(options.check(id, Some(&fabric)).is_err());
        options.bridge = bridges(&fabric).next();
        assert!(options.check(id, Some(&fabric)).is_ok());
        assert!(options.check(id, None).is_err());
        assert!(
            options
                .check(id, Some(&loader(id, "Forge", "1.20.1-47.2.18")))
                .is_err()
        );
        assert!(
            options
                .check(id, Some(&loader(id, "Fabric", "0.7.9")))
                .is_err()
        );
        assert!(options.check("1.20.4", Some(&fabric)).is_err());
        options.bridge = BRIDGES.last();
        assert!(options.check(id, Some(&fabric)).is_err());
        assert_eq!(bridges(&loader("1.21.1", "Fabric", "0.16.10")).count(), 0);
        assert_eq!(bridges(&loader("1.20.4", "Fabric", "0.16.10")).count(), 1);
    }
    #[test]
    fn catalog_only_accepts_stable_editions_for_exact_game() {
        let html = "changelog?f=OptiFine_1.20.1_HD_U_I6.jar class='colForge'>Forge 47.2.18</td></tr>changelog?f=OptiFine_1.20_HD_U_I5.jar class='colForge'>Forge 46.0.14</td></tr>changelog?f=preview_OptiFine_1.20.1_HD_U_I6_pre4.jar class='colForge'>Forge 47.1.0</td></tr>";
        let result = parse_editions("1.20.1", html).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].filename(), "OptiFine_1.20.1_HD_U_I6.jar");
        assert_eq!(result[0].target, "Forge 47.2.18");
    }
}
