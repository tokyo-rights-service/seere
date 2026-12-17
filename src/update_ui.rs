//! User-controlled update checks. Table jobs and network access run independently.
use super::{accent, muted, primary};
use crate::updates::{self, Check, Prepared, Release};
use eframe::egui::{self, Context, RichText, Ui};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, TryRecvError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const PREFS: &str = "update-checks-v1";
const RESTART: &str = "update-restart";

#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Preference {
    enabled: bool,
    last: u64,
}

fn read(dir: &Path) -> Option<Preference> {
    let text = fs::read_to_string(dir.join(PREFS)).ok()?;
    let (choice, last) = text.trim().split_once(' ')?;
    Some(Preference {
        enabled: choice.parse().ok()?,
        last: last.parse().ok()?,
    })
}

// Serialize consent changes and reserve the daily attempt before launching
// the worker, including across two simultaneous launches. Fail closed on IO errors.
fn preference(dir: &Path, choice: Option<bool>, now: u64) -> io::Result<(Preference, bool)> {
    fs::create_dir_all(dir)?;
    let lock = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("update-checks.lock"))?;
    lock.try_lock().map_err(io::Error::from)?;
    let mut pref = read(dir).unwrap_or_default();
    if let Some(choice) = choice {
        pref.enabled = choice;
    }
    let check = pref.enabled && now.saturating_sub(pref.last) >= 86_400;
    if check {
        pref.last = now;
    }
    if choice.is_some() || check {
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        writeln!(tmp, "{} {}", pref.enabled, pref.last)?;
        tmp.persist(dir.join(PREFS))?;
    }
    Ok((pref, check))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Work {
    pub tabs: usize,
    pub submitted: u64,
    pub busy: bool,
}

impl Work {
    fn permits(self, current: Work) -> bool {
        !self.busy && self == current
    }
}

enum Step {
    Check,
    Download,
    Confirm(Work),
}
enum Event {
    Checked(Check),
    Downloaded(Prepared),
    Confirmed(Prepared),
}
struct Worker {
    step: Step,
    result: mpsc::Receiver<anyhow::Result<Event>>,
}

// Keep the update result independent of the language used when it arrived.
enum Status {
    Updated,
    Unconfirmed,
    WorkerFailed,
    Pending,
    Current,
    WorkChanged,
    CheckFailed,
    DownloadFailed,
    RecheckFailed,
    Restarting,
    ApplyFailed,
    RestartCancelled,
}

impl Status {
    fn message(&self) -> String {
        match self {
            Self::Updated => trf!(
                "バージョン {VERSION} に更新しました。",
                "Updated to version {VERSION}.",
                "已更新至版本 {VERSION}。",
                "업데이트가 완료되었습니다. 현재 버전은 {VERSION}입니다."
            ),
            Self::Unconfirmed => trf!(
                "更新後の起動を確認できませんでした。現在のバージョンは {VERSION} です。",
                "Could not confirm that the updated app started. Current version: {VERSION}.",
                "无法确认更新后的应用是否已启动。当前版本为 {VERSION}。",
                "업데이트한 앱의 시작을 확인하지 못했습니다. 현재 버전은 {VERSION}입니다."
            ),
            Self::WorkerFailed => tr!(
                "更新処理を開始できませんでした。再試行してください。",
                "Could not start the update process. Please try again.",
                "无法启动更新进程。请重试。",
                "업데이트 프로세스를 시작할 수 없습니다. 다시 시도하세요."
            ).into(),
            Self::Pending => tr!(
                "正式版の公開準備中、または更新の配布を停止しています。",
                "The official release is pending or updates are paused.",
                "正式版尚未发布，或更新已暂停。",
                "정식 버전을 준비 중이거나 업데이트 배포가 중단되었습니다."
            ).into(),
            Self::Current => tr!(
                "現在のバージョンで利用できる更新はありません。",
                "No updates are available for this version.",
                "当前版本暂无可用更新。",
                "현재 버전에서 사용할 수 있는 업데이트가 없습니다."
            ).into(),
            Self::WorkChanged => tr!(
                "作業状態が変わりました。更新する場合はもう一度確認してください。",
                "Your work has changed. Check for updates again to continue.",
                "工作状态已更改。请重新检查更新后再继续。",
                "작업 상태가 변경되었습니다. 계속하려면 업데이트를 다시 확인하세요."
            ).into(),
            Self::CheckFailed => tr!(
                "更新を確認できませんでした。接続を確認し、後でもう一度お試しください。",
                "Could not check for updates. Check your connection and try again later.",
                "无法检查更新。请检查网络连接，稍后重试。",
                "업데이트를 확인할 수 없습니다. 네트워크 연결을 확인하고 나중에 다시 시도하세요."
            ).into(),
            Self::DownloadFailed => tr!(
                "更新を取得できませんでした。接続と空き容量を確認してください。",
                "Could not download the update. Check your connection and available disk space.",
                "无法下载更新。请检查网络连接和磁盘可用空间。",
                "업데이트를 다운로드할 수 없습니다. 네트워크 연결과 디스크 여유 공간을 확인하세요."
            ).into(),
            Self::RecheckFailed => tr!(
                "配布状況を再確認できないため更新を中止しました。再度、更新を確認してください。",
                "Update cancelled because availability could not be verified. Check for updates again.",
                "无法再次确认更新是否可用，已取消更新。请重新检查更新。",
                "배포 상태를 다시 확인할 수 없어 업데이트를 취소했습니다. 업데이트를 다시 확인하세요."
            ).into(),
            Self::Restarting => tr!(
                "再起動します。",
                "Restarting…",
                "正在重启…",
                "다시 시작하는 중…"
            ).into(),
            Self::ApplyFailed => tr!(
                "更新を開始できませんでした。他の seere を終了してから再度お試しください。",
                "Could not start the update. Close all other instances of seere and try again.",
                "无法开始更新。请关闭其他正在运行的 seere 后重试。",
                "업데이트를 시작하지 못했습니다. 실행 중인 다른 seere를 모두 종료하고 다시 시도하세요."
            ).into(),
            Self::RestartCancelled => tr!(
                "再起動を取り消しました。再度、更新を確認してください。",
                "Restart cancelled. Check for updates again.",
                "已取消重启。请重新检查更新。",
                "다시 시작을 취소했습니다. 업데이트를 다시 확인하세요."
            ).into(),
        }
    }
}

#[derive(Default)]
pub(super) struct Updates {
    dir: Option<PathBuf>,
    automatic: bool,
    prompt: bool,
    suppress_notice: bool,
    visible: bool,
    notify: bool,
    status: Option<Status>,
    pref_error: bool,
    release: Option<Release>,
    ready: Option<Prepared>,
    worker: Option<Worker>,
}

impl Updates {
    pub(super) fn new(ctx: &Context) -> Self {
        let mut this = Self::default();
        // Headless application tests must never inherit real user preferences.
        if cfg!(test) {
            return this;
        }
        this.dir = updates::data_dir();
        if let Some(dir) = &this.dir {
            let pref = read(dir);
            this.prompt = pref.is_none();
            this.automatic = pref.is_some_and(|p| p.enabled);
            let marker = dir.join(RESTART);
            if let Ok(expected) = fs::read_to_string(&marker) {
                let _ = fs::remove_file(marker);
                this.status = Some(if expected == VERSION {
                    Status::Updated
                } else {
                    Status::Unconfirmed
                });
                this.notify = true;
            } else if this.automatic {
                this.set_preference(ctx, None);
            }
        }
        this
    }

    fn set_preference(&mut self, ctx: &Context, choice: Option<bool>) {
        let Some(dir) = &self.dir else { return };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        match preference(dir, choice, now) {
            Ok((pref, due)) => {
                self.automatic = pref.enabled;
                self.pref_error = false;
                self.prompt = false;
                if due && self.worker.is_none() && self.release.is_none() {
                    self.check(ctx);
                }
            }
            Err(_) => self.pref_error = true,
        }
    }

    fn launch(
        &mut self,
        ctx: &Context,
        step: Step,
        run: impl FnOnce() -> anyhow::Result<Event> + Send + 'static,
    ) {
        let (tx, result) = mpsc::channel();
        let ctx = ctx.clone();
        if std::thread::Builder::new()
            .name("seere-update".into())
            .spawn(move || {
                let _ = tx.send(run());
                ctx.request_repaint();
            })
            .is_ok()
        {
            self.worker = Some(Worker { step, result });
        } else {
            self.status = Some(Status::WorkerFailed);
        }
    }

    fn check(&mut self, ctx: &Context) {
        self.release = None;
        self.ready = None;
        self.status = None;
        self.launch(ctx, Step::Check, || updates::check().map(Event::Checked));
    }

    fn poll(&mut self, ctx: &Context, work: Work) {
        let Some(worker) = &self.worker else { return };
        let result = match worker.result.try_recv() {
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(250));
                return;
            }
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("worker stopped")),
            Ok(result) => result,
        };
        let step = self.worker.take().unwrap().step;
        self.status = None;
        match result {
            Ok(Event::Checked(Check::Pending)) => {
                self.status = Some(Status::Pending);
            }
            Ok(Event::Checked(Check::Current)) => {
                self.status = Some(Status::Current);
            }
            Ok(Event::Checked(Check::Available(release))) => {
                self.release = Some(release);
                self.notify = !self.visible && !self.suppress_notice;
            }
            Ok(Event::Downloaded(prepared)) => self.ready = Some(prepared),
            Ok(Event::Confirmed(prepared)) => {
                self.ready = Some(prepared);
                if matches!(step, Step::Confirm(before) if self.visible && before.permits(work)) {
                    self.restart(ctx);
                } else {
                    self.status = Some(Status::WorkChanged);
                }
            }
            Err(_) => {
                self.status = Some(match step {
                    Step::Check => Status::CheckFailed,
                    Step::Download => Status::DownloadFailed,
                    Step::Confirm(_) => Status::RecheckFailed,
                });
                self.release = None;
                self.ready = None;
            }
        }
        ctx.request_repaint();
    }

    fn restart(&mut self, ctx: &Context) {
        let (Some(prepared), Some(release)) = (self.ready.take(), self.release.take()) else {
            return;
        };
        let marker = self.dir.as_ref().map(|d| d.join(RESTART));
        if let Some(path) = &marker {
            let _ = fs::create_dir_all(path.parent().unwrap());
            let _ = fs::write(path, &release.version);
        }
        match updates::apply(prepared) {
            Ok(()) => {
                self.status = Some(Status::Restarting);
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
            }
            Err(_) => {
                if let Some(path) = marker {
                    let _ = fs::remove_file(path);
                }
                self.status = Some(Status::ApplyFailed);
            }
        }
    }

    pub(super) fn restarting(&self) -> bool {
        matches!(self.status, Some(Status::Restarting))
    }
    pub(super) fn notification(&self) -> bool {
        self.notify
    }
    pub(super) fn visible(&self) -> bool {
        self.visible
    }

    pub(super) fn header(&mut self, ui: &mut Ui) {
        let caption = if !self.notify {
            tr!("seere について", "About seere", "关于 seere", "seere 정보")
        } else if self.release.is_some() {
            tr!(
                "新しい版があります",
                "Update available",
                "有可用更新",
                "새 버전 있음"
            )
        } else {
            tr!(
                "更新結果を見る",
                "Update result",
                "查看更新结果",
                "업데이트 결과"
            )
        };
        if ui
            .button(RichText::new(caption).color(accent(ui)))
            .on_hover_text(trf!(
                "seere {VERSION} · 更新を確認",
                "seere {VERSION} · Check for updates",
                "seere {VERSION} · 检查更新",
                "seere {VERSION} · 업데이트 확인"
            ))
            .clicked()
        {
            self.visible = true;
            self.notify = false;
        }
    }

    pub(super) fn welcome(&mut self, ctx: &Context) {
        if !self.prompt || self.visible {
            return;
        }
        egui::TopBottomPanel::bottom("update-consent").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr!(
                    "新しいバージョンのお知らせを受け取りますか？",
                    "Would you like to be notified of new versions?",
                    "是否接收新版本通知？",
                    "새 버전 알림을 받으시겠습니까?"
                ));
                if ui
                    .button(tr!(
                        "更新の設定",
                        "Update settings",
                        "更新设置",
                        "업데이트 설정"
                    ))
                    .clicked()
                {
                    self.visible = true;
                }
                if ui
                    .button(tr!(
                        "自動確認しない",
                        "Don't check automatically",
                        "不自动检查",
                        "자동 확인 안 함"
                    ))
                    .clicked()
                {
                    self.set_preference(ctx, Some(false));
                    if self.pref_error {
                        self.visible = true
                    }
                }
            });
        });
    }

    pub(super) fn show(&mut self, ctx: &Context, work: Work) {
        if self.visible {
            let modal = egui::Modal::new("about".into()).show(ctx, |ui| {
                ui.set_width(420.);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tr!(
                            "seere について",
                            "About seere",
                            "关于 seere",
                            "seere 정보"
                        ))
                        .size(19.)
                        .strong()
                        .color(accent(ui)),
                    );
                    ui.label(RichText::new(format!("v{VERSION}")).color(muted(ui)));
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height((ctx.screen_rect().height() - 130.).max(200.))
                    .show(ui, |ui| {
                        ui.set_min_width(394.);
                        self.body(ui, work);
                    });
                ui.separator();
                let later = self.release.is_some();
                ui.horizontal(|ui| {
                    let later_button = ui.button(if later {
                        tr!("あとで", "Later", "稍后", "나중에")
                    } else {
                        tr!("閉じる", "Close", "关闭", "닫기")
                    });
                    if self.ready.is_some() && ui.memory(|m| m.focused().is_none()) {
                        later_button.request_focus();
                    }
                    if later_button.clicked() {
                        self.visible = false;
                    }
                    if self.worker.is_none()
                        && self.ready.is_none()
                        && (if self.release.is_some() {
                            ui.button(tr!(
                                "更新を再確認",
                                "Check again",
                                "重新检查更新",
                                "다시 확인"
                            ))
                        } else {
                            ui.add(primary(tr!(
                                "更新を確認",
                                "Check for updates",
                                "检查更新",
                                "업데이트 확인"
                            )))
                        })
                        .clicked()
                    {
                        self.check(ctx);
                    }
                });
            });
            if modal.should_close()
                || ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::W))
            {
                self.visible = false;
            }
            if !self.visible {
                self.suppress_notice = true;
                if self.prompt && !self.pref_error {
                    self.set_preference(ctx, Some(false));
                }
            }
            if !self.visible
                && matches!(
                    self.worker.as_ref().map(|w| &w.step),
                    Some(Step::Confirm(_))
                )
            {
                // A delayed network reply cannot re-authorize a cancelled restart.
                self.worker = None;
                self.release = None;
                self.status = Some(Status::RestartCancelled);
            }
        }
        self.poll(ctx, work);
    }

    fn body(&mut self, ui: &mut Ui, work: Work) {
        let ctx = ui.ctx().clone();
        if let Some(worker) = &self.worker {
            let message = match worker.step {
                Step::Check => tr!(
                    "更新を確認しています…",
                    "Checking for updates…",
                    "正在检查更新…",
                    "업데이트 확인 중…"
                ),
                Step::Download => tr!(
                    "更新をダウンロードしています…",
                    "Downloading update…",
                    "正在下载更新…",
                    "업데이트 다운로드 중…"
                ),
                Step::Confirm(_) => {
                    tr!(
                        "配布状況を再確認しています。「あとで」で再起動を取り消せます。",
                        "Checking availability again. Select Later to cancel the restart.",
                        "正在重新确认更新是否可用。选择“稍后”可取消重启。",
                        "배포 상태를 다시 확인하고 있습니다. ‘나중에’를 선택하면 다시 시작을 취소할 수 있습니다."
                    )
                }
            };
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(message);
            });
        } else if let Some(release) = &self.release {
            ui.strong(trf!(
                "新しいバージョン {} があります",
                "Version {} is available.",
                "有新版本 {} 可用。",
                "새 버전 {} 사용 가능",
                release.version
            ));
            ui.label(&release.notes);
            if self.ready.is_some() {
                let expected = release.clone();
                ui.push_id("restart-confirm", |ui| {
                    if work.tabs > 0 {
                        ui.colored_label(
                            accent(ui),
                            trf!(
                                "再起動すると {} 個のタブと絞り込み条件が消えます。",
                                "Restarting will close your open tabs ({}) and clear their filters.",
                                "重启将关闭 {} 个标签页并清除筛选条件。",
                                "다시 시작하면 탭 {}개가 닫히고 필터 조건이 사라집니다.",
                                work.tabs
                            ),
                        );
                        ui.label(tr!(
                            "必要な結果を出力してから更新してください。",
                            "Export any results you need before updating.",
                            "请先导出需要的结果，再进行更新。",
                            "업데이트하기 전에 필요한 결과를 내보내세요."
                        ));
                    }
                    ui.label(tr!(
                        "他の seere を終了してください。OS の確認画面が出る場合があります。",
                        "Close all other instances of seere. Your system may ask for confirmation.",
                        "请关闭其他正在运行的 seere。系统可能会要求确认。",
                        "실행 중인 다른 seere를 모두 종료하세요. 시스템에서 확인을 요청할 수 있습니다."
                    ));
                    if work.busy {
                        ui.label(tr!(
                            "処理を終えて他のダイアログを閉じてから更新できます。",
                            "Finish any running tasks and close other dialogs before updating.",
                            "请等待任务完成并关闭其他对话框，再进行更新。",
                            "진행 중인 작업을 마치고 다른 대화 상자를 닫은 후 업데이트할 수 있습니다."
                        ));
                        ctx.request_repaint_after(Duration::from_millis(250));
                    }
                    if ui
                        .add_enabled(!work.busy, primary(tr!(
                            "更新して再起動",
                            "Update and restart",
                            "更新并重启",
                            "업데이트 후 다시 시작"
                        )))
                        .clicked()
                    {
                        let prepared = self.ready.take().unwrap();
                        self.launch(&ctx, Step::Confirm(work), move || {
                            updates::recheck(&prepared, &expected)?;
                            Ok(Event::Confirmed(prepared))
                        });
                    }
                });
            } else if updates::can_apply() {
                ui.label(tr!(
                    "GitHub から取得します。ダウンロード後に再起動するか選べます。",
                    "The update will download from GitHub. You can choose whether to restart afterwards.",
                    "将从 GitHub 下载更新。下载完成后可选择是否重启。",
                    "GitHub에서 업데이트를 다운로드합니다. 다운로드 후 다시 시작할지 선택할 수 있습니다."
                ));
                if ui
                    .add(primary(tr!(
                        "更新をダウンロード",
                        "Download update",
                        "下载更新",
                        "업데이트 다운로드"
                    )))
                    .clicked()
                {
                    let release = release.clone();
                    self.launch(&ctx, Step::Download, move || {
                        updates::prepare(&release).map(Event::Downloaded)
                    });
                }
            } else {
                ui.label(tr!(
                    "この環境では手動で更新してください。",
                    "Please update manually on this system.",
                    "请在此环境下手动更新。",
                    "이 환경에서는 수동으로 업데이트하세요."
                ));
            }
        }
        if let Some(status) = &self.status {
            ui.strong(status.message());
        }
        if self.worker.is_none() && self.ready.is_none() {
            ui.hyperlink_to(
                tr!(
                    "公式サイトからダウンロード",
                    "Download from the official site",
                    "从官网下载",
                    "공식 사이트에서 다운로드"
                ),
                tr!(
                    "https://seere.rights.tokyo/#download",
                    "https://seere.rights.tokyo/en#download",
                    "https://seere.rights.tokyo/zh-CN#download",
                    "https://seere.rights.tokyo/ko#download"
                ),
            );
        }
        ui.separator();
        let mut auto = self.automatic;
        if ui
            .add_enabled(
                self.dir.is_some(),
                egui::Checkbox::new(
                    &mut auto,
                    tr!(
                        "起動時に更新を自動で確認する（1日1回まで）",
                        "Automatically check for updates at startup (once a day at most)",
                        "启动时自动检查更新（每天最多一次）",
                        "시작할 때 자동으로 업데이트 확인(하루 최대 한 번)"
                    ),
                ),
            )
            .changed()
        {
            self.set_preference(&ctx, Some(auto));
        }
        ui.label(RichText::new(tr!(
            "更新確認時は seere.rights.tokyo に接続し、IP アドレスなどが接続先に伝わります。ファイル名、表の内容、検索条件は送信しません。",
            "Checking for updates connects to seere.rights.tokyo and shares information such as your IP address. File names, table contents and search criteria are never sent.",
            "检查更新时会连接到 seere.rights.tokyo，该网站将收到您的 IP 地址等信息。不会发送文件名、表格内容或搜索条件。",
            "업데이트 확인 시 seere.rights.tokyo에 연결하며 IP 주소 등의 정보가 해당 사이트에 전달됩니다. 파일 이름, 표 내용, 검색 조건은 전송하지 않습니다."
        )).color(muted(ui)));
        if self.pref_error || self.dir.is_none() {
            ui.colored_label(
                accent(ui),
                tr!(
                    "自動確認の設定を保存できません。手動確認は利用できます。",
                    "Could not save the automatic check setting. You can still check manually.",
                    "无法保存自动检查设置。仍可手动检查更新。",
                    "자동 확인 설정을 저장할 수 없습니다. 수동 확인은 가능합니다."
                ),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE: Work = Work {
        tabs: 2,
        submitted: 7,
        busy: false,
    };

    #[test]
    fn stored_update_result_follows_language_changes() {
        use crate::i18n::{Language::*, set_language};
        let result = Status::Updated;
        for (language, text) in [
            (En, "Updated to version"),
            (Zh, "已更新至版本"),
            (Ko, "업데이트가 완료되었습니다"),
            (Ja, "更新しました"),
        ] {
            set_language(language);
            let message = result.message();
            assert!(message.contains(text));
            assert!(message.contains(VERSION));
        }
    }

    #[test]
    fn daily_checks_require_consent_and_survive_restarts() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let now = 1_800_000_000;
        assert_eq!(preference(dir, None, now)?, (Preference::default(), false));
        assert!(!dir.join(PREFS).exists());
        fs::write(dir.join(PREFS), "true broken")?;
        assert!(!preference(dir, None, now)?.1);
        assert!(preference(dir, Some(true), now)?.1);
        assert_eq!(
            read(dir),
            Some(Preference {
                enabled: true,
                last: now
            })
        );
        assert!(!preference(dir, None, now - 1)?.1);
        assert!(!preference(dir, None, now + 86399)?.1);
        assert!(preference(dir, None, now + 86400)?.1);
        assert!(!preference(dir, Some(false), now + 86401)?.1);
        assert!(!preference(dir, Some(true), now + 86402)?.1);
        assert!(!preference(dir, Some(false), now + 86403)?.1);
        assert_eq!(
            preference(dir, None, now + 300000)?,
            (
                Preference {
                    enabled: false,
                    last: now + 86400
                },
                false
            )
        );
        Ok(())
    }

    #[test]
    fn simultaneous_instances_do_not_both_claim_an_attempt() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let now = 1_800_000_000;
        preference(tmp.path(), Some(true), now)?;
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            let check = || {
                barrier.wait();
                preference(tmp.path(), None, now + 86400).is_ok_and(|(_, due)| due)
            };
            let other = s.spawn(check);
            assert_ne!(check(), other.join().unwrap());
        });
        Ok(())
    }

    #[test]
    fn recheck_requires_the_same_idle_work_state() {
        assert!(IDLE.permits(IDLE));
        assert!(!IDLE.permits(Work { busy: true, ..IDLE }));
        assert!(!IDLE.permits(Work { tabs: 1, ..IDLE }));
        assert!(!IDLE.permits(Work {
            submitted: 8,
            ..IDLE
        }));
        let busy = Work { busy: true, ..IDLE };
        assert!(!busy.permits(busy));
    }

    #[test]
    fn no_release_and_network_failure_are_not_reported_as_current() {
        let ctx = Context::default();
        let mut updates = Updates::new(&ctx);
        for (reply, text) in [
            (Ok(Event::Checked(Check::Pending)), "公開準備中"),
            (
                Ok(Event::Checked(Check::Current)),
                "利用できる更新はありません",
            ),
            (
                Err(anyhow::anyhow!("internal details")),
                "確認できませんでした",
            ),
        ] {
            let (tx, result) = mpsc::channel();
            updates.worker = Some(Worker {
                step: Step::Check,
                result,
            });
            assert!(tx.send(reply).is_ok());
            updates.poll(&ctx, IDLE);
            let message = updates.status.as_ref().unwrap().message();
            assert!(message.contains(text));
            assert!(!message.contains("internal details"));
            assert!(!updates.visible && !updates.notify);
            assert!(updates.worker.is_none() && updates.release.is_none());
        }
    }

    #[cfg(not(feature = "updater"))]
    #[test]
    fn source_build_offers_manual_download_without_installing() {
        use crate::i18n::{Language::*, set_language};
        let mut state = Updates::default();
        let release = serde_json::from_value(serde_json::json!({
            "schema":1, "status":"active", "version":"2.0.0", "notes":"表示を改善しました",
            "expires": 2_000_000_000, "assets":{}
        }))
        .unwrap();
        let ctx = Context::default();
        let (tx, result) = mpsc::channel();
        assert!(
            tx.send(Ok(Event::Checked(Check::Available(release))))
                .is_ok()
        );
        state.worker = Some(Worker {
            step: Step::Check,
            result,
        });
        state.poll(&ctx, IDLE);
        assert!(state.notify && !state.visible);
        state.visible = true;
        let frame = |state: &mut Updates| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(760., 480.),
                    )),
                    ..Default::default()
                },
                |ctx| state.show(ctx, IDLE),
            )
        };
        for (language, link, restart) in [
            (En, "Download from the official site", "Update and restart"),
            (Zh, "从官网下载", "更新并重启"),
            (Ko, "공식 사이트에서 다운로드", "업데이트 후 다시 시작"),
            (Ja, "公式サイトからダウンロード", "更新して再起動"),
        ] {
            set_language(language);
            let _ = frame(&mut state);
            let output = frame(&mut state);
            let shown = |needle: &str| {
                output.shapes.iter().any(
                    |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains(needle)),
                )
            };
            assert!(shown(link), "{language:?}");
            assert!(shown("2.0.0"));
            assert!(shown("表示を改善しました")); // Signed release notes stay unchanged.
            assert!(!shown(restart));
        }
        assert!(state.worker.is_none() && state.ready.is_none());
    }

    #[test]
    fn keyboard_close_discards_a_late_restart_confirmation() {
        let ctx = Context::default();
        let (tx, result) = mpsc::channel();
        let mut updates = Updates {
            visible: true,
            worker: Some(Worker {
                step: Step::Confirm(IDLE),
                result,
            }),
            ..Updates::default()
        };
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::W,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| updates.show(ctx, IDLE));
        assert!(!updates.visible && updates.worker.is_none());
        assert!(tx.send(Ok(Event::Checked(Check::Current))).is_err());
    }
}
