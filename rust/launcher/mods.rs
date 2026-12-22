use super::{
    GameLayout,
    metadata::{load_version, read_json, uses_instance_directory, valid_segment},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha512};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Default)]
pub struct Target {
    pub dir: PathBuf,
    pub isolated: bool,
    pub game: String,
    pub loader: Option<&'static str>,
}
pub fn target(root: &Path, id: &str, layout: GameLayout) -> Result<Target> {
    let local = load_version(root, id)?;
    let folder = root.join("versions").join(id);
    let isolated = uses_instance_directory(&folder, layout);
    let dir = if isolated { &folder } else { root }.join("mods");
    let libs = local.metadata["libraries"]
        .as_array()
        .context("无法识别加载器")?;
    let loader = [
        ("neoforge", "net.neoforged:"),
        ("fabric", "net.fabricmc:fabric-loader:"),
        ("forge", "net.minecraftforge:"),
        ("quilt", "org.quiltmc:quilt-loader:"),
        ("liteloader", "com.mumfrey:liteloader:"),
    ]
    .into_iter()
    .find(|(_, prefix)| {
        libs.iter()
            .any(|l| l["name"].as_str().is_some_and(|v| v.starts_with(prefix)))
    })
    .map(|(name, _)| name);
    let mut game = id.to_owned();
    for _ in 0..32 {
        let meta = read_json(
            &root
                .join("versions")
                .join(&game)
                .join(format!("{game}.json")),
        )?;
        if let Some(parent) = meta["inheritsFrom"].as_str() {
            ensure!(valid_segment(parent));
            game = parent.into()
        } else {
            game = meta["clientVersion"]
                .as_str()
                .or_else(|| meta["jar"].as_str())
                .or_else(|| meta["id"].as_str())
                .unwrap_or(&game)
                .into();
            break;
        }
    }
    Ok(Target {
        dir,
        isolated,
        loader,
        game,
    })
}
fn check_name(name: &str) -> Result<()> {
    ensure!(
        valid_segment(name)
            && name
                .trim_end_matches(".disabled")
                .to_ascii_lowercase()
                .ends_with(".jar"),
        "无效的 Mod 文件名"
    );
    Ok(())
}
pub fn list(dir: &Path) -> Result<Vec<String>> {
    if !dir.try_exists()? {
        return Ok(vec![]);
    }
    let mut names = vec![];
    for entry in fs::read_dir(dir)? {
        let e = entry?;
        if e.file_type()?.is_file()
            && let Ok(name) = e.file_name().into_string()
            && check_name(&name).is_ok()
        {
            names.push(name)
        }
    }
    names.sort_by_key(|s| s.to_ascii_lowercase());
    Ok(names)
}
pub fn modify(dir: &Path, name: &str, remove: bool) -> Result<()> {
    check_name(name)?;
    let path = dir.join(name);
    ensure!(path.symlink_metadata()?.is_file(), "Mod 文件已变化，请刷新");
    if remove {
        fs::remove_file(path)?
    } else {
        let target = dir.join(
            name.strip_suffix(".disabled")
                .map(str::to_string)
                .unwrap_or_else(|| format!("{name}.disabled")),
        );
        ensure!(
            fs::symlink_metadata(&target).is_err(),
            "目标文件已存在，未覆盖"
        );
        fs::rename(path, target)?
    }
    Ok(())
}
fn save(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    check_name(name)?;
    ensure!(name.to_lowercase().ends_with(".jar"), "仅支持 JAR 文件");
    zip::ZipArchive::new(std::io::Cursor::new(bytes)).context("不是有效的 JAR 文件")?;
    fs::create_dir_all(dir)?;
    ensure!(
        !dir.join(format!("{name}.disabled")).exists(),
        "存在已停用的同名 Mod"
    );
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(bytes)?;
    temp.persist_noclobber(dir.join(name))
        .context("保存失败，请检查同名文件")?;
    Ok(())
}
pub fn import(dir: &Path, path: &Path) -> Result<()> {
    save(
        dir,
        path.file_name()
            .and_then(|s| s.to_str())
            .context("无效文件名")?,
        &fs::read(path)?,
    )
}
const API: &str = "https://api.modrinth.com/v2";
#[derive(Clone)]
pub struct Project {
    pub title: String,
    id: String,
}
#[derive(Clone)]
pub struct Release {
    pub name: String,
    file: Value,
    dependencies: Vec<String>,
    target: PathBuf,
}
pub fn search(t: &Target, query: &str) -> Result<Vec<Project>> {
    let loader = t.loader.context("当前实例没有模组加载器")?;
    let facets = json!([
        ["project_type:mod"],
        [format!("categories:{loader}")],
        [format!("versions:{}", t.game)]
    ])
    .to_string();
    let data: Value = crate::net::client()?
        .get(format!("{API}/search"))
        .query(&[
            ("query", query),
            ("facets", facets.as_str()),
            ("limit", "12"),
        ])
        .send()?
        .error_for_status()?
        .json()?;
    Ok(data["hits"]
        .as_array()
        .context("无法读取 Modrinth 搜索结果")?
        .iter()
        .filter_map(|p| {
            Some(Project {
                title: p["title"].as_str()?.into(),
                id: p["project_id"].as_str()?.into(),
            })
        })
        .collect())
}
pub fn versions(t: &Target, p: &Project) -> Result<Vec<Release>> {
    let loader = t.loader.context("未识别加载器")?;
    ensure!(p.id.bytes().all(|b| b.is_ascii_alphanumeric()));
    let client = crate::net::client()?;
    let data: Vec<Value> = client
        .get(format!("{API}/project/{}/version", p.id))
        .query(&[
            ("game_versions", json!([t.game]).to_string()),
            ("loaders", json!([loader]).to_string()),
        ])
        .send()?
        .error_for_status()?
        .json()?;
    let mut out = vec![];
    for v in data {
        if !v["game_versions"]
            .as_array()
            .is_some_and(|a| a.contains(&json!(t.game)))
            || !v["loaders"]
                .as_array()
                .is_some_and(|a| a.contains(&json!(loader)))
        {
            continue;
        }
        let Some(files) = v["files"].as_array() else {
            continue;
        };
        let Some(file) = files
            .iter()
            .find(|f| f["primary"] == true)
            .or_else(|| files.first())
        else {
            continue;
        };
        let dependencies = v["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|d| d["dependency_type"] == "required")
            .map(|d| {
                d["project_id"]
                    .as_str()
                    .or_else(|| d["version_id"].as_str())
                    .or_else(|| d["file_name"].as_str())
                    .unwrap_or("未知依赖")
                    .to_owned()
            })
            .collect();
        out.push(Release {
            name: v["version_number"].as_str().unwrap_or("?").into(),
            file: file.clone(),
            dependencies,
            target: t.dir.clone(),
        })
    }
    // Resolve project IDs in one request. Offline failures leave actionable IDs.
    let ids = out
        .iter()
        .flat_map(|r| r.dependencies.iter())
        .filter(|id| id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .collect::<std::collections::BTreeSet<_>>();
    if !ids.is_empty()
        && let Ok(projects) = client
            .get(format!("{API}/projects"))
            .query(&[("ids", json!(ids).to_string())])
            .send()
            .and_then(|r| r.error_for_status()?.json::<Vec<Value>>())
    {
        for dep in out.iter_mut().flat_map(|r| r.dependencies.iter_mut()) {
            if let Some(title) = projects
                .iter()
                .find(|p| p["id"].as_str() == Some(dep.as_str()))
                .and_then(|p| p["title"].as_str())
            {
                *dep = title.to_owned()
            }
        }
    }
    Ok(out)
}
impl Release {
    pub fn prerequisites(&self) -> String {
        if self.dependencies.is_empty() {
            String::new()
        } else {
            format!("请手动核对并补全前置 Mod：{}", self.dependencies.join("、"))
        }
    }
    pub fn install(&self) -> Result<()> {
        let url = self.file["url"].as_str().context("缺少下载地址")?;
        ensure!(url.starts_with("https://cdn.modrinth.com/"), "下载来源异常");
        let bytes = crate::net::client()?
            .get(url)
            .send()?
            .error_for_status()?
            .bytes()?;
        ensure!(
            self.file["hashes"]["sha512"] == format!("{:x}", Sha512::digest(&bytes)),
            "Mod 校验失败"
        );
        save(
            &self.target,
            self.file["filename"].as_str().context("缺少文件名")?,
            &bytes,
        )
    }
}
#[test]
fn toggle_and_delete() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::write(root.join("a.jar"), "fixture")?;
    modify(root, "a.jar", false)?;
    assert_eq!(list(root)?, ["a.jar.disabled"]);
    modify(root, "a.jar.disabled", false)?;
    assert!(modify(root, "../a.jar", true).is_err());
    modify(root, "a.jar", true)?;
    assert!(list(root)?.is_empty());
    Ok(())
}

#[test]
fn mods_respect_instance_and_shared_layout() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    for (id, v) in [
        ("1.20.1", json!({"id":"1.20.1","libraries":[]})),
        (
            "custom",
            json!({"id":"custom","inheritsFrom":"1.20.1","libraries":[{"name":"net.neoforged:neoforge:20.4.0"}]}),
        ),
    ] {
        let folder = root.join("versions").join(id);
        fs::create_dir_all(&folder)?;
        fs::write(folder.join(format!("{id}.json")), v.to_string())?;
    }
    let isolated = target(root, "custom", GameLayout::Isolated)?;
    assert_eq!(isolated.game, "1.20.1");
    assert_eq!(isolated.loader, Some("neoforge"));
    assert_eq!(isolated.dir, root.join("versions/custom/mods"));
    assert_eq!(
        target(root, "custom", GameLayout::Shared)?.dir,
        root.join("mods")
    );
    Ok(())
}
