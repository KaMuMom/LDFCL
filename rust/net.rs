use anyhow::Result;
use reqwest::blocking::Client;
use std::time::Duration;
pub fn client() -> Result<Client> {
    Ok(Client::builder()
        .https_only(true)
        .user_agent(concat!("LDFCL/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(150))
        .build()?)
}
