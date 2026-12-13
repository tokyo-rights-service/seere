//! User-controlled update checks. Table jobs and network access run independently.
use super::{GRAY, PURPLE, primary};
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
const SITE: &str = "https://seere.rights.tokyo/#download";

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

#[derive(Default)]
pub(super) struct Updates {
    dir: Option<PathBuf>,
    automatic: bool,
    prompt: bool,
    suppress_notice: bool,
    visible: bool,
    notify: bool,
    status: String,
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
                this.status = if expected == VERSION {
                    format!("バージョン {VERSION} に更新しました。")
                } else {
                    format!(
                        "更新後の起動を確認できませんでした。現在のバージョンは {VERSION} です。"
                    )
                };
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
            self.status = "更新処理を開始できませんでした。再試行してください。".into();
        }
    }

    fn check(&mut self, ctx: &Context) {
        self.release = None;
        self.ready = None;
        self.status.clear();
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
        self.status.clear();
        match result {
            Ok(Event::Checked(Check::Pending)) => {
                self.status = "正式版の公開準備中、または更新の配布を停止しています。".into();
            }
            Ok(Event::Checked(Check::Current)) => {
                self.status = "現在のバージョンで利用できる更新はありません。".into();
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
                    self.status =
                        "作業状態が変わりました。更新する場合はもう一度確認してください。".into();
                }
            }
            Err(_) => {
                self.status = match step {
                    Step::Check => "更新を確認できませんでした。接続を確認し、後でもう一度お試しください。",
                    Step::Download => "更新を取得できませんでした。接続と空き容量を確認してください。",
                    Step::Confirm(_) => "配布状況を再確認できないため更新を中止しました。再度、更新を確認してください。",
                }.into();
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
                self.status = "再起動します。".into();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(_) => {
                if let Some(path) = marker {
                    let _ = fs::remove_file(path);
                }
                self.status =
                    "更新を開始できませんでした。他の seere を終了してから再度お試しください。"
                        .into();
            }
        }
    }

    pub(super) fn visible(&self) -> bool {
        self.visible
    }

    pub(super) fn header(&mut self, ui: &mut Ui) {
        let caption = if !self.notify {
            "seere について"
        } else if self.release.is_some() {
            "新しい版があります"
        } else {
            "更新結果を見る"
        };
        if ui
            .button(RichText::new(caption).color(PURPLE))
            .on_hover_text(format!("seere {VERSION} · 更新を確認"))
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
                ui.label("新しいバージョンのお知らせを受け取りますか？");
                if ui.button("更新の設定").clicked() {
                    self.visible = true;
                }
                if ui.button("自動確認しない").clicked() {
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
                        RichText::new("seere について")
                            .size(19.)
                            .strong()
                            .color(PURPLE),
                    );
                    ui.label(RichText::new(format!("v{VERSION}")).color(GRAY));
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
                    let later_button = ui.button(if later { "あとで" } else { "閉じる" });
                    if self.ready.is_some() && ui.memory(|m| m.focused().is_none()) {
                        later_button.request_focus();
                    }
                    if later_button.clicked() {
                        self.visible = false;
                    }
                    if self.worker.is_none()
                        && self.ready.is_none()
                        && (if self.release.is_some() {
                            ui.button("更新を再確認")
                        } else {
                            ui.add(primary("更新を確認"))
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
                self.status = "再起動を取り消しました。再度、更新を確認してください。".into();
            }
        }
        self.poll(ctx, work);
    }

    fn body(&mut self, ui: &mut Ui, work: Work) {
        let ctx = ui.ctx().clone();
        if let Some(worker) = &self.worker {
            let message = match worker.step {
                Step::Check => "更新を確認しています…",
                Step::Download => "更新をダウンロードしています…",
                Step::Confirm(_) => {
                    "配布状況を再確認しています。「あとで」で再起動を取り消せます。"
                }
            };
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(message);
            });
        } else if let Some(release) = &self.release {
            ui.strong(format!("新しいバージョン {} があります", release.version));
            ui.label(&release.notes);
            if self.ready.is_some() {
                let expected = release.clone();
                ui.push_id("restart-confirm", |ui| {
                    if work.tabs > 0 {
                        ui.colored_label(
                            PURPLE,
                            format!(
                                "再起動すると {} 個のタブと絞り込み条件が消えます。",
                                work.tabs
                            ),
                        );
                        ui.label("必要な結果を出力してから更新してください。");
                    }
                    ui.label("他の seere を終了してください。OS の確認画面が出る場合があります。");
                    if work.busy {
                        ui.label("処理を終えて他のダイアログを閉じてから更新できます。");
                        ctx.request_repaint_after(Duration::from_millis(250));
                    }
                    if ui
                        .add_enabled(!work.busy, primary("更新して再起動"))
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
                ui.label("GitHub から取得します。ダウンロード後に再起動するか選べます。");
                if ui.add(primary("更新をダウンロード")).clicked() {
                    let release = release.clone();
                    self.launch(&ctx, Step::Download, move || {
                        updates::prepare(&release).map(Event::Downloaded)
                    });
                }
            } else {
                ui.label("この環境では手動で更新してください。");
            }
        }
        if !self.status.is_empty() {
            ui.strong(&self.status);
        }
        if self.worker.is_none() && self.ready.is_none() {
            ui.hyperlink_to("公式サイトからダウンロード", SITE);
        }
        ui.separator();
        let mut auto = self.automatic;
        if ui
            .add_enabled(
                self.dir.is_some(),
                egui::Checkbox::new(&mut auto, "起動時に更新を自動で確認する（1日1回まで）"),
            )
            .changed()
        {
            self.set_preference(&ctx, Some(auto));
        }
        ui.label(RichText::new("更新確認時は seere.rights.tokyo に接続し、IP アドレスなどが接続先に伝わります。ファイル名、表の内容、検索条件は送信しません。").color(GRAY));
        if self.pref_error || self.dir.is_none() {
            ui.colored_label(
                PURPLE,
                "自動確認の設定を保存できません。手動確認は利用できます。",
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
            assert!(updates.status.contains(text));
            assert!(!updates.status.contains("internal details"));
            assert!(!updates.visible && !updates.notify);
            assert!(updates.worker.is_none() && updates.release.is_none());
        }
    }

    #[cfg(not(feature = "updater"))]
    #[test]
    fn source_build_offers_manual_download_without_installing() {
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
        let _ = frame(&mut state);
        let output = frame(&mut state);
        let shown = |needle: &str| {
            output.shapes.iter().any(
                |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains(needle)),
            )
        };
        assert!(shown("公式サイトからダウンロード"));
        assert!(shown("2.0.0"));
        assert!(!shown("更新して再起動"));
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
