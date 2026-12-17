//! Stage each incoming request outside the tab list. A cancelled or invalid
//! import never replaces a displayed snapshot, even when reloading a save.
use super::*;
use crate::bridge::{self, App as Peer, Incoming, Reply, Request, Server, Source};
use anyhow::{Context as _, Result, ensure};
use std::{sync::mpsc, time::Duration};

struct Work {
    pending: Pending,
    incoming: Option<Incoming>,
    target: Option<u64>,
    reload: Option<(PathBuf, ImportOptions)>,
}

pub(super) struct Link {
    server: Option<Server>,
    work: Option<Work>,
    sending: Option<mpsc::Receiver<Result<Reply>>>,
    executable: Rc<std::cell::RefCell<Option<PathBuf>>>,
    receiving: bool,
    verified: Option<(PathBuf, String)>,
    offer_location: bool,
    message: String,
}

fn preference() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::updates::data_dir().map(|d| d.join("nisaba-path.json"))
}

fn pick_path(path: Option<PathBuf>) -> Result<()> {
    use std::io::Write;
    let dest = preference().context("Missing configuration directory")?;
    let dir = dest.parent().unwrap();
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(&serde_json::to_vec(&path)?)?;
    tmp.as_file().sync_all()?;
    tmp.persist(dest)?;
    Ok(())
}

pub(super) fn selection_hint() -> &'static str {
    tr!(
        "値のみ。欠損は空欄に、数式は保存値になります。",
        "Values only. Missing cells become blanks. Formulas use saved values.",
        "仅复制值。缺失单元格变为空白，公式使用保存值。",
        "값만 복사합니다. 누락된 셀은 빈칸으로, 수식은 저장된 값으로 바뀝니다."
    )
}

fn busy() -> &'static str {
    tr!(
        "処理中です。完了後にもう一度お試しください。",
        "Busy. Try again after this operation.",
        "正在处理，请稍后重试。",
        "작업이 끝나면 다시 시도하세요."
    )
}

fn no_origin() -> &'static str {
    tr!(
        "対応する原本がありません。選択範囲をコピーしてください。",
        "No supported source file. Copy a selection instead.",
        "没有对应的原件，请复制选区。",
        "지원하는 원본이 없습니다. 선택 영역을 복사하세요."
    )
}

fn response(reply: &Reply) -> String {
    match reply {
        Reply::Opened {
            positioned: true, ..
        } => tr!(
            "指定セルを開きました",
            "Opened at the requested cell",
            "已打开指定单元格",
            "지정된 셀을 열었습니다"
        ),
        Reply::Opened { .. } => tr!("開きました", "Opened", "已打开", "열었습니다"),
        Reply::Legacy => tr!(
            "旧版で原本のみ開きました。位置・設定は引き継がれません。",
            "Opened in a previous version without position or settings.",
            "已用旧版本打开原件，未传递位置和设置。",
            "이전 버전에서 위치 및 설정 없이 원본을 열었습니다."
        ),
        Reply::Ignored => "",
        Reply::Attention(s) | Reply::Failed(s) => return s.clone(),
    }
    .into()
}

impl Link {
    pub(super) fn new() -> Self {
        let server = if cfg!(test) {
            None
        } else {
            Server::start(Peer::Seere).ok()
        };
        let executable = preference()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<PathBuf>(&b).ok())
            .filter(|p| p.is_absolute());
        Self {
            receiving: server.is_some(),
            verified: None,
            offer_location: false,
            server,
            work: None,
            sending: None,
            executable: Rc::new(std::cell::RefCell::new(executable)),
            message: String::new(),
        }
    }

    pub(super) fn take_server(&mut self, main: &mut Self) {
        self.server = main.server.take();
    }

    pub(super) fn child(&self) -> Self {
        Self {
            server: None,
            receiving: self.receiving,
            verified: None,
            offer_location: false,
            work: None,
            sending: None,
            executable: self.executable.clone(),
            message: String::new(),
        }
    }
    // A transfer has no tab until verification and import both succeed.
    pub(super) fn staged_source(&self) -> Option<&PathBuf> {
        let work = self.work.as_ref()?;
        match work.incoming.as_ref().map(|i| &i.request) {
            Some(Request::Open(src)) => Some(&src.path),
            Some(Request::Saved { path, .. }) => Some(path),
            Some(Request::Copy { .. }) => None,
            None => work.reload.as_ref().map(|(path, _)| path),
        }
    }

    pub(super) fn receiving_table(&self) -> bool {
        self.work.as_ref().is_some_and(|work| {
            !matches!(
                work.incoming.as_ref().map(|i| &i.request),
                Some(Request::Saved { .. })
            )
        })
    }

    pub(super) fn busy(&self) -> bool {
        self.work.is_some() || self.sending.is_some()
    }
    pub(super) fn locked(&self, id: u64) -> bool {
        self.work.as_ref().is_some_and(|w| w.target == Some(id))
    }

    fn send(&mut self, request: Request) {
        let exe = self.executable.borrow().clone();
        let (tx, rx) = mpsc::channel();
        self.sending = Some(rx);
        self.offer_location = false;
        self.message.clear();
        std::thread::spawn(move || {
            let _ = tx.send(bridge::send(Peer::Seere, exe, request));
        });
    }
}

impl Tab {
    pub(super) fn original_source(&self) -> Option<&Source> {
        self.current.as_ref()?.table.original.as_ref()
    }
    fn file_source(&self) -> Option<&Source> {
        self.tables.file_source().or_else(|| self.original_source())
    }

    fn reload_options(&self) -> Option<(PathBuf, ImportOptions)> {
        let src = self.file_source()?;
        let opts = if self.path.is_some() {
            self.imported.clone()
        } else {
            source_options(src)
        };
        Some((src.path.clone(), opts))
    }

    fn to_nisaba(&self) -> Result<Request> {
        let mut source = self.original_source().context(no_origin())?.clone();
        ensure!(matches!(source.delimiter, '\t' | ','), no_origin());
        if let Some((row, col)) = self.grid.cursor() {
            let (line, cells) = self.page.rows.get(row).context(hidden())?;
            ensure!(matches!(cells.get(col), Some(Some(_))), hidden());
            source.line = Some(*line);
            source.column = Some(self.current.as_ref().unwrap().table.first_column + col);
        }
        Ok(Request::Open(source))
    }
}

impl App {
    fn receive(&self, request: &Request) -> Result<Option<(Transfer, Option<u64>)>> {
        Ok(Some(match request {
            Request::Open(source) => {
                let mut candidates = self
                    .tabs
                    .iter()
                    .filter(|tab| tab.file_source().is_some_and(|s| s.path == source.path));
                let matched = candidates
                    .clone()
                    .find(|t| {
                        t.id == self.active
                            && t.original_source()
                                .is_some_and(|o| matches_source(o, source))
                    })
                    .or_else(|| {
                        candidates.clone().find(|t| {
                            t.original_source()
                                .is_some_and(|o| matches_source(o, source))
                        })
                    });
                let existing = if let Some(t) = matched {
                    ensure!(t.pending.is_none(), busy());
                    t.current.clone()
                } else {
                    if let Some(tab) = candidates.next() {
                        ensure!(
                            tab.file_source().is_some_and(|s| s.sha256 != source.sha256),
                            outdated()
                        );
                        return Ok(Some((
                            Transfer::Verify(source.path.clone(), source.sha256.clone()),
                            Some(tab.id),
                        )));
                    }
                    ensure!(
                        !self
                            .tabs
                            .iter()
                            .any(|t| t.path.as_ref() == Some(&source.path) && t.pending.is_some()),
                        busy()
                    );
                    None
                };
                (
                    Transfer::Open(source.clone(), existing.map(Box::new)),
                    matched.map(|t| t.id),
                )
            }
            Request::Copy {
                text,
                delimiter,
                header,
            } => {
                ensure!(
                    matches!(delimiter, '\t' | ',') && text.len() <= 8 * 1024 * 1024,
                    no_origin()
                );
                (
                    Transfer::Copy(
                        text.clone(),
                        ImportOptions {
                            encoding: "UTF-8".into(),
                            delimiter: Some(*delimiter),
                            header: header.then_some(1),
                            strict: true,
                            ..Default::default()
                        },
                    ),
                    None,
                )
            }
            Request::Saved { path, sha256 } => {
                if !self.tabs.iter().any(|t| {
                    t.file_source().is_some_and(|s| {
                        &s.path == path
                            && if &s.sha256 == sha256 {
                                t.changed.is_some()
                            } else {
                                t.changed.as_ref() != Some(sha256)
                            }
                    })
                }) {
                    return Ok(None);
                }
                (Transfer::Verify(path.clone(), sha256.clone()), None)
            }
        }))
    }

    fn publish(
        &mut self,
        request: Option<&Request>,
        target: Option<u64>,
        reload: Option<(PathBuf, ImportOptions)>,
        outcome: Outcome,
        ctx: &Context,
    ) -> Result<Reply> {
        if matches!(outcome, Outcome::Saved(_)) {
            let (path, sha256) = match request {
                Some(Request::Saved { path, sha256 })
                | Some(Request::Open(Source { path, sha256, .. })) => (path, sha256),
                _ => anyhow::bail!(outdated()),
            };
            self.mark_saved(path, sha256);
            self.link.verified = Some((path.clone(), sha256.clone()));
            if let Some(id) = target
                && self.tabs.iter().any(|t| t.id == id)
            {
                self.active = id;
                ctx.send_viewport_cmd_to(self.viewport, egui::ViewportCommand::Focus);
                return Ok(Reply::Attention(outdated().into()));
            }
            return Ok(Reply::Ignored);
        }
        let Outcome::Show(mut s, page) = outcome else {
            anyhow::bail!(outdated());
        };
        let focus = if let Some(Request::Open(Source {
            line: Some(line),
            column: Some(col),
            ..
        })) = request
        {
            let col = col.checked_sub(s.table.first_column).context(hidden())?;
            let row = page
                .rows
                .iter()
                .position(|(n, cells)| n == line && matches!(cells.get(col), Some(Some(_))))
                .context(hidden())?;
            Some((row, col))
        } else {
            None
        };
        let existing = target.is_some();
        let tab = if let Some(id) = target {
            let tab = self
                .tabs
                .iter_mut()
                .find(|t| t.id == id)
                .context(outdated())?;
            ensure!(tab.pending.is_none(), busy());
            tab
        } else {
            let path_opts = match request {
                Some(Request::Open(src)) => Some((src.path.clone(), source_options(src))),
                _ => reload,
            };
            let title = path_opts
                .as_ref()
                .and_then(|(p, _)| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| {
                    tr!(
                        "nisaba（一時コピー）",
                        "nisaba (temporary copy)",
                        "nisaba（临时副本）",
                        "nisaba (임시 복사본)"
                    )
                    .into()
                });
            self.seq += 1;
            let mut t = Tab::new(self.seq, title);
            t.temporary = matches!(request, Some(Request::Copy { .. }));
            if let Some((path, opts)) = path_opts {
                t.path = Some(path.clone());
                t.inputs.push(path);
                t.opts = opts.clone();
                t.imported = opts;
            }
            self.tabs.push(t);
            self.tabs.last_mut().unwrap()
        };
        if !existing || focus.is_some() {
            tab.commit(&mut s, &page);
            tab.fmt = s.table.format.clone();
            tab.jump = s.view.page + 1;
            tab.current = Some(*s);
            tab.page = page;
            tab.edit_col = usize::MAX;
            if let Some((row, col)) = focus {
                tab.grid.focus_row(row, col);
                tab.selected = col;
            }
        }
        self.active = tab.id;
        ctx.send_viewport_cmd_to(self.viewport, egui::ViewportCommand::Focus);
        Ok(Reply::Opened {
            existing,
            positioned: focus.is_some(),
        })
    }

    pub(super) fn poll_link(&mut self, ctx: &Context) {
        if self.link.server.is_some() || self.link.busy() {
            ctx.request_repaint_after(Duration::from_millis(180));
        }
        if let Some(tx) = &self.link.sending {
            match tx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {}
                Ok(Ok(r)) => {
                    self.link.message = response(&r);
                    self.link.sending = None;
                }
                _ => {
                    self.link.offer_location = true;
                    self.link.sending = None;
                }
            }
        }
        if let Some(w) = &self.link.work
            && let Some(result) = w.pending.poll(|_| {})
        {
            let work = self.link.work.take().unwrap();
            let reply = if work.pending.cancelled() {
                Reply::Failed(tr!("中止", "Cancelled", "已取消", "취소됨").into())
            } else {
                result
                    .and_then(|o| {
                        self.publish(
                            work.incoming.as_ref().map(|i| &i.request),
                            work.target,
                            work.reload,
                            o,
                            ctx,
                        )
                    })
                    .unwrap_or_else(|e| Reply::Attention(e.to_string()))
            };
            self.link.message = response(&reply);
            if let Some(incoming) = work.incoming {
                incoming.reply(reply);
            }
        }
    }

    fn mark_saved(&mut self, path: &std::path::Path, sha256: &str) {
        for tab in &mut self.tabs {
            if let Some(s) = tab.file_source()
                && s.path == path
            {
                tab.changed = (s.sha256 != sha256).then(|| sha256.to_owned());
            }
        }
    }
    fn accept(&mut self, ctx: &Context, incoming: Incoming) {
        match self.receive(&incoming.request) {
            Ok(Some((task, target))) => {
                let pending = self.queue.submit(Task::Transfer(Box::new(task)), ctx);
                self.link.work = Some(Work {
                    pending,
                    incoming: Some(incoming),
                    target,
                    reload: None,
                });
            }
            Ok(None) => incoming.reply(Reply::Ignored),
            Err(e) => {
                self.link.message = e.to_string();
                incoming.reply(Reply::Attention(e.to_string()));
            }
        }
    }
    pub(super) fn send_nisaba(&mut self, selection: bool) {
        let Some(i) = self.index() else { return };
        let t = &self.tabs[i];
        if !selection {
            match t.to_nisaba() {
                Ok(r) => self.link.send(r),
                Err(e) => self.link.message = e.to_string(),
            }
        } else {
            match t.grid.selection_tsv(&t.page.rows) {
                Some(text) => self.link.send(Request::Copy {
                    text,
                    delimiter: '\t',
                    header: false,
                }),
                None => {
                    self.link.message = tr!(
                        "8 MiB 以内の範囲を選択してください。",
                        "Select a range up to 8 MiB.",
                        "请选择不超过 8 MiB 的范围。",
                        "8 MiB 이내의 범위를 선택하세요."
                    )
                    .into()
                }
            }
        }
    }

    pub(super) fn link_settings(&mut self, ui: &mut Ui) {
        ui.separator();
        if !self.link.receiving {
            ui.label(tr!(
                "受信は利用できません",
                "Receiving is unavailable",
                "无法接收",
                "수신할 수 없습니다"
            ));
        }
        let exe = self
            .link
            .executable
            .borrow()
            .clone()
            .or_else(|| bridge::discover(Peer::Seere));
        if let Some(path) = exe {
            ui.label(path.display().to_string());
        }
        self.locate_nisaba(ui);
        if ui
            .button(tr!(
                "自動検出",
                "Detect automatically",
                "自动检测",
                "자동 감지"
            ))
            .clicked()
        {
            self.set_executable(None);
        }
    }

    fn locate_nisaba(&mut self, ui: &mut Ui) {
        if ui
            .button(tr!(
                "nisaba の場所を指定…",
                "Locate nisaba…",
                "选择 nisaba 的位置…",
                "nisaba 위치 선택…"
            ))
            .clicked()
            && let Some(path) = rfd::FileDialog::new().pick_file()
        {
            self.set_executable(Some(path));
        }
    }

    fn set_executable(&mut self, path: Option<PathBuf>) {
        if let Some(p) = &path
            && bridge::validate_executable(Peer::Seere, p).is_err()
        {
            self.link.message = tr!(
                "nisaba の実行ファイル名とアクセス権を確認してください。",
                "Check the nisaba executable name and permissions.",
                "请检查 nisaba 可执行文件的名称和权限。",
                "nisaba 실행 파일 이름과 권한을 확인하세요."
            )
            .into();
            return;
        }
        self.link.offer_location = false;
        *self.link.executable.borrow_mut() = path.clone();
        if pick_path(path).is_err() {
            self.link.message = tr!(
                "場所を保存できませんでした。",
                "Could not save the location.",
                "无法保存位置。",
                "위치를 저장할 수 없습니다."
            )
            .into();
        }
    }

    pub(super) fn link_notice(&mut self, ui: &mut Ui) {
        if self.link.offer_location {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr!(
                    "nisaba に接続できません。起動状況や場所を確認してください。",
                    "Cannot reach nisaba. Check that it is running or locate the app.",
                    "无法连接到 nisaba。请检查运行状态或指定其位置。",
                    "nisaba에 연결할 수 없습니다. 실행 상태나 위치를 확인하세요."
                ));
                self.locate_nisaba(ui);
                if ui.small_button("×").clicked() {
                    self.link.offer_location = false;
                }
            });
        }
        if self.link.busy() || !self.link.message.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if self.link.busy() {
                    ui.spinner();
                    ui.label("nisaba");
                    if let Some(w) = &self.link.work
                        && ui.button(tr!("中止", "Stop", "停止", "중지")).clicked()
                    {
                        w.pending.cancel();
                    }
                }
                if !self.link.message.is_empty() {
                    ui.label(&self.link.message);
                    if ui.small_button("×").clicked() {
                        self.link.message.clear();
                    }
                }
            });
        }
        if let Some(i) = self.index()
            && let Some(sha) = self.tabs[i].changed.clone()
        {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    accent(ui),
                    tr!(
                        "nisaba で保存されました。表示は以前の版です。",
                        "Saved in nisaba. This tab shows an older version.",
                        "已在 nisaba 中保存。此标签页显示旧版本。",
                        "nisaba에서 저장했습니다. 이 탭은 이전 버전입니다."
                    ),
                );
                if ui
                    .add_enabled(
                        !self.link.busy(),
                        Button::new(tr!(
                            "新しいタブで再読込",
                            "Reload in a new tab",
                            "在新标签页中重新加载",
                            "새 탭에서 다시 불러오기"
                        )),
                    )
                    .clicked()
                {
                    let Some((path, opts)) = self.tabs[i].reload_options() else {
                        self.link.message = outdated().into();
                        return;
                    };
                    let task = Transfer::Reload(path.clone(), sha, opts.clone());
                    let pending = self.queue.submit(Task::Transfer(Box::new(task)), ui.ctx());
                    self.link.work = Some(Work {
                        pending,
                        incoming: None,
                        target: None,
                        reload: Some((path, opts)),
                    });
                }
            });
        }
    }
}

// Incoming requests have no viewport ID. Prefer the most recently focused
// window with the source. Broadcast only verified save notifications.
pub(super) fn route(windows: &mut [App], last: egui::ViewportId, ctx: &Context) {
    for i in 0..windows.len() {
        if let Some((path, hash)) = windows[i].link.verified.take() {
            for w in &mut *windows {
                w.mark_saved(&path, &hash);
            }
        }
    }
    if windows.iter().any(|w| w.link.work.is_some()) {
        return;
    }
    let Some(incoming) = windows[0].link.server.as_ref().and_then(Server::poll) else {
        return;
    };
    let score = |w: &App| {
        let matched = w
            .tabs
            .iter()
            .map(|t| match &incoming.request {
                Request::Open(src)
                    if t.original_source().is_some_and(|s| matches_source(s, src)) =>
                {
                    3
                }
                Request::Open(src)
                    if t.file_source().is_some_and(|s| s.path == src.path)
                        || t.path.as_ref() == Some(&src.path) =>
                {
                    2
                }
                Request::Saved { path, sha256 }
                    if t.file_source().is_some_and(|s| {
                        &s.path == path
                            && (&s.sha256 != sha256 && t.changed.as_ref() != Some(sha256)
                                || &s.sha256 == sha256 && t.changed.is_some())
                    }) =>
                {
                    2
                }
                _ => 0,
            })
            .max()
            .unwrap_or(0);
        (
            matched,
            w.viewport == last,
            w.viewport == egui::ViewportId::ROOT,
        )
    };
    let target = windows.iter_mut().max_by_key(|w| score(w)).unwrap();
    if !matches!(incoming.request, Request::Saved { .. })
        && (target.saving || target.comparing || target.tabs.iter().any(|t| t.tables.ui.visible()))
    {
        incoming.reply(Reply::Attention(busy().into()));
    } else {
        target.accept(ctx, incoming);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn run(app: &mut App, ctx: &Context, request: &Request) -> Result<Reply> {
        let Some((transfer, target)) = app.receive(request)? else {
            return Ok(Reply::Ignored);
        };
        let job = app.queue.submit(Task::Transfer(Box::new(transfer)), ctx);
        for _ in 0..500 {
            if let Some(result) = job.poll(|_| {}) {
                return app.publish(Some(request), target, None, result?, ctx);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        anyhow::bail!("timeout")
    }

    fn hash(text: &str) -> String {
        hex::encode(ring::digest::digest(&ring::digest::SHA256, text.as_bytes()))
    }

    #[test]
    fn folder_selection_reuses_the_tab_and_sends_the_original_cell() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let ctx = Context::default();
        let mut desktop = Desktop::new(
            &ctx,
            Queue::start()?,
            vec![dir.path().to_owned()],
            Languages::new(None, Language::Ja),
            Placement::default(),
        );
        let app = &mut desktop.windows[0];
        assert!(app.tabs.is_empty() && app.chrome.folders && !app.chrome.sidebar.is_empty());
        let path = dir.path().canonicalize()?.join("連携 テスト.csv");
        let data = "id,title,note\r\n001,\"秋\r\n風\",\r\n002,星,末尾";
        fs::write(&path, data)?;
        app.select_file(&ctx, path.clone());
        app.select_file(&ctx, path.clone());
        let start = std::time::Instant::now();
        while app.tabs[0].pending.is_some() {
            ensure!(
                start.elapsed() < Duration::from_secs(15),
                "import timed out"
            );
            app.tabs[0].poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.tabs[0].error.is_empty(), "{}", app.tabs[0].error);
        app.tabs[0].grid.focus_row(1, 1);
        let sub = dir.path().join("other");
        fs::create_dir(&sub)?;
        let second = sub.join(path.file_name().unwrap());
        fs::write(&second, "a,b\n3,4")?;
        app.select_file(&ctx, second.canonicalize()?);
        app.select_file(&ctx, path.clone());
        assert_eq!(app.tabs.len(), 2);
        let Request::Open(s) = app.tabs[app.index().unwrap()].to_nisaba()? else {
            panic!("expected original");
        };
        assert_eq!(s.path, path);
        assert_eq!(s.sha256, hash(data));
        assert_eq!((s.header, s.line, s.column), (Some(1), Some(4), Some(2)));
        let (tx, rx) = mpsc::channel();
        app.link.sending = Some(rx);
        tx.send(Err(anyhow::anyhow!("not installed"))).unwrap();
        app.poll_link(&ctx);
        assert!(!app.link.busy() && app.link.offer_location);
        assert_eq!(fs::read_to_string(path)?, data);
        Ok(())
    }

    #[test]
    fn another_windows_unpublished_reload_is_protected_against_export() -> Result<()> {
        use crate::export::{self, Destination};
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("staged.csv");
        let original = "amount\n0012\n";
        fs::write(&path, original)?;
        let ctx = Context::default();
        let mut app = Desktop::new(
            &ctx,
            Queue::start()?,
            vec![],
            Languages::new(None, Language::Ja),
            Placement::default(),
        );
        let main = &app.windows[0];
        let mut other = App::new(
            main.queue.clone(),
            main.link.child(),
            egui::ViewportId::from_hash_of("other"),
        );
        let opts = ImportOptions::default();
        let transfer = Transfer::Reload(path.clone(), hash(original), opts.clone());
        other.link.work = Some(Work {
            pending: other.queue.submit(Task::Transfer(Box::new(transfer)), &ctx),
            incoming: None,
            target: None,
            reload: Some((path.clone(), opts)),
        });
        app.windows.push(other);
        let mut dst = Destination::capture(&path)?;
        let protected = app.export_sources();
        assert!(protected.contains(&path));
        assert!(
            export::write(
                &mut dst,
                &protected,
                &["output".into()],
                b',',
                false,
                true,
                |_| Ok(())
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(path)?, original);
        Ok(())
    }

    #[test]
    fn open_reuses_filtered_sorted_pages_and_never_changes_hidden_selection() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("range.txt");
        let data = "\u{feff}z\t1\r\n\"x\r\ny\"\t2\r\na\t3\r\nd\t4";
        fs::write(&path, data)?;
        let ctx = Context::default();
        let mut app = App::new(
            Rc::new(Queue::start()?),
            Link::new(),
            egui::ViewportId::ROOT,
        );
        let mut source = Source {
            path: path.canonicalize()?,
            sha256: hash(data),
            encoding: "UTF-8".into(),
            bom: true,
            delimiter: '\t',
            header: None,
            line: Some(1),
            column: Some(2),
        };
        assert!(matches!(
            run(&mut app, &ctx, &Request::Open(source.clone()))?,
            Reply::Opened {
                existing: false,
                positioned: true
            }
        ));
        let t = &mut app.tabs[0];
        assert_eq!(t.grid.cursor(), Some((0, 1)));
        let v = &mut t.current.as_mut().unwrap().view;
        v.order = vec![(1, true)];
        v.cols[1].filters = vec![(Op::Greater, "1".into())];
        v.size = 1;
        source.line = Some(4);
        assert!(matches!(
            run(&mut app, &ctx, &Request::Open(source.clone()))?,
            Reply::Opened {
                existing: true,
                positioned: true
            }
        ));
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs[0].jump, 2);
        let Request::Open(back) = app.tabs[0].to_nisaba()? else {
            panic!()
        };
        assert_eq!((back.line, back.column), (Some(4), Some(2)));
        assert!(matches_source(&back, &source));
        source.line = Some(1);
        assert!(run(&mut app, &ctx, &Request::Open(source.clone())).is_err());
        assert_eq!(app.tabs[0].page.rows[0].0, 4);
        source.bom = false;
        assert!(run(&mut app, &ctx, &Request::Open(source.clone())).is_err());
        let new = "a\tb\n1\t2";
        fs::write(&path, new)?;
        let saved = Request::Saved {
            path: path.canonicalize()?,
            sha256: hash(new),
        };
        run(&mut app, &ctx, &saved)?;
        assert_eq!(app.tabs[0].changed, Some(hash(new)));
        assert!(app.receive(&saved)?.is_none());
        source.sha256 = hash(new);
        assert!(matches!(
            run(&mut app, &ctx, &Request::Open(source))?,
            Reply::Attention(_)
        ));
        assert_eq!(app.tabs[0].page.rows[0].0, 4);
        Ok(())
    }

    #[test]
    fn temporary_table_has_no_source_and_single_cell_copy_quotes_tsv() -> Result<()> {
        let ctx = Context::default();
        let mut app = App::new(
            Rc::new(Queue::start()?),
            Link::new(),
            egui::ViewportId::ROOT,
        );
        let copy = |data: &str| Request::Copy {
            text: data.into(),
            delimiter: '\t',
            header: true,
        };
        run(
            &mut app,
            &ctx,
            &copy("id\tnote\n001\t\"x\ty\n\"\"z\"\"\"\n002\t"),
        )?;
        let tab = &mut app.tabs[0];
        assert!(tab.path.is_none() && tab.inputs.is_empty() && tab.to_nisaba().is_err());
        assert!(tab.current.as_ref().unwrap().table.source.is_empty());
        tab.grid.focus_row(0, 1);
        assert_eq!(
            tab.grid.selection_tsv(&tab.page.rows).unwrap(),
            "\"x\ty\n\"\"z\"\"\""
        );
        tab.grid.focus_row(1, 1);
        assert_eq!(tab.grid.selection_tsv(&tab.page.rows).unwrap(), "\"\"");
        assert!(run(&mut app, &ctx, &copy("h\tq\n\"open")).is_err());
        assert_eq!(app.tabs.len(), 1);
        Ok(())
    }

    #[test]
    fn copy_preserves_single_column_empty_rows_and_literal_bom() -> Result<()> {
        let store = Store::new()?;
        let w = store.worker()?;
        let opts = ImportOptions {
            header: None,
            strict: true,
            delimiter: Some('\t'),
            ..Default::default()
        };
        let t = w.import_copy("\u{feff}001\r\n\r\n003\n", &opts)?;
        let rows = w.page(&t, &t.initial_view())?.rows;
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].1[0].as_deref(), Some("\u{feff}001"));
        assert_eq!(rows[1].1[0].as_deref(), Some(""));
        Ok(())
    }

    #[test]
    fn fingerprint_includes_every_chunk_and_the_explicit_encoding() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("column.csv");
        let (bytes, _, errors) = encoding_rs::EUC_JP.encode("a,b\n麦,0001\n");
        assert!(!errors);
        let mut content = bytes.into_owned();
        content.extend_from_slice("z,2\n".repeat(17000).as_bytes());
        fs::write(&path, &content)?;
        let source = crate::delimited::read(
            &path,
            &ImportOptions {
                encoding: "EUC-JP".into(),
                ..Default::default()
            },
            &mut |_| Ok(()),
        )?;
        assert_eq!(source.encoding, "EUC-JP");
        assert_eq!(
            source.sha256,
            hex::encode(ring::digest::digest(&ring::digest::SHA256, &content))
        );
        assert_eq!(source.header, Some(1));
        Ok(())
    }

    #[test]
    fn reload_survives_switch_to_multirow_heading_after_a_save() -> Result<()> {
        use crate::structure::{Kind, Part};
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("test.csv");
        fs::write(&path, "a,b,c\n1,2,3\n4,5,6")?;
        let store = Store::new()?;
        let w = store.worker()?;
        let table = w.import(&path, &ImportOptions::default(), |_| {})?;
        let raw = &table.catalog.as_ref().unwrap().tables.last().unwrap().1;
        let multi = w.region(
            raw,
            &Part {
                label: "part".into(),
                start: 1,
                end: 3,
                first: 1,
                last: 3,
                headers: 2,
                exclude: None,
                kind: Kind::Data,
            },
        )?;
        let mut tab = Tab::new(1, "src".into());
        tab.path = Some(path.clone());
        let mut first = Snapshot {
            view: table.initial_view(),
            table,
        };
        tab.commit(&mut first, &Page::default());
        tab.current = Some(first.clone());
        tab.changed = Some(hash("new"));
        tab.current = Some(Snapshot {
            view: multi.initial_view(),
            table: multi,
        });
        assert!(tab.original_source().is_none());
        assert_eq!(tab.reload_options().unwrap().0, path.canonicalize()?);
        tab.current = Some(first);
        assert_eq!(tab.changed, Some(hash("new")));
        assert!(tab.reload_options().is_some());
        Ok(())
    }

    #[test]
    fn projected_columns_keep_their_source_ordinal() -> Result<()> {
        use crate::structure::{Kind, Part};
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("source.csv");
        fs::write(&path, "a,b,c\n1,2,3\n4,5,6")?;
        let store = Store::new()?;
        let w = store.worker()?;
        let t = w.import(&path, &ImportOptions::default(), |_| {})?;
        let raw = &t.catalog.as_ref().unwrap().tables.last().unwrap().1;
        let table = w.region(
            raw,
            &Part {
                label: "part".into(),
                start: 1,
                end: 3,
                first: 2,
                last: 3,
                headers: 1,
                exclude: None,
                kind: Kind::Data,
            },
        )?;
        let view = table.initial_view();
        let mut tab = Tab::new(1, "part".into());
        tab.page = w.page(&table, &view)?;
        tab.current = Some(Snapshot { table, view });
        tab.grid.focus_row(1, 1);
        let Request::Open(s) = tab.to_nisaba()? else {
            panic!()
        };
        assert_eq!((s.header, s.line, s.column), (Some(1), Some(3), Some(3)));
        fs::write(&path, "a,b\n\nc,d\n1,2")?;
        let t = w.import(&path, &ImportOptions::default(), |_| {})?;
        let raw = &t.catalog.as_ref().unwrap().tables.last().unwrap().1;
        let tab = w.region(
            raw,
            &Part {
                label: "gap".into(),
                start: 2,
                end: 4,
                first: 1,
                last: 2,
                headers: 1,
                exclude: None,
                kind: Kind::Data,
            },
        )?;
        assert_eq!(tab.original.unwrap().header, Some(3));
        Ok(())
    }
}
