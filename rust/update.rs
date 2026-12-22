use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::Path,
    time::Duration,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const NOTES: &str = include_str!(concat!("../releases/", env!("CARGO_PKG_VERSION"), ".md"));
pub const RELEASES: &str = "https://github.com/KaMuMom/LDFCL/releases";
pub const BETA: bool = match option_env!("RELEASE_TAG") {
    Some(tag) => matches!(tag.as_bytes(), [b'b', b'e', b't', b'a', ..]),
    None => false,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Stable,
    Beta,
}
impl Default for Channel {
    fn default() -> Self {
        if BETA { Self::Beta } else { Self::Stable }
    }
}
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Update {
    pub tag: String,
    url: String,
    digest: String,
    size: u64,
}
const MAX_SIZE: u64 = 256 * 1024 * 1024;

fn select(
    releases: Vec<Release>,
    channel: Channel,
    current: Version,
    beta: bool,
) -> Result<Option<Update>> {
    let best = releases
        .into_iter()
        .filter(|r| !r.draft && r.prerelease == (channel == Channel::Beta))
        .filter_map(|r| {
            let tag = &r.tag_name;
            let v = Version::parse(
                tag.strip_prefix("beta")
                    .or_else(|| tag.strip_prefix('v'))
                    .unwrap_or(tag),
            )
            .ok()?;
            if !v.build.is_empty() || !(v > current || (v == current && beta && !r.prerelease)) {
                return None;
            }
            Some((v, r))
        })
        .max_by(|a, b| a.0.cmp(&b.0));
    let Some((_, release)) = best else {
        return Ok(None);
    };
    let tag = release.tag_name;
    let name = format!("LDFCL-{tag}-Windows-x64-Setup.exe");
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == name)
        .context("新版缺少 Windows x64 安装包，请查看 GitHub")?;
    let digest = asset
        .digest
        .as_deref()
        .and_then(|s| s.strip_prefix("sha256:"))
        .context("缺少 GitHub SHA-256 校验值")?;
    ensure!(
        digest.len() == 64
            && digest.bytes().all(|b| b.is_ascii_hexdigit())
            && (1..=MAX_SIZE).contains(&asset.size),
        "安装包信息异常"
    );
    Ok(Some(Update {
        url: format!("{RELEASES}/download/{tag}/{name}"),
        tag,
        digest: digest.to_ascii_lowercase(),
        size: asset.size,
    }))
}
pub fn check(channel: Channel) -> Result<Option<Update>> {
    let client = crate::net::client()?;
    let mut releases = vec![];
    for page in 1..=10 {
        let base = "https://api.github.com/repos/KaMuMom/LDFCL/releases?per_page=100";
        let url = if page == 1 {
            base.to_owned()
        } else {
            format!("{base}&page={page}")
        };
        let list: Vec<Release> = client
            .get(url)
            .timeout(Duration::from_secs(15))
            .send()?
            .error_for_status()?
            .json()?;
        let done = list.len() < 100;
        releases.extend(list);
        if done {
            break;
        }
    }
    select(releases, channel, Version::parse(VERSION)?, BETA)
}

impl Update {
    fn verify(
        &self,
        mut source: impl Read,
        mut output: impl Write,
        report: &dyn Fn(String) -> bool,
    ) -> Result<()> {
        let mut hash = Sha256::new();
        let mut buf = [0u8; 65536];
        let mut received = 0;
        let mut last = 0;
        loop {
            let n = source.read(&mut buf)?;
            if n == 0 {
                break;
            }
            received += n as u64;
            ensure!(received <= self.size, "安装包超出预期大小");
            output.write_all(&buf[..n])?;
            hash.update(&buf[..n]);
            let pct = received * 100 / self.size;
            if pct > last {
                ensure!(
                    report(format!("正在下载 {} · {pct}%", self.tag)),
                    "已取消更新"
                );
                last = pct;
            }
        }
        ensure!(
            received == self.size && format!("{:x}", hash.finalize()) == self.digest,
            "安装包校验失败，未修改当前版本"
        );
        Ok(())
    }
    pub fn download(&self, report: &dyn Fn(String) -> bool) -> Result<tempfile::NamedTempFile> {
        ensure!(
            cfg!(all(windows, target_arch = "x86_64")),
            "自动安装仅支持 Windows x64"
        );
        let root = std::env::current_exe()?;
        ensure!(
            root.file_name() == Some(std::ffi::OsStr::new("LDFCL.exe")),
            "请从安装目录运行 LDFCL.exe"
        );
        let dir = root
            .parent()
            .context("安装目录不可用")?
            .join("cache/updates");
        std::fs::create_dir_all(&dir)?;
        let mut file = tempfile::Builder::new()
            .prefix("LDFCL-")
            .suffix(".exe")
            .tempfile_in(dir)?;
        let response = crate::net::client()?
            .get(&self.url)
            .send()?
            .error_for_status()?;
        self.verify(response, &mut file, report)?;
        file.as_file().sync_all()?;
        ensure!(report("已通过 SHA-256 校验".into()), "已取消更新");
        Ok(file)
    }
}

pub fn install(file: tempfile::NamedTempFile) -> Result<()> {
    let exe = std::env::current_exe()?;
    let root = exe.parent().context("安装目录不可用")?;
    let mut dir = std::ffi::OsString::from("/DIR=");
    dir.push(root);
    let path = file.into_temp_path();
    std::process::Command::new(&path)
        .current_dir(root)
        .args(["/SILENT", "/NORESTART", "/NOCLOSEAPPLICATIONS", "/SP-"])
        .arg(dir)
        .arg(format!("/LDFCLUPDATE={}", std::process::id()))
        .spawn()
        .context("启动更新程序失败")?;
    // Windows holds the image open. Remove the finished setup on next startup.
    let _ = path.keep();
    Ok(())
}

pub fn cleanup(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root.join("cache/updates")) else {
        return;
    };
    for item in entries.flatten() {
        let name = item.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("LDFCL-")
            && name.ends_with(".exe")
            && name.len() == 16
            && item
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 300)
        {
            let _ = std::fs::remove_file(item.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn release(tag: &str, prerelease: bool) -> Release {
        Release {
            tag_name: tag.into(),
            prerelease,
            draft: false,
            assets: vec![Asset {
                name: format!("LDFCL-{tag}-Windows-x64-Setup.exe"),
                size: 3,
                digest: Some(format!("sha256:{:x}", Sha256::digest(b"abc"))),
            }],
        }
    }
    #[test]
    fn channels_use_github_flags_and_numeric_versions() -> Result<()> {
        let mut draft = release("v10.0.0", false);
        draft.draft = true;
        let r = select(
            vec![
                release("v1.10.0", false),
                draft,
                release("v1.9.0", false),
                release("v2.0.0", true),
            ],
            Channel::Stable,
            Version::new(1, 2, 0),
            false,
        )?
        .unwrap();
        assert_eq!(r.tag, "v1.10.0");
        let beta = select(
            vec![release("v2.0.0", true), release("v3.0.0", false)],
            Channel::Beta,
            Version::new(1, 2, 0),
            false,
        )?
        .unwrap();
        assert_eq!(beta.tag, "v2.0.0");
        Ok(())
    }
    #[test]
    fn never_downgrade_or_reinstall_same_release() -> Result<()> {
        for (tag, channel) in [
            ("v1.2.0", Channel::Stable),
            ("beta1.2.0", Channel::Beta),
            ("v1.1.0", Channel::Stable),
        ] {
            assert!(
                select(
                    vec![release(tag, channel == Channel::Beta)],
                    channel,
                    Version::new(1, 2, 0),
                    false
                )?
                .is_none()
            );
        }
        assert!(
            select(
                vec![release("v1.2.0", false)],
                Channel::Stable,
                Version::new(1, 2, 0),
                true
            )?
            .is_some()
        );
        Ok(())
    }
    #[test]
    fn require_matching_asset_and_digest() {
        let mut r = release("v2.0.0", false);
        r.assets[0].digest = None;
        let mut wrong = release("v2.0.1", false);
        wrong.assets[0].name = "other.exe".into();
        for invalid in [r, wrong] {
            assert!(select(vec![invalid], Channel::Stable, Version::new(1, 2, 0), false).is_err());
        }
    }
    #[test]
    fn reject_corrupt_truncated_oversized_and_cancelled_downloads() -> Result<()> {
        let next = select(
            vec![release("v2.0.0", false)],
            Channel::Stable,
            Version::new(1, 2, 0),
            false,
        )?
        .unwrap();
        for data in ["ab", "abd", "abcd"] {
            assert!(next.verify(data.as_bytes(), Vec::new(), &|_| true).is_err());
        }
        assert!(next.verify(&b"abc"[..], Vec::new(), &|_| false).is_err());
        next.verify(&b"abc"[..], Vec::new(), &|_| true)
    }
}
