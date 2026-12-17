//! Read-only navigation. Each window owns its expansion, filter and pending scan.
use super::icons;
use eframe::egui::{self, Align, Color32, Key, Layout, Modifiers, Rect, Sense, Ui, vec2};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
};

const ROW: f32 = 29.;

#[derive(Default, Clone)]
struct Tree {
    roots: Vec<PathBuf>,
    expanded: HashSet<PathBuf>,
}

struct Entry {
    path: PathBuf,
    depth: usize,
    dir: bool,
    error: Option<String>,
}

impl Entry {
    fn name(&self) -> std::borrow::Cow<'_, str> {
        self.path
            .file_name()
            .unwrap_or(self.path.as_os_str())
            .to_string_lossy()
    }
}

fn supported(path: &Path) -> bool {
    path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
        ["csv", "tsv", "txt", "xlsx"]
            .iter()
            .any(|ext| s.eq_ignore_ascii_case(ext))
    })
}

#[cfg(windows)]
fn reparse(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
}

// Rows are snapshots. Never follow a link substituted for a file or one
// of its ancestors between listing the directory and activating the row.
fn check_path(path: &Path, dir: bool) -> std::io::Result<()> {
    for part in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let meta = part.symlink_metadata()?;
        #[cfg(windows)]
        if reparse(&meta) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        let file = !dir && part == path;
        if (file && !meta.is_file()) || (!file && !meta.is_dir()) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
    }
    Ok(())
}

fn children(parent: &Entry) -> std::io::Result<Vec<Entry>> {
    check_path(&parent.path, true)?;
    let mut entries = vec![];
    for item in parent.path.read_dir()? {
        let item = item?;
        #[cfg(windows)]
        if reparse(&item.metadata()?) {
            continue;
        }
        let kind = item.file_type()?;
        // Only list regular files and directories, skipping symlink entries.
        if kind.is_dir() || kind.is_file() && supported(&item.path()) {
            entries.push(Entry {
                path: item.path(),
                depth: parent.depth + 1,
                dir: kind.is_dir(),
                error: None,
            });
        }
    }
    entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.path.cmp(&b.path)));
    Ok(entries)
}

impl Tree {
    fn scan(self) -> Vec<Entry> {
        let mut stack: Vec<_> = self
            .roots
            .into_iter()
            .rev()
            .map(|path| Entry {
                path,
                depth: 0,
                dir: true,
                error: None,
            })
            .collect();
        let mut rows = Vec::new();
        while let Some(mut entry) = stack.pop() {
            if entry.dir && self.expanded.contains(&entry.path) {
                match children(&entry) {
                    Ok(entries) => stack.extend(entries.into_iter().rev()),
                    Err(e) => entry.error = Some(e.to_string()),
                }
            }
            rows.push(entry);
        }
        rows
    }
}

#[derive(Default)]
pub(super) struct Sidebar {
    tree: Tree,
    rows: Arc<Vec<Entry>>,
    visible: Vec<usize>,
    filter: String,
    composing: bool,
    cursor: Option<usize>,
    reveal: Option<PathBuf>,
    dirty: bool,
    pending: Option<mpsc::Receiver<Vec<Entry>>>,
}

impl Clone for Sidebar {
    fn clone(&self) -> Self {
        Self {
            tree: self.tree.clone(),
            rows: self.rows.clone(),
            visible: self.visible.clone(),
            filter: self.filter.clone(),
            dirty: self.dirty || self.pending.is_some(),
            ..Default::default()
        }
    }
}

fn button(ui: &mut Ui, glyph: &str, hint: &str) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(28., 28.), Sense::click());
    if r.hovered() || r.has_focus() {
        ui.painter()
            .rect_filled(rect, 6., ui.visuals().selection.bg_fill);
    }
    icons::paint(
        ui,
        Rect::from_center_size(rect.center(), vec2(15., 15.)),
        glyph,
        ui.visuals().text_color(),
    );
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hint)
        .clicked()
}

impl Sidebar {
    pub fn is_empty(&self) -> bool {
        self.tree.roots.is_empty()
    }

    pub fn add(&mut self, path: PathBuf) {
        let path = path.canonicalize().unwrap_or(path);
        if !self.tree.roots.contains(&path) {
            self.tree.roots.push(path.clone());
        }
        self.tree.expanded.insert(path);
        self.filter.clear();
        self.dirty = true;
    }

    fn reveal_active(&mut self, path: &Path) {
        let Ok(path) = path.canonicalize() else {
            return;
        };
        let Some(parent) = path.parent() else { return };
        if let Some(root) = self.tree.roots.iter().find(|root| parent.starts_with(root)) {
            for dir in parent.ancestors() {
                self.tree.expanded.insert(dir.to_owned());
                if dir == root {
                    break;
                }
            }
            self.filter.clear();
            self.dirty = true;
        } else {
            self.add(parent.to_owned());
        }
        self.reveal = Some(path);
    }

    fn apply_filter(&mut self) {
        self.cursor = None;
        let query = self.filter.trim().to_lowercase();
        self.visible = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                (r.dir || query.is_empty() || r.name().to_lowercase().contains(&query)).then_some(i)
            })
            .collect();
    }

    fn update(&mut self, ctx: &egui::Context) -> bool {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return false,
                Ok(rows) if !self.dirty => {
                    let reveal = self.reveal.is_some();
                    let target = self
                        .reveal
                        .take()
                        .or_else(|| self.cursor.map(|i| self.rows[self.visible[i]].path.clone()));
                    self.rows = Arc::new(rows);
                    self.apply_filter();
                    self.cursor = target.and_then(|path| {
                        self.visible.iter().position(|&i| self.rows[i].path == path)
                    });
                    self.pending = None;
                    return reveal;
                }
                _ => {}
            }
            self.pending = None;
        }
        // Coalesce changes while reading a slow folder. Only one worker per
        // window, and never publish a snapshot from before the last change.
        if self.dirty {
            let (tx, rx) = mpsc::channel();
            let tree = self.tree.clone();
            let ctx = ctx.clone();
            let viewport = ctx.viewport_id();
            std::thread::spawn(move || {
                if tx.send(tree.scan()).is_ok() {
                    ctx.request_repaint_of(viewport);
                }
            });
            self.pending = Some(rx);
            self.dirty = false;
        }
        false
    }

    fn header(&mut self, ui: &mut Ui, active: Option<&Path>) -> egui::Response {
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 42.),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.add_space(14.);
                if self.pending.is_some() {
                    ui.spinner();
                } else {
                    ui.small(tr!("フォルダ", "Folders", "文件夹", "폴더"));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(8.);
                    if button(
                        ui,
                        "refresh-cw",
                        tr!(
                            "フォルダツリーを更新",
                            "Refresh folders",
                            "刷新文件夹",
                            "폴더 새로 고침"
                        ),
                    ) {
                        self.dirty = true;
                    }
                    let key = if cfg!(target_os = "macos") {
                        "Cmd"
                    } else {
                        "Ctrl"
                    };
                    let add = tr!("フォルダを追加", "Add folder", "添加文件夹", "폴더 추가");
                    if button(ui, "folder-plus", &format!("{add}　{key}+Shift+O"))
                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                    {
                        self.add(path);
                    }
                    if let Some(path) = active
                        && button(
                            ui,
                            "folder-open",
                            tr!(
                                "現在地を表示",
                                "Reveal active file",
                                "显示当前文件",
                                "현재 파일 표시"
                            ),
                        )
                    {
                        self.reveal_active(path);
                    }
                });
            },
        );
        let filter = ui.horizontal(|ui| {
            ui.add_space(8.);
            let filtered = !self.filter.is_empty();
            let width = ui.available_width() - if filtered { 36. } else { 8. };
            let mut response = ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .hint_text(tr!("絞込", "Filter", "筛选", "필터"))
                    .desired_width(width - 34.)
                    .margin(egui::Margin {
                        left: 26,
                        right: 8,
                        top: 0,
                        bottom: 0,
                    })
                    .vertical_align(Align::Center)
                    .min_size(vec2(width, 32.)),
            );
            let center = response.rect.left_center() - vec2(12., 0.);
            icons::paint(
                ui,
                Rect::from_center_size(center, vec2(14., 14.)),
                "search",
                ui.visuals().weak_text_color(),
            );
            let clear = filtered
                && button(
                    ui,
                    "x",
                    tr!("絞り込みを解除", "Clear filter", "清除筛选", "필터 지우기"),
                );
            if clear {
                self.filter.clear();
                response.request_focus();
                response.mark_changed();
            }
            response
        });
        ui.add_space(8.);
        filter.inner
    }

    fn navigate(&mut self, ui: &Ui, list: &egui::Response, filter: &egui::Response) -> bool {
        let n = self.visible.len();
        if n == 0 || self.composing || !(list.has_focus() || filter.has_focus()) {
            return false;
        }
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                list.id,
                egui::EventFilter {
                    vertical_arrows: true,
                    ..Default::default()
                },
            )
        });
        let Some(key) = ui.input_mut(|i| {
            [Key::ArrowDown, Key::ArrowUp]
                .into_iter()
                .find(|&k| i.consume_key(Modifiers::NONE, k))
        }) else {
            return false;
        };
        let down = key == Key::ArrowDown;
        self.cursor = Some(if filter.has_focus() {
            list.request_focus();
            ui.ctx().request_repaint();
            let mut files = self.visible.iter().map(|&i| !self.rows[i].dir);
            if down {
                files.position(|file| file).unwrap_or(0)
            } else {
                files.rposition(|file| file).unwrap_or(n - 1)
            }
        } else if down {
            self.cursor.map_or(0, |i| (i + 1).min(n - 1))
        } else {
            self.cursor.map_or(n - 1, |i| i.saturating_sub(1))
        });
        true
    }

    pub fn show(&mut self, ui: &mut Ui, active: Option<&Path>) -> Option<PathBuf> {
        let filter = self.header(ui, active);
        let mut follow = self.update(ui.ctx());
        // Use one focus target so moving past the last painted row does
        // not give keyboard control to the table or a row's remove button.
        let list = ui.interact(
            ui.available_rect_before_wrap(),
            ui.id().with("files"),
            Sense::focusable_noninteractive(),
        );
        // Arrow keys and Escape belong to the IME during composition.
        let was_composing = self.composing;
        self.composing = filter.has_focus()
            && ui.input(|i| {
                i.events.iter().fold(was_composing, |prev, e| match e {
                    egui::Event::Ime(egui::ImeEvent::Preedit(s)) => !s.is_empty(),
                    egui::Event::Ime(egui::ImeEvent::Commit(_) | egui::ImeEvent::Disabled) => false,
                    _ => prev,
                })
            });
        let clear = !was_composing
            && (filter.lost_focus() || list.lost_focus())
            && !self.filter.is_empty()
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if clear {
            self.filter.clear();
            filter.request_focus();
        }
        if filter.changed() || clear {
            self.apply_filter();
        }
        if self.rows.is_empty() && self.pending.is_none() {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(14.);
                ui.small(tr!(
                    "フォルダを追加してください。",
                    "Add a folder to browse.",
                    "请添加文件夹。",
                    "폴더를 추가하세요."
                ));
            });
        }
        follow |= self.navigate(ui, &list, &filter);
        let mut action = self
            .cursor
            .filter(|_| {
                list.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
            })
            .map(|idx| (idx, Click::Open));
        // Keep the scrollbar inside the draggable panel boundary.
        let mut scroll = egui::ScrollArea::vertical()
            .max_width(ui.available_width() - ui.style().interaction.resize_grab_radius_side)
            .auto_shrink([false, false]);
        if filter.changed() || clear {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show_rows(ui, ROW, self.visible.len(), |ui, range| {
            if follow && let Some(idx) = self.cursor {
                let top = ui.max_rect().top() + (idx as f32 - range.start as f32) * ROW;
                let target = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=top + ROW);
                ui.scroll_to_rect_animation(target, None, egui::style::ScrollAnimation::none());
            }
            for idx in range {
                let entry = &self.rows[self.visible[idx]];
                let selected = if list.has_focus() && self.cursor.is_some() {
                    self.cursor == Some(idx)
                } else {
                    active == Some(entry.path.as_path())
                };
                let expanded = self.tree.expanded.contains(&entry.path);
                if let Some(click) = entry.row(ui, idx, selected, expanded) {
                    action = Some((idx, click));
                }
            }
        });
        if let Some((idx, click)) = action {
            let entry = &self.rows[self.visible[idx]];
            self.cursor = Some(idx);
            if !list.has_focus() {
                list.request_focus();
                ui.ctx().request_repaint();
            }
            match click {
                Click::Remove => self.tree.roots.retain(|p| p != &entry.path),
                Click::Open if !entry.dir => {
                    if check_path(&entry.path, false).is_ok() {
                        return Some(entry.path.clone());
                    }
                }
                Click::Open => {
                    if !self.tree.expanded.remove(&entry.path) {
                        self.tree.expanded.insert(entry.path.clone());
                    }
                }
            }
            self.dirty = true;
        }
        if self.dirty {
            ui.ctx().request_repaint();
        }
        None
    }
}

enum Click {
    Open,
    Remove,
}

impl Entry {
    fn row(&self, ui: &mut Ui, idx: usize, selected: bool, expanded: bool) -> Option<Click> {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let mut area = rect.shrink2(vec2(5., 0.));
        if self.depth == 0 {
            let remove =
                Rect::from_center_size(area.right_center() - vec2(12., 0.), vec2(24., 24.));
            area.max.x = remove.left();
            let close = ui.interact(
                remove,
                ui.id().with(("remove", idx, &self.path)),
                Sense::click(),
            );
            if close.hovered() || close.has_focus() || ui.rect_contains_pointer(rect) {
                icons::paint(ui, remove.shrink(5.), "x", ui.visuals().text_color());
            }
            if close
                .on_hover_text(tr!(
                    "フォルダ一覧から外す",
                    "Remove from list",
                    "从列表中移除",
                    "목록에서 제거"
                ))
                .clicked()
            {
                return Some(Click::Remove);
            }
        }
        let response = ui.interact(
            area,
            ui.id().with(("entry", idx, &self.path)),
            Sense::click() - Sense::focusable_noninteractive(),
        );
        let p = ui.painter().with_clip_rect(area);
        if selected || response.hovered() || response.has_focus() {
            p.rect_filled(
                area,
                6.,
                if selected {
                    ui.visuals().selection.bg_fill
                } else {
                    ui.visuals().widgets.hovered.weak_bg_fill
                },
            );
        }
        let accent = ui.visuals().selection.stroke.color;
        let mut center = area.left_center()
            + vec2(
                13. + (self.depth.min(6) as f32 * 13.).min((area.width() - 88.).max(0.)),
                0.,
            );
        if self.dir {
            icons::paint(
                ui,
                Rect::from_center_size(center, vec2(14., 14.)),
                if expanded {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                ui.visuals().weak_text_color(),
            );
        }
        center.x += 16.;
        let (glyph, color) = if self.dir {
            let gold = if ui.visuals().dark_mode {
                Color32::from_rgb(255, 195, 123)
            } else {
                Color32::from_rgb(167, 96, 18)
            };
            (if expanded { "folder-open" } else { "folder" }, gold)
        } else if self
            .path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
        {
            ("file-text", ui.visuals().weak_text_color())
        } else {
            ("table-2", accent)
        };
        icons::paint(
            ui,
            Rect::from_center_size(center, vec2(15., 15.)),
            glyph,
            color,
        );
        center.x += 13.;
        let text = if self.error.is_some() {
            format!("! {}", self.name())
        } else {
            self.name().into_owned()
        };
        let color = if self.error.is_some() {
            ui.visuals().error_fg_color
        } else if selected {
            accent
        } else {
            ui.visuals().text_color()
        };
        let mut job =
            egui::text::LayoutJob::simple_singleline(text, egui::FontId::proportional(13.), color);
        job.wrap.max_width = (area.right() - center.x - 4.).max(0.);
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let text = p.layout_job(job);
        p.galley(center - vec2(0., text.size().y / 2.), text, color);
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_ui(|ui| {
                ui.label(self.path.display().to_string());
                if let Some(error) = &self.error {
                    ui.label(error);
                }
            })
            .clicked()
        {
            return Some(Click::Open);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_files_filter_and_expansion_are_window_local() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let child = root.join("子");
        std::fs::create_dir(&child)?;
        for name in [
            "table.CSV",
            "table.xlsX",
            "other.tsv",
            "note.txt",
            "skip.xls",
            "skip",
            "子/inner.txt",
        ] {
            std::fs::write(root.join(name), "")?;
        }
        let mut main = Sidebar::default();
        assert!(main.is_empty());
        main.add(root.clone());
        assert!(!main.is_empty());
        main.add(root);
        main.rows = Arc::new(main.tree.clone().scan());
        main.apply_filter();
        assert_eq!(main.visible.len(), 6);
        let mut detached = main.clone();
        detached.tree.expanded.insert(child);
        detached.rows = Arc::new(detached.tree.clone().scan());
        assert_eq!(detached.rows.len(), 7);
        detached.filter = "TABLE".into();
        detached.apply_filter();
        assert_eq!(detached.visible.len(), 4);
        assert_eq!(main.visible.len(), 6);
        assert_eq!(main.tree.expanded.len(), 1);
        Ok(())
    }

    #[test]
    fn filter_and_keys_open_only_the_selected_file() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        for name in ["a.csv", "b.tsv", "c.csv", "d.csv", "e.csv"] {
            std::fs::write(root.join(name), "")?;
        }
        let mut pane = Sidebar::default();
        pane.add(root.clone());
        pane.dirty = false;
        pane.rows = Arc::new(pane.tree.clone().scan());
        pane.apply_filter();
        let ctx = egui::Context::default();
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let mut frame = |events: Vec<egui::Event>| {
            let mut opened = None;
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(232., 160.))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    opened = pane.show(ui, None);
                });
            });
            opened
        };
        let pos = egui::pos2(60., 65.);
        frame(vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        frame(vec![egui::Event::Text("csv".into())]);
        assert!(frame(vec![key(Key::ArrowUp)]).is_none());
        frame(vec![]);
        assert_eq!(frame(vec![key(Key::Enter)]), Some(root.join("e.csv")));
        frame(vec![]);
        for _ in 0..2 {
            frame(vec![key(Key::ArrowUp)]);
        }
        assert_eq!(frame(vec![key(Key::Enter)]), Some(root.join("c.csv")));
        frame(vec![key(Key::ArrowDown)]);
        assert_eq!(frame(vec![key(Key::Enter)]), Some(root.join("d.csv")));
        frame(vec![key(Key::Escape)]);
        assert!(pane.filter.is_empty());
        assert_eq!(pane.visible.len(), 6);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn refuses_replaced_file_and_parent() -> std::io::Result<()> {
        use std::{fs, os::unix::fs::symlink};
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let child = root.join("child");
        fs::create_dir(&child)?;
        let file = child.join("table.tsv");
        fs::write(&file, "")?;
        let mut pane = Sidebar::default();
        pane.add(root.clone());
        pane.reveal_active(&file);
        assert_eq!(pane.tree.clone().scan().last().unwrap().path, file);
        fs::rename(&file, child.join("old.tsv"))?;
        symlink("old.tsv", &file)?;
        assert!(check_path(&file, false).is_err());
        fs::remove_file(&file)?;
        fs::write(&file, "")?;
        fs::rename(&child, root.join("other"))?;
        symlink("other", &child)?;
        assert!(check_path(&file, false).is_err());
        assert!(check_path(&child, true).is_err());
        Ok(())
    }

    #[test]
    fn narrow_and_high_dpi_rows_keep_the_full_click_target() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir
            .path()
            .canonicalize()
            .unwrap()
            .join(format!("{}.tsv", "長い名前".repeat(15)));
        std::fs::write(&path, "").unwrap();
        for (width, scale, visuals) in [
            (232., 1., egui::Visuals::light()),
            (168., 2., egui::Visuals::dark()),
        ] {
            let ctx = egui::Context::default();
            ctx.set_visuals(visuals);
            let mut pane = Sidebar {
                rows: Arc::new(vec![Entry {
                    path: path.clone(),
                    depth: 8,
                    dir: false,
                    error: None,
                }]),
                visible: vec![0],
                ..Default::default()
            };
            let pos = egui::pos2(width - 20., 96.);
            let mut opened = None;
            for press in [None, Some(true), Some(false)] {
                let mut input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 300.))),
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(scale);
                input.events.push(egui::Event::PointerMoved(pos));
                if let Some(pressed) = press {
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    });
                }
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            opened = pane.show(ui, Some(&path));
                            assert!(ui.min_rect().width() <= width);
                            assert_eq!(ctx.pixels_per_point(), scale);
                        });
                });
            }
            assert_eq!(opened.as_ref(), Some(&path));
        }
    }
}
