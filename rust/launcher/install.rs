//! All network and disk work runs off the UI thread.
use super::{
    artifacts::{maven_path, relative_path},
    metadata::{OS_NAME, load_version, permitted, valid_segment},
    string_field,
};
use anyhow::{Context, Result, bail, ensure};
use reqwest::blocking::Client;
use serde_json::{Value, json};
use sha1_smol::Sha1;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    thread,
};
use tempfile::NamedTempFile;
type Report<'a> = &'a dyn Fn(String) -> bool;
mod catalog;
mod graphics;
pub use catalog::*;
pub use graphics::*;

fn sha1(mut reader: impl Read) -> Result<String> {
    let mut hash = Sha1::new();
    let mut buf = [0; 65536];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.digest().to_string())
}
fn safe_parent(root: &Path, path: &Path) -> Result<()> {
    let parent = path.parent().context("无效的目标路径")?;
    let mut dir = root.to_owned();
    for part in parent.strip_prefix(root)?.components() {
        ensure!(
            matches!(part, std::path::Component::Normal(_)),
            "非法目标路径"
        );
        dir.push(part);
        ensure!(
            !dir.is_symlink(),
            "目标目录不能是符号链接：{}",
            dir.display()
        );
    }
    fs::create_dir_all(parent)?;
    ensure!(
        parent.canonicalize()?.starts_with(root.canonicalize()?),
        "目标超出游戏目录"
    );
    Ok(())
}
struct FileSpec {
    path: PathBuf,
    url: String,
    hash: Option<String>,
    size: Option<u64>,
}
impl FileSpec {
    fn new(path: PathBuf, info: &Value) -> Self {
        Self {
            path,
            url: info["url"].as_str().unwrap_or_default().into(),
            hash: info["sha1"].as_str().map(String::from),
            size: info["size"].as_u64(),
        }
    }
    fn valid(&self, path: &Path) -> Result<bool> {
        if !path.is_file() || path.is_symlink() {
            return Ok(false);
        }
        let len = fs::metadata(path)?.len();
        if self.size.map_or(len == 0, |s| len != s) {
            return Ok(false);
        }
        Ok(match &self.hash {
            Some(h) => sha1(fs::File::open(path)?)?.eq_ignore_ascii_case(h),
            None => true,
        })
    }
    fn fetch(&self, http: &Client, root: &Path) -> Result<bool> {
        if self.valid(&self.path)? {
            return Ok(false);
        }
        let url =
            reqwest::Url::parse(&self.url).context("缺少有效下载地址，请重新安装对应加载器")?;
        ensure!(
            matches!(
                url.host_str(),
                Some(
                    "piston-data.mojang.com"
                        | "piston-meta.mojang.com"
                        | "launchermeta.mojang.com"
                        | "launcher.mojang.com"
                        | "libraries.minecraft.net"
                        | "resources.download.minecraft.net"
                        | "maven.fabricmc.net"
                        | "maven.minecraftforge.net"
                        | "maven.neoforged.net"
                        | "bmclapi2.bangbang93.com"
                        | "repo.maven.apache.org"
                )
            ),
            "不支持的下载源：{url}"
        );
        safe_parent(root, &self.path)?;
        let mut temp = NamedTempFile::new_in(self.path.parent().unwrap())?;
        http.get(url)
            .send()?
            .error_for_status()?
            .copy_to(&mut temp)?;
        temp.flush()?;
        ensure!(self.valid(temp.path())?, "下载内容校验失败");
        temp.persist(&self.path)?;
        Ok(true)
    }
}
fn batch(
    http: &Client,
    root: &Path,
    files: Vec<FileSpec>,
    report: Report,
    label: &str,
) -> Result<usize> {
    let mut count = 0;
    let total = files.len();
    let mut iter = files.into_iter();
    thread::scope(|scope| -> Result<()> {
        let (tx, rx) = std::sync::mpsc::channel();
        let (queue, jobs) = async_channel::unbounded::<FileSpec>();
        for _ in 0..6 {
            let tx = tx.clone();
            let jobs = jobs.clone();
            scope.spawn(move || {
                while let Ok(job) = jobs.recv_blocking() {
                    let result = job
                        .fetch(http, root)
                        .with_context(|| format!("无法修复 {}", job.path.display()));
                    if tx.send(result).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);
        for i in 0..total {
            if i % 25 == 0 || i + 1 == total {
                ensure!(
                    report(format!("{label}  ·  {} / {total}", i + 1)),
                    "任务已取消"
                )
            }
            if i == 0 {
                for file in iter.by_ref().take(6) {
                    queue.send_blocking(file).unwrap()
                }
            }
            count += usize::from(rx.recv()??);
            if let Some(file) = iter.next() {
                queue.send_blocking(file).unwrap()
            }
        }
        Ok(())
    })?;
    Ok(count)
}
fn library_files(root: &Path, version: &Value) -> Result<Vec<FileSpec>> {
    let mut files = vec![];
    for lib in version["libraries"].as_array().context("缺少依赖清单")? {
        if !permitted(lib)? {
            continue;
        }
        let classifier = lib["natives"][OS_NAME]
            .as_str()
            .map(|v| v.replace("${arch}", &usize::BITS.to_string()));
        for native in std::iter::once(None).chain(classifier.as_deref().map(Some)) {
            let (path, info) = if let Some(d) = lib.get("downloads") {
                let item = match native {
                    Some(k) => &d["classifiers"][k],
                    None => {
                        let Some(item) = d.get("artifact") else {
                            continue;
                        };
                        item
                    }
                };
                (string_field(item, "path")?.to_owned(), item.clone())
            } else {
                let path = maven_path(string_field(lib, "name")?, native)?;
                let base = lib["url"]
                    .as_str()
                    .unwrap_or("https://libraries.minecraft.net")
                    .trim_end_matches('/');
                let mut info = lib.clone();
                info["url"] = json!(format!("{base}/{path}"));
                (path, info)
            };
            files.push(FileSpec::new(
                root.join("libraries").join(relative_path(&path)?),
                &info,
            ));
        }
    }
    Ok(files)
}
pub fn repair(root: &Path, id: &str, report: Report) -> Result<usize> {
    let http = crate::net::client()?;
    let local = load_version(root, id)?;
    let v = &local.metadata;
    let mut files = library_files(root, v)?;
    // A custom child can supply a patched client without declaring its own downloads.
    // Never replace it with the inherited vanilla client.
    let child_jar = root.join("versions").join(id).join(format!("{id}.jar"));
    let custom_client = local.jar == child_jar
        && local.jar.is_file()
        && v.get("inheritsFrom").is_some()
        && super::metadata::read_json(&child_jar.with_extension("json"))?["downloads"]
            .get("client")
            .is_none();
    if let Some(client) = v["downloads"].get("client").filter(|_| !custom_client) {
        files.push(FileSpec::new(local.jar, client));
    } else {
        ensure!(local.jar.is_file(), "客户端缺失且没有下载地址")
    }
    if let Some(info) = v["logging"]["client"].get("file") {
        let name = string_field(info, "id")?;
        ensure!(valid_segment(name), "无效日志配置");
        files.push(FileSpec::new(
            root.join("assets/log_configs").join(name),
            info,
        ));
    }
    let mut n = batch(&http, root, files, report, "检查客户端与依赖")?;
    if let Some(info) = v.get("assetIndex") {
        let index = string_field(info, "id")?;
        ensure!(valid_segment(index), "无效资源索引");
        let file = FileSpec::new(
            root.join("assets/indexes").join(format!("{index}.json")),
            info,
        );
        n += usize::from(file.fetch(&http, root)?);
        let assets: Value = serde_json::from_slice(&fs::read(&file.path)?)?;
        let mut objects = std::collections::HashMap::new();
        let mut copies = vec![];
        for (name, item) in assets["objects"].as_object().context("无效资源索引")? {
            let hash = string_field(item, "hash")?;
            ensure!(
                hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
                "非法资源哈希"
            );
            let suffix = format!("{}/{hash}", &hash[..2]);
            let path = root.join("assets/objects").join(&suffix);
            for (flag, dir) in [
                ("virtual", root.join("assets/virtual").join(index)),
                ("map_to_resources", root.join("resources")),
            ] {
                if assets[flag] == true {
                    copies.push((path.clone(), dir.join(relative_path(name)?), hash))
                }
            }
            objects.entry(hash).or_insert(FileSpec {
                path,
                url: format!("https://resources.download.minecraft.net/{suffix}"),
                hash: Some(hash.into()),
                size: item["size"].as_u64(),
            });
        }
        n += batch(
            &http,
            root,
            objects.into_values().collect(),
            report,
            "检查游戏资源",
        )?;
        for (src, dst, hash) in copies {
            if dst.is_file() && sha1(fs::File::open(&dst)?)? == hash {
                continue;
            }
            safe_parent(root, &dst)?;
            let mut temp = NamedTempFile::new_in(dst.parent().unwrap())?;
            std::io::copy(&mut fs::File::open(src)?, &mut temp)?;
            temp.persist(dst)?;
            n += 1;
        }
    }
    Ok(n)
}

pub fn java(root: &Path, major: u32, report: Report) -> Result<PathBuf> {
    let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "windows-x64",
        ("windows", "aarch64") => "windows-arm64",
        ("windows", "x86") => "windows-x86",
        ("linux", "x86_64") => "linux",
        _ => bail!("此平台请手动添加 Java"),
    };
    let http = crate::net::client()?;
    let all:Value=http.get("https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json").send()?.error_for_status()?.json()?;
    let component = match major {
        8 => "jre-legacy",
        16 => "java-runtime-alpha",
        17 => "java-runtime-gamma",
        21 => "java-runtime-delta",
        25 => "java-runtime-epsilon",
        _ => bail!("暂无 Java {major}，请手动添加"),
    };
    let dir = root
        .join("runtime")
        .join(format!("ldfcl-{major}-{platform}"));
    let manifest = FileSpec::new(
        dir.join("manifest.json"),
        &all[platform][component][0]["manifest"],
    );
    ensure!(manifest.hash.is_some(), "官方暂未提供当前平台所需 Java");
    manifest.fetch(&http, root)?;
    let data: Value = serde_json::from_slice(&fs::read(&manifest.path)?)?;
    let mut files = vec![];
    let mut executable = vec![];
    let mut links = vec![];
    for (name, item) in data["files"].as_object().context("无效 Java 清单")? {
        let path = dir.join(relative_path(name)?);
        if item["type"] == "link" {
            links.push((path.clone(), string_field(item, "target")?));
        }
        if item["type"] == "directory" {
            safe_parent(root, &path.join("entry"))?;
        }
        if item["type"] == "file" {
            let spec = FileSpec::new(path.clone(), &item["downloads"]["raw"]);
            ensure!(spec.hash.is_some(), "缺少 Java 文件校验值");
            files.push(spec);
            if item["executable"] == true {
                executable.push(path)
            }
        }
    }
    batch(&http, root, files, report, "安装 Java")?;
    for (path, target) in links {
        safe_parent(root, &path)?;
        let source = path.parent().unwrap().join(target).canonicalize()?;
        ensure!(
            source.starts_with(dir.canonicalize()?) && source.is_file(),
            "Java 清单链接不合法"
        );
        let mut tmp = NamedTempFile::new_in(path.parent().unwrap())?;
        std::io::copy(&mut fs::File::open(source)?, &mut tmp)?;
        tmp.persist(path)?;
    }
    #[cfg(unix)]
    for path in executable {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))?
    }
    let java = dir.join(if cfg!(windows) {
        "bin/java.exe"
    } else {
        "bin/java"
    });
    ensure!(java.is_file(), "Java 安装不完整");
    Ok(java)
}

#[test]
#[ignore = "downloads the official Java 21 runtime"]
fn live_java_install() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let java = java(dir.path(), 21, &|_| true)?;
    let detected = crate::java::identify_java_runtime(&java).context("Java runtime not found")?;
    ensure!(detected.major == 21 && detected.compatible);
    Ok(())
}
