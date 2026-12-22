use anyhow::{Context, Result, bail, ensure};
use md5::{Digest, Md5};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

// Public OAuth client identifier. No client secret is required for device flow.
pub const CLIENT: &str = "2923cbc9-7d14-48c6-8308-194c8ae11e51";
const AUTH: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0";
const SCOPE: &str = "XboxLive.signin offline_access";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub name: String,
    pub uuid: String,
    pub microsoft: bool,
}
pub struct Session {
    pub account: Account,
    pub token: String,
    pub xuid: String,
}
impl Default for Account {
    fn default() -> Self {
        Self::offline("Player").unwrap()
    }
}
impl Account {
    pub fn offline(name: &str) -> Result<Self> {
        ensure!(
            (3..=16).contains(&name.len())
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "昵称需为 3–16 位英文字母、数字或下划线"
        );
        let mut bytes = Md5::digest(format!("OfflinePlayer:{name}"));
        bytes[6] = (bytes[6] & 15) | 48;
        bytes[8] = (bytes[8] & 63) | 128;
        Ok(Self {
            name: name.into(),
            uuid: format!("{bytes:x}"),
            microsoft: false,
        })
    }
    fn entry(&self) -> Result<keyring::Entry> {
        Ok(keyring::Entry::new("LDFCL.Microsoft", &self.uuid)?)
    }
    pub fn forget(&self) -> Result<()> {
        if self.microsoft {
            match self.entry()?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => (),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }
    pub fn session(&self) -> Result<Session> {
        if !self.microsoft {
            return Ok(Session {
                account: Self::offline(&self.name)?,
                token: "0".into(),
                xuid: "0".into(),
            });
        }
        let refresh = self
            .entry()?
            .get_password()
            .context("无法读取系统凭据，请重新登录")?;
        let http = crate::net::client()?;
        let oauth = http
            .post(format!("{AUTH}/token"))
            .form(&[
                ("client_id", CLIENT),
                ("grant_type", "refresh_token"),
                ("refresh_token", &refresh),
                ("scope", SCOPE),
            ])
            .send()?
            .error_for_status()
            .context("登录已过期，请重新登录")?
            .json()?;
        exchange(&http, oauth, Some(self), &|| true)
    }
}
fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .with_context(|| format!("认证响应缺少 {key}"))
}
pub enum LoginStep {
    Device { code: String, url: String },
    Verifying,
}

pub fn login(
    stop: std::sync::mpsc::Receiver<()>,
    show: impl Fn(LoginStep) -> bool,
) -> Result<Account> {
    let http = crate::net::client()?;
    let code: Value = http
        .post(format!("{AUTH}/devicecode"))
        .form(&[("client_id", CLIENT), ("scope", SCOPE)])
        .send()?
        .error_for_status()?
        .json()?;
    poll_login(http, code, stop, show)
}

fn poll_login(
    http: Client,
    code: Value,
    stop: std::sync::mpsc::Receiver<()>,
    show: impl Fn(LoginStep) -> bool,
) -> Result<Account> {
    use std::sync::mpsc::{RecvTimeoutError, TryRecvError};
    let active = || matches!(stop.try_recv(), Err(TryRecvError::Empty));
    let mut delay = code["interval"].as_u64().unwrap_or(5).clamp(1, 30);
    let start = Instant::now();
    let url = code["verification_uri"]
        .as_str()
        .filter(|u| {
            u.starts_with("https://microsoft.com/")
                || u.starts_with("https://www.microsoft.com/")
                || u.starts_with("https://login.microsoftonline.com/")
        })
        .unwrap_or("https://microsoft.com/link");
    ensure!(
        active()
            && show(LoginStep::Device {
                code: field(&code, "user_code")?.to_owned(),
                url: url.to_owned()
            }),
        "登录已取消"
    );
    let expiry = Duration::from_secs(code["expires_in"].as_u64().unwrap_or(900));
    while start.elapsed() < expiry {
        let wait = Duration::from_secs(delay).min(expiry.saturating_sub(start.elapsed()));
        ensure!(
            matches!(stop.recv_timeout(wait), Err(RecvTimeoutError::Timeout)),
            "登录已取消"
        );
        if start.elapsed() >= expiry {
            break;
        }
        let token: Value = http
            .post(format!("{AUTH}/token"))
            .form(&[
                ("client_id", CLIENT),
                ("device_code", field(&code, "device_code")?),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ])
            .send()?
            .json()?;
        match token["error"].as_str() {
            Some("authorization_pending") => continue,
            Some("slow_down") => delay += 5,
            Some(e) => bail!("微软登录未完成：{e}"),
            None => {
                ensure!(active() && show(LoginStep::Verifying), "登录已取消");
                return Ok(exchange(&http, token, None, &active)?.account);
            }
        }
    }
    bail!("设备码已过期，请重试")
}
fn exchange(
    http: &Client,
    oauth: Value,
    expected: Option<&Account>,
    active: &dyn Fn() -> bool,
) -> Result<Session> {
    let post = |url: &str, data: Value| -> Result<Value> {
        ensure!(active(), "登录已取消");
        Ok(http
            .post(url)
            .json(&data)
            .send()?
            .error_for_status()?
            .json()?)
    };
    let xbox = post(
        "https://user.auth.xboxlive.com/user/authenticate",
        json!({"Properties":{"AuthMethod":"RPS","SiteName":"user.auth.xboxlive.com","RpsTicket":format!("d={}",field(&oauth,"access_token")?)},"RelyingParty":"http://auth.xboxlive.com","TokenType":"JWT"}),
    )?;
    let xsts=post("https://xsts.auth.xboxlive.com/xsts/authorize",json!({"Properties":{"SandboxId":"RETAIL","UserTokens":[field(&xbox,"Token")?]},"RelyingParty":"rp://api.minecraftservices.com/","TokenType":"JWT"})).context("请检查 Xbox 档案及家庭权限")?;
    let claims = &xsts["DisplayClaims"]["xui"][0];
    let mc = post(
        "https://api.minecraftservices.com/authentication/login_with_xbox",
        json!({"identityToken":format!("XBL3.0 x={};{}",field(claims,"uhs")?,field(&xsts,"Token")?)}),
    )?;
    let token = field(&mc, "access_token")?.to_string();
    ensure!(active(), "登录已取消");
    let profile: Value = http
        .get("https://api.minecraftservices.com/minecraft/profile")
        .bearer_auth(&token)
        .send()?
        .error_for_status()
        .context("无法获取 Minecraft Java 版角色，请确认已购买游戏并创建角色")?
        .json()?;
    let account = Account {
        name: field(&profile, "name")?.into(),
        uuid: field(&profile, "id")?.into(),
        microsoft: true,
    };
    ensure!(
        expected.is_none_or(|a| a.uuid == account.uuid),
        "账号与保存的身份不符"
    );
    ensure!(active(), "登录已取消");
    account
        .entry()?
        .set_password(field(&oauth, "refresh_token")?)
        .context("系统凭据库不可用，无法安全保存账号")?;
    Ok(Session {
        account,
        token,
        xuid: claims["xid"].as_str().unwrap_or("0").into(),
    })
}
#[test]
fn offline_identity() {
    assert_eq!(Account::default().uuid, "a01e3843e5213998958af459800e4d11");
    assert!(Account::offline("bad name").is_err());
    assert_ne!(Account::offline("Alex").unwrap(), Account::default());
}

#[test]
fn cancelling_device_login_interrupts_poll_wait() {
    use std::sync::mpsc::channel;
    let (stop, signal) = channel();
    let (ready, prompt) = channel();
    let (done, result) = channel();
    std::thread::spawn(move || {
        let code = json!({"user_code":"DEMO","interval":30,"verification_uri":"https://microsoft.com/link"});
        let login = poll_login(crate::net::client().unwrap(), code, signal, |step| {
            ready.send(step).is_ok()
        });
        done.send(login.err().unwrap().to_string()).unwrap();
    });
    let LoginStep::Device { code, url } = prompt.recv_timeout(Duration::from_secs(5)).unwrap()
    else {
        panic!("missing device code")
    };
    assert_eq!(
        (code.as_str(), url.as_str()),
        ("DEMO", "https://microsoft.com/link")
    );
    drop(stop);
    assert_eq!(
        result.recv_timeout(Duration::from_secs(1)).unwrap(),
        "登录已取消"
    );
    assert!(prompt.try_recv().is_err());
}
