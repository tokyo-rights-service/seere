//! The website and the application share one stable release. Never execute
//! URLs supplied by a server. Only an authenticated full package can be staged.
use anyhow::{Context, Result, ensure};
use ring::signature;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const FEED: &str = "https://seere.rights.tokyo/updates/stable.json";
const KEY: Option<&str> = option_env!("SEERE_UPDATE_PUBLIC_KEY");
const VERSION: &str = env!("CARGO_PKG_VERSION");
const TARGETS: [(&str, &str); 3] = [
    ("windows-x64", "win-x64-stable"),
    ("windows-arm64", "win-arm64-stable"),
    ("macos-arm64", "osx-arm64-stable"),
];

pub fn data_dir() -> Option<PathBuf> {
    let root = if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
    } else if cfg!(target_os = "macos") {
        std::env::home_dir()?.join("Library/Application Support")
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::home_dir().map(|d| d.join(".config")))?
    };
    root.is_absolute().then(|| root.join("seere-settings"))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Check {
    Pending,
    Current,
    Available(Release),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileInfo {
    file: String,
    sha256: String,
    size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    file: String,
    sha256: String,
    size: u64,
    package: FileInfo,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    schema: u8,
    status: String,
    pub version: String,
    pub notes: String,
    expires: u64,
    assets: BTreeMap<String, Asset>,
}

fn version(s: &str) -> Result<[u32; 3]> {
    let mut parts = s.split('.');
    let mut result = [0; 3];
    for n in &mut result {
        let part = parts.next().context("版番号が不正です")?;
        *n = part.parse()?;
        ensure!(n.to_string() == part, "版番号が不正です");
    }
    ensure!(parts.next().is_none(), "版番号が不正です");
    Ok(result)
}

fn valid_file(size: u64, hash: &str) -> bool {
    (1..=1024 * 1024 * 1024).contains(&size)
        && hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn parse(bytes: &[u8], key: Option<&str>, now: u64, current: &str) -> Result<Check> {
    let mut json: serde_json::Value = serde_json::from_slice(bytes)?;
    ensure!(json["schema"] == 1, "更新情報の形式が異なります");
    match json["status"].as_str() {
        Some("pending" | "paused") => return Ok(Check::Pending),
        Some("active") => (),
        _ => anyhow::bail!("更新情報が不正です"),
    }
    let sig = json
        .as_object_mut()
        .unwrap()
        .remove("signature")
        .context("署名がありません")?;
    let sig = hex::decode(sig.as_str().context("署名の形式が不正です")?)?;
    ensure!(sig.len() == 64, "署名の形式が不正です");
    if let Some(key) = key {
        let pk = hex::decode(key)?;
        json.sort_all_objects();
        signature::UnparsedPublicKey::new(&signature::ED25519, pk)
            .verify(&serde_json::to_vec(&json)?, &sig)
            .map_err(|_| anyhow::anyhow!("更新情報の署名を確認できません"))?;
    }
    // A source build without a key can only point to the fixed website.
    let r: Release = serde_json::from_value(json)?;
    ensure!(
        r.expires > now && r.assets.len() == TARGETS.len() && r.notes.len() <= 4096,
        "更新情報が期限切れまたは不完全です"
    );
    let offered = version(&r.version)?;
    for (target, channel) in TARGETS {
        let asset = r.assets.get(target).context("配布物が揃っていません")?;
        let ending = if target.starts_with("windows") {
            "-setup.exe"
        } else {
            ".dmg"
        };
        let package = &asset.package;
        ensure!(
            asset.file == format!("seere-{}-{}{}", r.version, target, ending)
                && valid_file(asset.size, &asset.sha256)
                && package.file == format!("seere-{}-{}-full.nupkg", r.version, channel)
                && valid_file(package.size, &package.sha256),
            "配布物の情報が一致しません"
        );
    }
    Ok(if offered > version(current)? {
        Check::Available(r)
    } else {
        Check::Current
    })
}

fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

fn agent(timeout: u64, redirects: u32) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(redirects)
        .timeout_global(Some(Duration::from_secs(timeout)))
        .build()
        .into()
}

pub fn check() -> Result<Check> {
    let mut response = agent(10, 0)
        .get(FEED)
        .header("Cache-Control", "no-cache")
        .call()
        .context("更新情報を取得できません。接続を確認してください。")?;
    ensure!(response.status() == 200, "更新情報を取得できません");
    let bytes = response
        .body_mut()
        .with_config()
        .limit(65536)
        .read_to_vec()?;
    parse(&bytes, KEY, now()?, VERSION)
}

#[cfg(feature = "updater")]
mod install;
#[cfg(feature = "updater")]
pub use install::{Prepared, apply, can_apply, init, prepare, recheck};

#[cfg(not(feature = "updater"))]
mod manual {
    use super::*;
    pub fn init() {}
    pub fn can_apply() -> bool {
        false
    }
    pub struct Prepared(());
    pub fn prepare(_: &Release) -> Result<Prepared> {
        anyhow::bail!("公式サイトから更新してください")
    }
    pub fn recheck(p: &Prepared, _: &Release) -> Result<()> {
        let _ = p;
        anyhow::bail!("手動で更新してください")
    }
    pub fn apply(p: Prepared) -> Result<()> {
        let _ = p;
        anyhow::bail!("手動で更新してください")
    }
}
#[cfg(not(feature = "updater"))]
pub use manual::*;

#[cfg(test)]
mod tests;
