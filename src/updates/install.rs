use super::*;
use ring::digest;
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    sync::{Mutex, OnceLock},
};
use tempfile::NamedTempFile;
use velopack::{
    UpdateManager, VelopackApp, VelopackAsset,
    locator::{self, LocationContext, VelopackLocator},
    sources::NoneSource,
};

// Serialize promotion of the shared viewer lock. The gate prevents two
// viewers from dropping their shared locks at the same time.
static RUNNING: OnceLock<Mutex<File>> = OnceLock::new();

fn lock_file(dir: &Path, name: &str) -> std::io::Result<File> {
    fs::create_dir_all(dir)?;
    File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(name))
}
fn shared(dir: &Path) -> std::io::Result<File> {
    let gate = lock_file(dir, "update-gate.lock")?;
    gate.try_lock().map_err(std::io::Error::from)?;
    let f = lock_file(dir, "running.lock")?;
    f.try_lock_shared().map_err(std::io::Error::from)?;
    Ok(f)
}
fn exclusive<T>(dir: &Path, lock: &File, run: impl FnOnce() -> Result<T>) -> Result<T> {
    let gate = lock_file(dir, "update-gate.lock")?;
    gate.try_lock()?;
    lock.unlock()?;
    if lock.try_lock().is_err() {
        lock.lock_shared()?;
        anyhow::bail!("ほかの seere を終了してから再試行してください");
    }
    let result = run();
    if result.is_err() {
        lock.unlock()?;
        lock.lock_shared()?;
    }
    result
}
pub fn init() {
    VelopackApp::build().set_auto_apply_on_startup(false).run();
    if let Some(dir) = data_dir() {
        match shared(&dir) {
            Ok(f) => {
                let _ = RUNNING.set(Mutex::new(f));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                rfd::MessageDialog::new()
                    .set_title("seere")
                    .set_description(tr!(
                        "更新中です。完了後にもう一度起動してください。",
                        "An update is in progress. Open seere again when it finishes.",
                        "正在更新。完成后请重新启动 seere。",
                        "업데이트 중입니다. 완료 후 seere를 다시 시작하세요."
                    ))
                    .show();
                std::process::exit(0);
            }
            // A read-only profile must still be able to view local tables.
            Err(_) => (),
        }
    }
}
fn platform() -> Option<(&'static str, &'static str)> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::System::{
            SystemInformation::{IMAGE_FILE_MACHINE_AMD64, IMAGE_FILE_MACHINE_ARM64},
            Threading::{GetCurrentProcess, IsWow64Process2},
        };
        let (mut process, mut machine) = (0, 0);
        // SAFETY: two writable USHORTs live for the call and the pseudo-handle
        // denotes the current process. Never feed an emulated app a native update.
        if unsafe { IsWow64Process2(GetCurrentProcess(), &mut process, &mut machine) } == 0 {
            return None;
        }
        match machine {
            IMAGE_FILE_MACHINE_AMD64 if cfg!(target_arch = "x86_64") => Some(TARGETS[0]),
            IMAGE_FILE_MACHINE_ARM64 if cfg!(target_arch = "aarch64") => Some(TARGETS[1]),
            _ => None,
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        cfg!(all(target_os = "macos", target_arch = "aarch64")).then_some(TARGETS[2])
    }
}
fn installation() -> Result<(VelopackLocator, &'static str)> {
    ensure!(
        KEY.is_some_and(|k| hex::decode(k).is_ok_and(|k| k.len() == 32)) && RUNNING.get().is_some(),
        "この版は手動で更新してください"
    );
    let (target, channel) = platform().context("公式サイトで対応版を選んでください")?;
    let loc = locator::auto_locate_app_manifest(LocationContext::FromCurrentExe)?;
    ensure!(
        loc.get_manifest_id() == "seere"
            && loc.get_manifest_version().to_string() == VERSION
            && loc.get_manifest_channel() == channel
            && loc.get_update_path().is_file(),
        "インストール情報が一致しません"
    );
    #[cfg(target_os = "macos")]
    ensure!(
        !loc.get_root_dir().starts_with("/Volumes"),
        "アプリケーションにコピーしてから更新してください"
    );
    Ok((loc, target))
}

pub fn can_apply() -> bool {
    static ELIGIBLE: OnceLock<bool> = OnceLock::new();
    *ELIGIBLE.get_or_init(|| installation().is_ok())
}
pub struct Prepared {
    staged: NamedTempFile,
    release: Release,
    target: &'static str,
}

fn verify_copy(mut input: impl Read, mut output: impl Write, package: &FileInfo) -> Result<()> {
    let mut ctx = digest::Context::new(&digest::SHA256);
    let mut remaining = package.size;
    let mut buffer = [0; 64 * 1024];
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        remaining = remaining
            .checked_sub(n as u64)
            .context("更新ファイルが大きすぎます")?;
        ctx.update(&buffer[..n]);
        output.write_all(&buffer[..n])?;
    }
    ensure!(
        remaining == 0 && hex::encode(ctx.finish()) == package.sha256,
        "更新ファイルの検証に失敗しました"
    );
    Ok(())
}

pub fn prepare(r: &Release) -> Result<Prepared> {
    let (loc, target) = installation()?;
    ensure!(
        r.expires > now()? && version(&r.version)? > version(VERSION)?,
        "もう一度更新を確認してください"
    );
    let pkg = &r.assets[target].package;
    let path = loc.get_packages_dir();
    fs::create_dir_all(&path)?;
    let mut staged = NamedTempFile::new_in(path)?;
    let url = format!(
        "https://github.com/tokyo-rights-service/seere/releases/download/v{}/{}",
        r.version, pkg.file
    );
    let mut res = agent(600, 5)
        .get(&url)
        .header("Accept-Encoding", "identity")
        .call()
        .context("ダウンロードできませんでした。あとで再試行してください。")?;
    ensure!(res.status() == 200, "更新ファイルを取得できません");
    verify_copy(res.body_mut().as_reader(), &mut staged, pkg)?;
    staged.as_file().sync_all()?;
    Ok(Prepared {
        staged,
        release: r.clone(),
        target,
    })
}

pub fn recheck(p: &Prepared, r: &Release) -> Result<()> {
    ensure!(&p.release == r, "更新情報が変更されました");
    verify_copy(
        p.staged.reopen()?,
        std::io::sink(),
        &r.assets[p.target].package,
    )?;
    ensure!(
        check()? == Check::Available(r.clone()),
        "配布状況が変更されました。もう一度確認してください"
    );
    Ok(())
}

pub fn apply(p: Prepared) -> Result<()> {
    let (loc, target) = installation()?;
    ensure!(
        p.target == target && p.release.expires > now()?,
        "配布情報を再確認してください"
    );
    let lock = RUNNING
        .get()
        .context("手動で更新してください")?
        .lock()
        .map_err(|_| anyhow::anyhow!("ロックできません"))?;
    exclusive(
        &data_dir().context("設定を保存できません")?,
        &lock,
        || handoff(p, &loc),
    )
}
fn handoff(p: Prepared, loc: &VelopackLocator) -> Result<()> {
    let manager = UpdateManager::new(NoneSource {}, None, None)?;
    let pkg = &p.release.assets[p.target].package;
    let dest = loc.get_packages_dir().join(&pkg.file);
    let asset = VelopackAsset {
        PackageId: "seere".into(),
        Type: "Full".into(),
        Version: p.release.version,
        FileName: pkg.file.clone(),
        SHA256: pkg.sha256.clone(),
        Size: pkg.size,
        ..Default::default()
    };
    // Stage only after revalidation. The helper waits for a normal GUI exit
    // (including DuckDB cleanup); do not pass file paths to the new process.
    p.staged
        .persist(dest)
        .context("更新ファイルを配置できません")?;
    manager.wait_exit_then_apply_updates(&asset, false, true, Vec::<String>::new())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_viewers_prevent_install() {
        let tmp = tempfile::tempdir().unwrap();
        let a = shared(tmp.path()).unwrap();
        let b = shared(tmp.path()).unwrap();
        assert!(exclusive(tmp.path(), &a, || Ok(())).is_err());
        assert!(exclusive(tmp.path(), &b, || Ok(())).is_err());
        drop(b);
        assert!(exclusive::<()>(tmp.path(), &a, || anyhow::bail!("cancel")).is_err());
        exclusive(tmp.path(), &a, || Ok(())).unwrap();
        assert_eq!(
            shared(tmp.path()).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
    #[test]
    fn package_integrity() {
        let info = FileInfo {
            file: "a".into(),
            size: 3,
            sha256: hex::encode(digest::digest(&digest::SHA256, b"abc")),
        };
        for input in ["abc", "a", "abd", "abcd"] {
            assert_eq!(
                verify_copy(input.as_bytes(), std::io::sink(), &info).is_ok(),
                input == "abc"
            );
        }
    }
}
