//! Read-only navigation. Each window owns its expansion, filter and pending scan.
use super::icons;
use eframe::egui::{self, Align, Color32, Layout, Rect, Sense, Ui, vec2};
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

fn children(parent: &Entry) -> std::io::Result<Vec<Entry>> {
    let mut entries = vec![];
    for item in parent.path.read_dir()? {
        let item = item?;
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
            pending: None,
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
        if !self.tree.roots.contains(&path) {
            self.tree.roots.push(path.clone());
        }
        self.tree.expanded.insert(path);
        self.filter.clear();
        self.dirty = true;
    }

    fn apply_filter(&mut self) {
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

    fn update(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Ok(rows) if !self.dirty => {
                    self.rows = Arc::new(rows);
                    self.apply_filter();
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
    }

    fn header(&mut self, ui: &mut Ui) -> bool {
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 42.),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.add_space(14.);
                ui.small(tr!("フォルダ", "Folders", "文件夹", "폴더"));
                if self.pending.is_some() {
                    ui.spinner();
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
                });
            },
        );
        let mut reset_scroll = false;
        ui.horizontal(|ui| {
            ui.add_space(8.);
            let filtered = !self.filter.is_empty();
            let width = ui.available_width() - if filtered { 36. } else { 8. };
            let response = ui.add(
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
            }
            if response.changed() || clear {
                self.apply_filter();
                reset_scroll = true;
            }
        });
        ui.add_space(8.);
        reset_scroll
    }

    pub fn show(&mut self, ui: &mut Ui, active: Option<&Path>) -> Option<PathBuf> {
        let reset_scroll = self.header(ui);
        self.update(ui.ctx());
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
        let mut result = None;
        let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
        if reset_scroll {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show_rows(ui, ROW, self.visible.len(), |ui, range| {
            for idx in range {
                let entry = &self.rows[self.visible[idx]];
                let selected = active == Some(entry.path.as_path());
                let expanded = self.tree.expanded.contains(&entry.path);
                match entry.row(ui, idx, selected, expanded) {
                    None => continue,
                    Some(Click::Remove) => self.tree.roots.retain(|p| p != &entry.path),
                    Some(Click::Open) if !entry.dir => {
                        result = Some(entry.path.clone());
                        continue;
                    }
                    Some(Click::Open) if expanded => {
                        self.tree.expanded.remove(&entry.path);
                    }
                    Some(Click::Open) => {
                        self.tree.expanded.insert(entry.path.clone());
                    }
                }
                self.dirty = true;
            }
        });
        if self.dirty {
            ui.ctx().request_repaint();
        }
        result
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
            Sense::click(),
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
        let root = dir.path().to_owned();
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
    fn narrow_and_high_dpi_rows_keep_the_full_click_target() {
        let path = PathBuf::from("reports").join(format!("{}.tsv", "長い名前".repeat(15)));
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
