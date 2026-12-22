use super::*;
use serde::Deserialize;

#[derive(Clone, Deserialize)]
pub struct Game {
    pub id: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(rename = "releaseTime")]
    pub date: String,
    url: String,
    sha1: String,
}
impl Game {
    pub fn category(&self) -> usize {
        match self.id.as_str() {
            "15w14a"
            | "1.RV-Pre1"
            | "3D Shareware v1.34"
            | "20w14infinite"
            | "22w13oneblockatatime"
            | "23w13a_or_b"
            | "24w14potato"
            | "25w14craftmine"
            | "26w14a" => 3,
            _ => match self.kind.as_str() {
                "release" => 0,
                "old_alpha" | "old_beta" => 2,
                _ => 1,
            },
        }
    }
}
pub fn games() -> Result<Vec<Game>> {
    #[derive(Deserialize)]
    struct Manifest {
        versions: Vec<Game>,
    }
    let manifest = crate::net::client()?
        .get("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json")
        .send()?
        .error_for_status()?
        .json::<Manifest>()?;
    Ok(manifest
        .versions
        .into_iter()
        .filter(|v| valid_segment(&v.id))
        .collect())
}

const FABRIC: &str = "https://meta.fabricmc.net/v2/versions/loader";
const FORGE: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge";
const NEO: &str = "https://maven.neoforged.net/releases/net/neoforged/neoforge";
#[derive(Clone)]
pub struct Loader {
    pub(super) game: String,
    pub name: &'static str,
    pub version: String,
    pub(super) lite: Option<Value>,
}
fn forge_source(name: &str, game: &str) -> (&'static str, &'static str) {
    match (name, game) {
        ("Forge", _) => (FORGE, "forge"),
        ("NeoForge", "1.20.1") => (
            "https://maven.neoforged.net/releases/net/neoforged/forge",
            "forge",
        ),
        _ => (NEO, "neoforge"),
    }
}
fn neo_matches(id: &str, version: &str) -> bool {
    let parts: Vec<_> = id.split('.').collect();
    if !(2..=3).contains(&parts.len())
        || !parts.iter().all(|v| v.parse::<u32>().is_ok())
        || version.contains('+')
    {
        return false;
    }
    let patch = parts.get(2).copied().unwrap_or("0");
    let prefix = if parts[0] == "1" {
        format!("{}.{patch}.", parts[1])
    } else {
        format!("{}.{}.{patch}.", parts[0], parts[1])
    };
    version.starts_with(&prefix)
}
fn query(http: &Client, id: &str, name: &'static str) -> Result<Vec<Loader>> {
    let mut out = vec![];
    let mut add = |v: &str, lite| {
        if valid_segment(v) {
            out.push(Loader {
                game: id.into(),
                name,
                version: v.into(),
                lite,
            })
        }
    };
    match name {
        "Fabric" => {
            let rows: Vec<Value> = http
                .get(format!("{FABRIC}/{id}"))
                .send()?
                .error_for_status()?
                .json()?;
            for row in rows {
                if row["intermediary"]["version"] == id {
                    add(string_field(&row["loader"], "version")?, None)
                }
            }
        }
        "LiteLoader" => {
            if !id.starts_with("1.")
                || !matches!(
                    id.split('.').nth(1).and_then(|v| v.parse::<u8>().ok()),
                    Some(6..=12)
                )
            {
                return Ok(out);
            }
            let list: Vec<Value> = http
                .get("https://bmclapi2.bangbang93.com/liteloader/list")
                .send()?
                .error_for_status()?
                .json()?;
            for item in list.iter().filter(|item| item["mcversion"] == id) {
                use md5::{Digest, Md5};
                let v = string_field(item, "version")?;
                let bytes = http
                    .get(format!(
                        "https://bmclapi2.bangbang93.com/liteloader/download?version={v}"
                    ))
                    .send()?
                    .error_for_status()?
                    .bytes()?;
                ensure!(
                    format!("{:x}", Md5::digest(&bytes)) == item["hash"],
                    "LiteLoader 文件校验失败"
                );
                let mut info = item.clone();
                info["sha1"] = json!(sha1(&bytes[..])?);
                info["size"] = json!(bytes.len());
                add(v, Some(info))
            }
        }
        _ => {
            let (base, artifact) = forge_source(name, id);
            let xml = http
                .get(format!("{base}/maven-metadata.xml"))
                .send()?
                .error_for_status()?
                .text()?;
            let prefix = format!("{id}-");
            for v in xml
                .split("<version>")
                .skip(1)
                .filter_map(|p| p.split_once("</version>").map(|(a, _)| a))
            {
                let matches = if artifact == "forge" {
                    v.starts_with(&prefix)
                        && id.split('.').nth(1).is_some_and(|m| {
                            m.parse::<u32>().unwrap_or(0) >= 6 || !id.starts_with("1.")
                        })
                } else {
                    neo_matches(id, v)
                };
                if matches {
                    add(v, None)
                }
            }
            let numbers = |v: &Loader| {
                v.version
                    .split(['.', '-'])
                    .filter_map(|n| n.parse::<u32>().ok())
                    .collect::<Vec<_>>()
            };
            out.sort_by_cached_key(|v| std::cmp::Reverse(numbers(v)));
        }
    }
    Ok(out)
}
pub fn loaders(game: &Game) -> Result<(Vec<Loader>, String)> {
    let http = crate::net::client()?;
    thread::scope(|scope| {
        let queries = ["Forge", "NeoForge", "Fabric", "LiteLoader"].map(|name| {
            (
                name,
                scope.spawn({
                    let http = &http;
                    move || query(http, &game.id, name)
                }),
            )
        });
        let mut items = vec![];
        let mut errors = vec![];
        for (name, worker) in queries {
            match worker.join() {
                Ok(Ok(group)) => items.extend(group),
                _ => errors.push(name),
            }
        }
        Ok((
            items,
            if errors.is_empty() {
                String::new()
            } else {
                format!("无法验证 {}，已隐藏", errors.join("、"))
            },
        ))
    })
}
pub(super) fn write_profile(root: &Path, id: &str, value: &Value) -> Result<()> {
    ensure!(valid_segment(id), "非法版本名");
    let path = root.join("versions").join(id).join(format!("{id}.json"));
    safe_parent(root, &path)?;
    if path.exists() {
        let existing: Value = serde_json::from_slice(&fs::read(&path)?)?;
        ensure!(
            existing == *value,
            "同名版本已存在，已保留本地配置，请使用版本设置中的修复功能"
        );
        return Ok(());
    }
    let mut tmp = NamedTempFile::new_in(path.parent().unwrap())?;
    serde_json::to_writer(&mut tmp, value)?;
    tmp.persist_noclobber(path)?;
    Ok(())
}
pub fn install(
    root: &Path,
    game: &Game,
    loader: Option<&Loader>,
    runtimes: &[crate::java::JavaRuntime],
    report: Report,
) -> Result<String> {
    let http = crate::net::client()?;
    let id = &game.id;
    ensure!(
        valid_segment(id) && loader.is_none_or(|l| l.game == *id),
        "加载器与游戏版本不匹配"
    );
    let bytes = http.get(&game.url).send()?.error_for_status()?.bytes()?;
    ensure!(sha1(&bytes[..])? == game.sha1, "官方版本信息校验失败");
    let base: Value = serde_json::from_slice(&bytes)?;
    ensure!(base["id"] == *id, "版本清单不匹配");
    ensure!(report("检查原版客户端…".into()), "任务已取消");
    write_profile(root, id, &base)?;
    repair(root, id, report)?;
    let Some(loader) = loader else {
        return Ok(id.clone());
    };
    ensure!(
        report(format!("正在安装 {} {}", loader.name, loader.version)),
        "任务已取消"
    );
    let v = &loader.version;
    let mut profile = match loader.name {
        "Fabric" => http
            .get(format!("{FABRIC}/{id}/{v}/profile/json"))
            .send()?
            .error_for_status()?
            .json::<Value>()?,
        "LiteLoader" => {
            let item = loader.lite.as_ref().context("缺少 LiteLoader 版本")?;
            let mut libs = item["build"]["libraries"]
                .as_array()
                .context("缺少 LiteLoader 依赖")?
                .clone();
            let path = format!("com/mumfrey/liteloader/{v}/liteloader-{v}.jar");
            libs.push(json!({"name":format!("com.mumfrey:liteloader:{v}"),"downloads":{"artifact":{"path":path,"url":format!("https://bmclapi2.bangbang93.com/liteloader/download?version={v}"),"sha1":item["sha1"],"size":item["size"]}}}));
            json!({"inheritsFrom":id,"libraries":libs,"mainClass":"net.minecraft.launchwrapper.Launch","minecraftArguments":format!("{} --tweakClass com.mumfrey.liteloader.launch.LiteLoaderTweaker",string_field(&base,"minecraftArguments")?)})
        }
        "Forge" | "NeoForge" => {
            let major = load_version(root, id)?.java_major;
            let java = match runtimes
                .iter()
                .find(|j| j.major == major && j.compatible)
                .map(|j| j.executable.clone())
            {
                Some(p) => p,
                None => java(root, major, report)?,
            };
            forge(&http, root, loader, &java, report)?
        }
        _ => bail!("未知加载器"),
    };
    ensure!(profile["inheritsFrom"] == *id, "加载器声明的游戏版本不匹配");
    let name = format!(
        "{id}-{}-{}",
        loader.name,
        v.strip_prefix(&format!("{id}-")).unwrap_or(v)
    );
    profile["id"] = json!(name);
    // Do not expose a partially downloaded loader as a launchable instance.
    batch(
        &http,
        root,
        library_files(root, &profile)?,
        report,
        "安装加载器依赖",
    )?;
    ensure!(report("保存实例…".into()), "任务已取消");
    // Fabric generates new timestamps on each request. Reuse an equivalent installation.
    let path = root
        .join("versions")
        .join(&name)
        .join(format!("{name}.json"));
    if path.is_file() && loader.name == "Fabric" {
        let previous: Value = serde_json::from_slice(&fs::read(path)?)?;
        for field in ["time", "releaseTime"] {
            if let Some(t) = previous.get(field) {
                profile[field] = t.clone()
            }
        }
    }
    write_profile(root, &name, &profile)?;
    Ok(name)
}

fn forge(
    http: &Client,
    root: &Path,
    loader: &Loader,
    java: &Path,
    report: Report,
) -> Result<Value> {
    let (base, artifact) = forge_source(loader.name, &loader.game);
    let v = &loader.version;
    let url = format!("{base}/{v}/{artifact}-{v}-installer.jar");
    let hash = http
        .get(format!("{url}.sha1"))
        .send()?
        .error_for_status()?
        .text()?;
    let stage = tempfile::tempdir_in(root)?;
    let work = stage.path();
    let installer = FileSpec {
        path: work.join("installer.jar"),
        url,
        hash: Some(hash.trim().to_owned()),
        size: None,
    };
    installer.fetch(http, work)?;
    let id = &loader.game;
    // Early Forge releases bundled the universal jar and profile instead of processors.
    {
        let mut archive = zip::ZipArchive::new(fs::File::open(&installer.path)?)?;
        let meta: Value = serde_json::from_reader(archive.by_name("install_profile.json")?)?;
        if let Some(profile) = meta.get("versionInfo") {
            ensure!(profile["inheritsFrom"] == *id, "Forge 安装包与游戏版本不符");
            let install = &meta["install"];
            let file = string_field(install, "filePath")?;
            let library = maven_path(string_field(install, "path")?, None)?;
            let path = root.join("libraries").join(relative_path(&library)?);
            safe_parent(root, &path)?;
            if !path.exists() {
                let mut temp = NamedTempFile::new_in(path.parent().unwrap())?;
                std::io::copy(&mut archive.by_name(file)?, &mut temp)?;
                temp.persist_noclobber(&path)?;
            }
            return Ok(profile.clone());
        }
        ensure!(meta["minecraft"] == *id, "加载器安装包与游戏版本不符");
    }
    let versions = work.join("versions");
    let target = versions.join(id);
    fs::create_dir_all(&target)?;
    for ext in ["json", "jar"] {
        let name = format!("{id}.{ext}");
        fs::copy(
            root.join("versions").join(id).join(&name),
            target.join(name),
        )?;
    }
    fs::write(work.join("launcher_profiles.json"), r#"{"profiles":{}}"#)?;
    ensure!(
        report(format!("运行 {} 官方安装程序…", loader.name)),
        "任务已取消"
    );
    let mut cmd = std::process::Command::new(java);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut process = cmd
        .current_dir(work)
        .args([
            "-Djava.awt.headless=true",
            "-jar",
            "installer.jar",
            "--installClient",
        ])
        .arg(work)
        .spawn()?;
    let status = loop {
        if let Some(status) = process.try_wait()? {
            break status;
        }
        if !report(format!("正在安装 {}…", loader.name)) {
            let _ = process.kill();
            let _ = process.wait();
            bail!("安装已取消")
        }
        thread::sleep(std::time::Duration::from_millis(700));
    };
    ensure!(status.success(), "{} 安装器退出：{status}", loader.name);
    for entry in fs::read_dir(versions)? {
        let folder = entry?.path();
        if folder == target {
            continue;
        }
        let name = folder
            .file_name()
            .context("未找到加载器目录")?
            .to_string_lossy();
        let data: Value = serde_json::from_slice(&fs::read(folder.join(format!("{name}.json")))?)?;
        if data["inheritsFrom"] == *id {
            import_libraries(root, &work.join("libraries"), &root.join("libraries"))?;
            return Ok(data);
        }
    }
    bail!("安装器没有生成匹配的游戏版本")
}
fn import_libraries(root: &Path, src: &Path, dst: &Path) -> Result<()> {
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            import_libraries(root, &entry.path(), &path)?
        } else if entry.file_type()?.is_file() && !path.exists() {
            safe_parent(root, &path)?;
            fs::rename(entry.path(), path)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn game(id: &str, kind: &str) -> Game {
        Game {
            id: id.into(),
            kind: kind.into(),
            date: String::new(),
            sha1: String::new(),
            url: String::new(),
        }
    }
    #[test]
    fn categories_are_disjoint() {
        for (id, kind, index) in [
            ("1.20.1", "release", 0),
            ("22w13a", "snapshot", 1),
            ("b1.7", "old_beta", 2),
            ("24w14potato", "snapshot", 3),
            ("3D Shareware v1.34", "snapshot", 3),
        ] {
            assert_eq!(game(id, kind).category(), index)
        }
    }
    #[test]
    fn exact_loader_target() {
        assert!(neo_matches("1.21.1", "21.1.42"));
        assert!(neo_matches("1.21", "21.0.4-beta"));
        assert!(neo_matches("26.1.2", "26.1.2.45"));
        assert!(!neo_matches("1.21.1", "21.10.42"));
        assert!(!neo_matches("1.21.1", "21.1.1+snapshot-1"));
        assert!(!neo_matches("1.21-pre1", "21.0.4"));
    }
    #[test]
    fn repair_uses_verified_local_files_and_protects_existing_profile() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let bytes = b"base game";
        let hash = sha1(&bytes[..])?;
        let profile = json!({"id":"base","mainClass":"Fixture","libraries":[],"downloads":{"client":{"sha1":hash,"size":bytes.len()}}});
        write_profile(root, "base", &profile)?;
        ensure!(write_profile(root, "base", &json!({"id":"changed"})).is_err());
        fs::write(root.join("versions/base/base.jar"), bytes)?;
        write_profile(root, "child", &json!({"inheritsFrom":"base","id":"child"}))?;
        assert_eq!(repair(root, "child", &|_| true)?, 0);
        let path = root.join("versions/base/base.jar");
        fs::write(&path, b"bad bytes")?;
        assert!(repair(root, "child", &|_| true).is_err());
        assert_eq!(fs::read(path)?, b"bad bytes");
        assert!(
            library_files(
                root,
                &json!({"libraries":[{"downloads":{"artifact":{"path":"../x.jar"}}}]})
            )
            .is_err()
        );
        Ok(())
    }
    #[test]
    #[ignore = "needs public metadata endpoints"]
    fn live_catalog() -> Result<()> {
        let games = games()?;
        let game = games.iter().find(|g| g.id == "1.20.1").unwrap();
        let (list, notice) = loaders(game)?;
        for name in ["Fabric", "Forge"] {
            ensure!(
                list.iter().any(|l| l.name == name),
                "missing {name}: {notice}"
            )
        }
        Ok(())
    }
}
