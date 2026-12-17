//! Both window kinds render and dispatch exactly the same commands.
use super::*;
use crate::placement::{MAX_FOLDER_WIDTH, MIN_FOLDER_WIDTH};
use Command::*;
use egui::{Align, Align2, Event, FontId, Layout, Rect, Sense, Stroke, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Open,
    Path,
    Folder,
    Export,
    Nisaba,
    Send,
    Close,
    Copy,
    CopyHeaders,
    Duplicate,
    Filter,
    Clear,
    Sidebar,
    Table,
    Detail,
    Palette,
    Settings,
    Import,
    Asc,
    Desc,
    Original,
    Values,
    Compare,
    Detach,
    Previous,
    Next,
}
const GROUPS: [&[Command]; 6] = [
    &[Open, Path, Folder, Export, Nisaba, Send, Close],
    &[Copy, CopyHeaders, Duplicate],
    &[Filter, Clear],
    &[Sidebar, Table, Detail, Palette, Settings],
    &[Import, Asc, Desc, Original, Values, Compare],
    &[Detach, Previous, Next, Close],
];

fn heads() -> [&'static str; 6] {
    [
        tr!("ファイル", "File", "文件", "파일"),
        tr!("編集", "Edit", "编辑", "편집"),
        tr!("検索", "Search", "搜索", "검색"),
        tr!("表示", "View", "视图", "보기"),
        tr!("データ", "Data", "数据", "데이터"),
        tr!("ウィンドウ", "Window", "窗口", "창"),
    ]
}

impl Command {
    pub(super) fn title(self) -> &'static str {
        match self {
            Open => tr!("ファイルを開く", "Open files", "打开文件", "파일 열기"),
            Path => tr!("パス指定", "Enter a path", "输入路径", "경로 입력"),
            Folder => tr!("フォルダを追加", "Add folder", "添加文件夹", "폴더 추가"),
            Export => tr!("出力", "Export", "导出", "내보내기"),
            Nisaba => tr!(
                "nisaba で開く",
                "Open in nisaba",
                "在 nisaba 中打开",
                "nisaba에서 열기"
            ),
            Send => tr!(
                "選択範囲を nisaba にコピー",
                "Copy selection to nisaba",
                "将选区复制到 nisaba",
                "선택 영역을 nisaba에 복사"
            ),
            Close => tr!("タブを閉じる", "Close tab", "关闭标签页", "탭 닫기"),
            Copy => tr!("コピー", "Copy", "复制", "복사"),
            CopyHeaders => tr!(
                "見出し付きでコピー",
                "Copy with headers",
                "复制并包含标题",
                "머리글과 함께 복사"
            ),
            Duplicate => tr!(
                "表示中の表を複製",
                "Duplicate table",
                "复制当前表格",
                "표 복제"
            ),
            Filter => tr!("絞り込み条件", "Filter value", "筛选条件", "필터 조건"),
            Clear => tr!(
                "列条件を解除",
                "Clear column filters",
                "清除列筛选",
                "열 필터 지우기"
            ),
            Sidebar => tr!(
                "サイドバーの表示切替",
                "Toggle sidebar",
                "切换侧栏",
                "사이드바 전환"
            ),
            Table => tr!("表", "Table", "表", "표"),
            Detail => tr!("セルの詳細", "Cell details", "单元格详情", "셀 세부 정보"),
            Palette => tr!(
                "コマンドパレットを開く",
                "Command palette",
                "命令面板",
                "명령 팔레트"
            ),
            Settings => tr!("設定を開く", "Settings", "设置", "설정"),
            Import => tr!("読込設定", "Import settings", "导入设置", "가져오기 설정"),
            Asc => tr!("昇順", "Ascending", "升序", "오름차순"),
            Desc => tr!("降順", "Descending", "降序", "내림차순"),
            Original => tr!("元の順序", "Original order", "原始顺序", "원래 순서"),
            Values => tr!("値の一覧", "List values", "值列表", "값 목록"),
            Compare => tr!("集計して比較", "Compare totals", "汇总比较", "집계 비교"),
            Detach => tr!(
                "同じ表を別窓で開く",
                "Open table in another window",
                "在新窗口中打开此表",
                "새 창에서 같은 표 열기"
            ),
            Previous => tr!("前のタブ", "Previous tab", "上一个标签页", "이전 탭"),
            Next => tr!("次のタブ", "Next tab", "下一个标签页", "다음 탭"),
        }
    }
    fn glyph(self) -> &'static str {
        match self {
            Open => "folder-open",
            Path => "file-text",
            Folder => "folder-plus",
            Export => "export",
            Nisaba | Send => "external-link",
            Close => "x",
            Copy | CopyHeaders => "copy",
            Duplicate => "duplicate",
            Filter => "search",
            Clear => "filter",
            Sidebar => "panel-left",
            Table => "table-2",
            Detail => "detail",
            Palette => "square-terminal",
            Settings | Import => "settings",
            Asc => "arrow-up",
            Desc => "arrow-down",
            Original => "refresh-cw",
            Values => "list",
            Compare => "compare",
            Detach => "app-window",
            Previous => "arrow-left",
            Next => "arrow-right",
        }
    }
    fn key(self) -> Option<(Key, bool)> {
        Some(match self {
            Open => (Key::O, false),
            Folder => (Key::O, true),
            Close => (Key::W, false),
            Copy => (Key::C, false),
            CopyHeaders => (Key::C, true),
            Filter => (Key::F, false),
            Sidebar => (Key::B, false),
            Palette => (Key::P, true),
            Detach => (Key::N, true),
            Previous => (Key::Tab, true),
            Next => (Key::Tab, false),
            _ => return None,
        })
    }
    fn keys(self) -> String {
        if self == Detail {
            return "Enter".into();
        }
        self.key().map_or_else(String::new, |(key, shift)| {
            format!(
                "{}+{}{}",
                if cfg!(target_os = "macos") {
                    "Cmd"
                } else {
                    "Ctrl"
                },
                if shift { "Shift+" } else { "" },
                key.name()
            )
        })
    }
    fn hint(self) -> String {
        if matches!(self, Asc | Desc) {
            return format!(
                "{}　{}",
                self.title(),
                tr!(
                    "Shift で並べ替えに追加",
                    "Shift to add a sort column",
                    "按 Shift 添加排序列",
                    "Shift로 정렬 열 추가"
                )
            );
        }
        let keys = self.keys();
        if keys.is_empty() {
            self.title().into()
        } else {
            format!("{}　{keys}", self.title())
        }
    }
}

#[derive(Default)]
pub(super) struct Chrome {
    pub(super) sidebar: sidebar::Sidebar,
    pub(super) folders: bool,
    narrow_folders: bool,
    narrow: bool,
    badge: Option<egui::TextureHandle>,
    group: Option<usize>,
    cursor: Option<usize>,
    palette: bool,
    query: String,
    settings: bool,
    composing: bool,
    last_tab: Option<(u64, u32)>,
    scroll_cursor: bool,
}

impl App {
    fn enabled(&self, cmd: Command) -> bool {
        let tab = self.index().map(|i| &self.tabs[i]);
        let idle = tab.filter(|t| t.pending.is_none() && !self.link.locked(t.id));
        let view = idle.and_then(|t| t.current.as_ref()).map(|s| &s.view);
        let selected = idle.is_some_and(|t| t.grid.cursor().is_some()) && view.is_some();
        match cmd {
            Open | Path | Folder | Sidebar | Palette | Settings => true,
            Close => tab.is_some_and(|t| !self.link.locked(t.id)),
            Next | Previous => self.tabs.len() > 1,
            Import => idle.is_some_and(|t| t.path.is_some()),
            Compare => {
                self.tabs
                    .iter()
                    .flat_map(|t| std::iter::once(t).chain(&t.siblings))
                    .map(Tab::comparable)
                    .sum::<usize>()
                    >= 2
            }
            Nisaba => {
                !self.link.busy()
                    && idle
                        .and_then(Tab::original_source)
                        .is_some_and(|s| matches!(s.delimiter, ',' | '\t'))
            }
            Send => selected && !self.link.busy(),
            Export => view.is_some() && !self.link.receiving_table(),
            Copy | CopyHeaders | Detail => selected,
            Original => view.is_some_and(|v| !v.order.is_empty()),
            Clear => view.is_some_and(|v| v.cols.iter().any(|c| !c.filters.is_empty())),
            _ => view.is_some(),
        }
    }
    fn checked(&self, c: Command) -> bool {
        let tab = self.index().map(|i| &self.tabs[i]);
        let detail = tab.is_some_and(|t| t.grid.detail_open());
        match c {
            Sidebar => self.chrome.show_folders(),
            Detail => detail,
            Table => !detail && tab.is_some(),
            Asc | Desc => tab.is_some_and(|t| {
                t.current
                    .as_ref()
                    .is_some_and(|s| s.view.order.contains(&(t.selected, c == Desc)))
            }),
            Import => tab.is_some_and(|t| t.settings),
            _ => false,
        }
    }
    fn close(&mut self, id: u64) {
        if self.link.locked(id) {
            return;
        }
        if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
            self.tabs.remove(i);
            if self.active == id {
                self.active = self
                    .tabs
                    .get(i)
                    .or_else(|| self.tabs.last())
                    .map_or(0, |t| t.id);
            }
        }
    }
    fn dispatch(&mut self, ctx: &Context, c: Command) -> Option<Action> {
        if !self.enabled(c) {
            return None;
        }
        ctx.request_repaint();
        match c {
            Open => self.open_picker(ctx),
            Path => self.open_by_path = true,
            Folder => {
                if let Some(p) = rfd::FileDialog::new().pick_folder() {
                    self.chrome.add_folder(p);
                }
            }
            Sidebar => {
                self.chrome.set_folders(!self.chrome.show_folders());
                if self.chrome.show_folders()
                    && self.chrome.sidebar.is_empty()
                    && let Some(parent) = self
                        .index()
                        .and_then(|i| self.tabs[i].file_path()?.parent())
                {
                    self.chrome.sidebar.add(if parent.as_os_str().is_empty() {
                        PathBuf::from(".")
                    } else {
                        parent.to_path_buf()
                    });
                }
            }
            Palette => {
                self.chrome.palette = true;
                self.chrome.query.clear();
                self.chrome.cursor = Some(0);
            }
            Settings => self.chrome.settings = true,
            Close => self.close(self.active),
            Previous | Next => {
                let n = self.tabs.len();
                self.active = self.tabs[(self.index()? + if c == Next { 1 } else { n - 1 }) % n].id;
            }
            Nisaba | Send => self.send_nisaba(c == Send),
            Compare => self.comparing = true,
            Export => self.saving = true,
            Duplicate => return Some(Action::Duplicate),
            _ => {
                let idx = self.index()?;
                let t = &mut self.tabs[idx];
                if c == Import {
                    t.settings = !t.settings;
                    return None;
                }
                let s = t.current.as_ref()?;
                let i = t.selected.min(s.view.cols.len() - 1);
                match c {
                    Detach => self.spawn = Some(t.fork(&self.queue, ctx)),
                    Copy | CopyHeaders => {
                        t.grid
                            .copy_selection(ctx, &s.table.names, &t.page.rows, c == CopyHeaders)
                    }
                    Table | Detail => t.grid.set_detail(c == Detail),
                    Values => return Some(values_action(s, i)),
                    Filter => t.focus_filter = true,
                    Clear | Original | Asc | Desc => {
                        let mut v = s.view.clone();
                        if c == Clear {
                            for col in &mut v.cols {
                                col.filters.clear();
                            }
                        } else {
                            if c == Original || !ctx.input(|i| i.modifiers.shift) {
                                v.order.clear();
                            }
                            if c != Original {
                                v.order.retain(|p| p.0 != i);
                                v.order.push((i, c == Desc));
                            }
                        }
                        v.page = 0;
                        return Some(Action::Change(v));
                    }
                    _ => unreachable!(),
                }
            }
        }
        None
    }
}

fn step(cursor: Option<usize>, count: usize, key: Key) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match key {
        Key::Home => 0,
        Key::End => count - 1,
        Key::ArrowDown => cursor.map_or(0, |i| (i + 1) % count),
        _ => cursor.map_or(count - 1, |i| (i + count - 1) % count),
    })
}
impl Chrome {
    pub(super) fn add_folder(&mut self, path: PathBuf) {
        self.sidebar.add(path);
        // Startup arguments arrive before we know the window width.
        self.folders = true;
        self.narrow_folders = true;
    }

    fn show_folders(&self) -> bool {
        if self.narrow {
            self.narrow_folders
        } else {
            self.folders
        }
    }

    fn folder_panel(
        &mut self,
        ctx: &Context,
        id: egui::Id,
        placement: &mut Placement,
        active: Option<&std::path::Path>,
    ) -> Option<PathBuf> {
        const MIN_MAIN: f32 = 320.;
        let available = ctx.available_rect();
        let max_width = (available.width() - MIN_MAIN).clamp(MIN_FOLDER_WIDTH, MAX_FOLDER_WIDTH);
        let divider = id.with("divider");
        // Read this frame's drag before laying out either pane. A temporary
        // reduction in window size must not overwrite the user's chosen width.
        if let Some(r) = ctx.read_response(divider)
            && (r.dragged_by(egui::PointerButton::Primary)
                || r.drag_stopped_by(egui::PointerButton::Primary))
            && let Some(pos) = r.interact_pointer_pos()
        {
            placement.set_folder_width(
                ctx,
                (pos.x - available.left()).clamp(MIN_FOLDER_WIDTH, max_width),
            );
        }
        let width = placement
            .folder_width()
            .unwrap_or((available.width() * 0.32).min(232.))
            .clamp(MIN_FOLDER_WIDTH, max_width);
        egui::SidePanel::left(id)
            .frame(egui::Frame::NONE)
            .resizable(false)
            .exact_width(width)
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                ui.painter().rect_filled(rect, 0., surface(ui));
                let file = self.sidebar.show(ui, active);
                let x = rect.right();
                let radius = ui.style().interaction.resize_grab_radius_side;
                let grab = Rect::from_x_y_ranges(x - radius..=x + radius, rect.y_range());
                ui.set_clip_rect(available);
                let handle = ui
                    .interact(grab, divider, Sense::click_and_drag())
                    .on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal);
                let stroke = if handle.hovered() || handle.dragged() {
                    Stroke::new(2_f32, accent(ui))
                } else {
                    rule(ui)
                };
                ui.painter()
                    .vline(x - stroke.width / 2., rect.y_range(), stroke);
                file
            })
            .inner
    }

    fn set_folders(&mut self, show: bool) {
        if self.narrow {
            self.narrow_folders = show;
        } else {
            self.folders = show;
        }
    }
    fn menu(&mut self, group: Option<usize>) {
        self.group = group;
        self.cursor = None;
    }
    fn filtered(&self) -> Vec<Command> {
        let query = self.query.trim().to_lowercase();
        GROUPS
            .iter()
            .flat_map(|g| g.iter().copied())
            .filter(|&c| c != Palette && c.hint().to_lowercase().contains(&query))
            .fold(Vec::new(), |mut v, c| {
                if !v.contains(&c) {
                    v.push(c);
                }
                v
            })
    }
    fn keyboard(&mut self, ctx: &Context, blocked: bool) -> Option<Command> {
        if blocked || !ctx.input(|i| i.focused) {
            self.menu(None);
            self.composing = false;
            return None;
        }
        let mut ime = self.composing;
        ctx.input(|i| {
            for e in &i.events {
                if let Event::Ime(ev) = e {
                    self.composing = matches!(ev,egui::ImeEvent::Preedit(t) if !t.is_empty());
                    ime |= matches!(ev, egui::ImeEvent::Preedit(_) | egui::ImeEvent::Commit(_));
                }
            }
        });
        if ime {
            return None;
        }
        let mut cmd = None;
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                let Event::Key {
                    key,
                    pressed: true,
                    modifiers: m,
                    repeat,
                    ..
                } = e
                else {
                    return self.group.is_none()
                        || !matches!(
                            e,
                            Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_)
                        );
                };
                if *key == Key::F10 && m.is_none() && !self.palette {
                    if !repeat {
                        self.menu(if self.group.is_some() { None } else { Some(0) });
                    }
                    return false;
                }
                if self.palette || self.group.is_some() {
                    let group = self.group;
                    let items = if let Some(g) = group {
                        GROUPS[g].to_vec()
                    } else {
                        self.filtered()
                    };
                    match key {
                        Key::Escape => {
                            self.menu(None);
                            self.palette = false;
                        }
                        Key::ArrowLeft | Key::ArrowRight if group.is_some() => self.menu(Some(
                            (group.unwrap() + if *key == Key::ArrowRight { 1 } else { 5 }) % 6,
                        )),
                        Key::ArrowDown | Key::ArrowUp | Key::Home | Key::End
                            if group.is_some() || matches!(key, Key::ArrowDown | Key::ArrowUp) =>
                        {
                            self.cursor = step(self.cursor, items.len(), *key);
                            self.scroll_cursor = true;
                        }
                        Key::Enter | Key::Space if *key == Key::Enter || group.is_some() => {
                            if !repeat {
                                cmd = self.cursor.or(Some(0)).and_then(|n| items.get(n).copied());
                            }
                        }
                        _ => return self.palette,
                    }
                    return false;
                }
                if m.command
                    && !m.alt
                    && *key != Key::C
                    && let Some(c) = GROUPS
                        .iter()
                        .flat_map(|g| g.iter().copied())
                        .find(|c| c.key() == Some((*key, m.shift)))
                {
                    if !repeat {
                        cmd = Some(c);
                    }
                    return false;
                }
                true
            })
        });
        cmd
    }
}

fn surface(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(42, 36, 51)
    } else {
        Color32::from_rgb(247, 244, 250)
    }
}
fn rule(ui: &Ui) -> Stroke {
    Stroke::new(
        1_f32,
        if ui.visuals().dark_mode {
            Color32::from_rgb(70, 61, 82)
        } else {
            Color32::from_rgb(225, 218, 234)
        },
    )
}
fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(17., 18.), Sense::hover());
    ui.painter()
        .vline(rect.center().x, rect.y_range(), rule(ui));
}
fn row(ui: &mut Ui, h: f32, bg: Color32, draw: impl FnOnce(&mut Ui)) {
    let rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), h));
    ui.painter().rect_filled(rect, 0., bg);
    ui.painter()
        .hline(rect.x_range(), rect.bottom() - 0.5, rule(ui));
    ui.allocate_ui_with_layout(rect.size(), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        ui.add_space(9.);
        draw(ui);
    });
}

fn tool(ui: &mut Ui, c: Command, enabled: bool, selected: bool, label: &str) -> bool {
    let font = FontId::proportional(12.);
    let text_width = ui
        .painter()
        .layout_no_wrap(label.into(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let width = if label.is_empty() {
        33.
    } else {
        37. + text_width
    };
    let (rect, r) = ui.allocate_exact_size(
        vec2(width, 32.),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let active = selected && matches!(c, Table | Detail);
    let mut color = if active {
        Color32::WHITE
    } else if selected || matches!(c, Export | Nisaba) {
        accent(ui)
    } else {
        ui.visuals().text_color()
    };
    if active {
        ui.painter().rect_filled(rect.shrink(2.), 6., PURPLE);
    } else if selected || enabled && (r.hovered() || r.has_focus()) {
        ui.painter()
            .rect_filled(rect.shrink(1.), 6., ui.visuals().selection.bg_fill);
    }
    if !enabled {
        color = color.gamma_multiply(0.42);
    }
    let size = if label.is_empty() { 18. } else { 15. };
    let center = pos2(rect.left() + 16.5, rect.center().y);
    icons::paint(
        ui,
        Rect::from_center_size(center, vec2(size, size)),
        c.glyph(),
        color,
    );
    if !label.is_empty() {
        ui.painter().text(
            pos2(rect.left() + 28., center.y),
            Align2::LEFT_CENTER,
            label,
            font,
            color,
        );
    }
    let r = if enabled {
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        r
    };
    let hint = match c {
        Compare if !enabled => tr!(
            "読み込み済みの表が2つ必要です",
            "Load two tables to compare them",
            "需要先加载两个表格",
            "비교하려면 표 두 개를 불러오세요"
        ),
        Nisaba if !enabled => tr!(
            "CSV・TSV・区切り形式の TXT の原本に対応",
            "Requires a CSV, TSV or delimited TXT source",
            "需要 CSV、TSV 或分隔 TXT 原件",
            "CSV, TSV 또는 구분된 TXT 원본 필요"
        ),
        Detail | Copy if !enabled => tr!(
            "セルを選択してください",
            "Select a cell",
            "请选择单元格",
            "셀을 선택하세요"
        ),
        _ => "",
    };
    let text = if hint.is_empty() {
        c.hint()
    } else {
        format!("{}\n{hint}", c.hint())
    };
    r.on_hover_text(text).clicked() && enabled
}

fn tab_close_button(ui: &mut Ui, rect: Rect, id: egui::Id, title: &str, enabled: bool) -> bool {
    let mut color = muted(ui);
    let clicked = if enabled {
        let response = ui
            .interact(rect, id, Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_ui(|ui| {
                ui.label(trf!(
                    "「{title}」を閉じる",
                    "Close “{title}”",
                    "关闭“{title}”",
                    "‘{title}’ 닫기"
                ));
            });
        if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(rect, 5., rule(ui).color);
            color = accent(ui);
        }
        response.clicked() || response.middle_clicked()
    } else {
        color = color.gamma_multiply(0.42);
        false
    };
    icons::paint(ui, rect.shrink(3.), Close.glyph(), color);
    clicked
}

impl App {
    pub(super) fn header(&mut self, ctx: &Context, shared: &mut Shared) -> Option<Action> {
        self.chrome.narrow = ctx.screen_rect().width() < 720.;
        let blocked = self.saving
            || self.comparing
            || self.open_by_path
            || self.chrome.settings
            || (shared.about == self.viewport && shared.updates.visible())
            || self.tabs.iter().any(|t| t.tables.ui.visible())
            || ctx.memory(|m| m.any_popup_open());
        let mut cmd = self.chrome.keyboard(ctx, blocked);
        let mut x = 0.;
        let mut y = 0.;
        egui::TopBottomPanel::top(self.viewport.0.with("header"))
            .frame(egui::Frame::NONE.fill(ctx.style().visuals.panel_fill))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                let width = ui.available_width();
                let compact = width < 620.;
                row(ui, 43., surface(ui), |ui| {
                    let badge = self.chrome.badge.get_or_insert_with(|| {
                        ctx.load_texture(
                            "seere-badge",
                            egui::ColorImage::from_rgba_unmultiplied(
                                [256, 256],
                                include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba")),
                            ),
                            egui::TextureOptions::LINEAR,
                        )
                    });
                    ui.image((badge.id(), vec2(27., 27.)));
                    if !compact {
                        ui.add_space(7.);
                        ui.label(RichText::new("seere").size(19.).color(accent(ui)).strong());
                        ui.add_space(16.);
                    } else {
                        ui.add_space(5.);
                    }
                    let widths = [80., 52., 52., 52., 66., 96.];
                    for (g, title) in heads().into_iter().enumerate() {
                        let w = widths[g] - if compact { 11. } else { 0. };
                        let (rect, r) = ui.allocate_exact_size(vec2(w, 32.), Sense::click());
                        if r.clicked() {
                            self.chrome
                                .menu((self.chrome.group != Some(g)).then_some(g));
                        } else if self.chrome.group.is_some()
                            && r.hovered()
                            && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO)
                            && self.chrome.group != Some(g)
                        {
                            self.chrome.menu(Some(g));
                        }
                        let open = self.chrome.group == Some(g);
                        if open {
                            x = rect.left();
                            y = rect.bottom() + 4.;
                        }
                        if r.hovered() || r.has_focus() || open {
                            ui.painter().rect_filled(
                                rect.shrink(1.),
                                6.,
                                ui.visuals().selection.bg_fill,
                            );
                        }
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            title,
                            FontId::proportional(if compact { 12. } else { 14. }),
                            ui.visuals().text_color(),
                        );
                        r.on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(9.);
                        if tool(ui, Settings, true, false, "") {
                            cmd = Some(Settings);
                        }
                        if shared.updates.notification() {
                            ui.painter()
                                .circle_filled(pos2(width - 14., 12.), 3., accent(ui));
                        }
                        if tool(ui, Palette, true, false, "") {
                            cmd = Some(Palette);
                        }
                    });
                });
                row(ui, 42., ui.visuals().panel_fill, |ui| {
                    let mut button = |ui: &mut Ui, c: Command, label: &str| {
                        if tool(ui, c, self.enabled(c), self.checked(c), label) {
                            cmd = Some(c);
                        }
                    };
                    button(ui, Open, "");
                    button(ui, Export, "");
                    divider(ui);
                    button(ui, Copy, "");
                    if width >= 600. {
                        button(ui, Duplicate, "");
                    }
                    divider(ui);
                    button(ui, Filter, "");
                    if width >= 680. {
                        divider(ui);
                        for c in [Asc, Desc, Values, Compare] {
                            button(ui, c, "");
                        }
                    } else if width >= 560. {
                        button(ui, Compare, "");
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(10.);
                        button(ui, Detail, tr!("詳細", "Details", "详情", "상세"));
                        button(ui, Table, Table.title());
                        divider(ui);
                        button(ui, Nisaba, Nisaba.title());
                        if width > 840. {
                            ui.add_space(14.);
                            ui.label(
                                RichText::new(tr!(
                                    "読み取り専用",
                                    "Read-only",
                                    "只读",
                                    "읽기 전용"
                                ))
                                .color(muted(ui))
                                .size(12.),
                            );
                        }
                    });
                });
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(10, 0))
                    .show(ui, |ui| {
                        shared.languages.notice(ui);
                        self.link_notice(ui);
                    });
            });
        if self.chrome.show_folders() {
            let active = self.index().and_then(|i| self.tabs[i].file_path());
            if let Some(path) = self.chrome.folder_panel(
                ctx,
                self.viewport.0.with("folders"),
                &mut self.placement,
                active,
            ) {
                self.select_file(ctx, path);
            }
        }
        self.tab_bar(ctx, &mut cmd);
        if let Some(g) = self.chrome.group {
            let response = egui::Area::new(self.viewport.0.with(("menu", g)))
                .order(egui::Order::Foreground)
                .movable(false)
                .fixed_pos(pos2(x.min(ctx.screen_rect().right() - 366.), y))
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width(344.);
                        self.items(ui, GROUPS[g], &mut cmd);
                    });
                });
            if response.response.clicked_elsewhere()
                && ctx.input(|i| i.pointer.interact_pos().is_none_or(|p| p.y > 43.))
            {
                self.chrome.menu(None);
            }
        }
        if self.chrome.palette {
            let modal = egui::Modal::new(self.viewport.0.with("palette")).show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 60.).min(470.));
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.chrome.query)
                        .return_key(None)
                        .desired_width(f32::INFINITY)
                        .hint_text(Palette.title()),
                );
                r.request_focus();
                if r.changed() {
                    self.chrome.cursor = Some(0);
                    self.chrome.scroll_cursor = true;
                }
                let items = self.chrome.filtered();
                egui::ScrollArea::vertical()
                    .max_height((ctx.screen_rect().height() - 140.).min(375.))
                    .show(ui, |ui| {
                        self.items(ui, &items, &mut cmd);
                    });
            });
            if modal.should_close() {
                self.chrome.palette = false;
            }
        }
        if self.chrome.settings {
            let mut close = false;
            let modal = egui::Modal::new(self.viewport.0.with("settings")).show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 64.).min(430.));
                ui.heading(tr!("設定", "Settings", "设置", "설정"));
                ui.horizontal(|ui| {
                    shared.languages.menu(ui);
                    let dark = ui.visuals().dark_mode;
                    if ui
                        .selectable_label(!dark, tr!("ライト", "Light", "浅色", "라이트"))
                        .clicked()
                    {
                        ctx.set_theme(egui::Theme::Light);
                    }
                    if ui
                        .selectable_label(dark, tr!("ダーク", "Dark", "深色", "다크"))
                        .clicked()
                    {
                        ctx.set_theme(egui::Theme::Dark);
                    }
                });
                ui.separator();
                ui.strong("nisaba");
                self.link_settings(ui);
                ui.separator();
                ui.horizontal(|ui| {
                    if !shared.updates.visible() {
                        shared.updates.header(ui);
                        if shared.updates.visible() {
                            shared.about = self.viewport;
                            close = true;
                        }
                    }
                    close |= ui.button(tr!("閉じる", "Close", "关闭", "닫기")).clicked();
                });
            });
            if modal.should_close() || close {
                self.chrome.settings = false;
            }
        }
        self.chrome.scroll_cursor = false;
        if let Some(c) = cmd
            && self.enabled(c)
        {
            self.chrome.menu(None);
            self.chrome.palette = false;
            return self.dispatch(ctx, c);
        }
        None
    }

    fn items(&self, ui: &mut Ui, items: &[Command], cmd: &mut Option<Command>) {
        ui.spacing_mut().item_spacing.y = 1.;
        for (i, &c) in items.iter().enumerate() {
            let enabled = self.enabled(c);
            let selected = self.chrome.cursor == Some(i);
            let (rect, r) = ui.allocate_exact_size(
                vec2(ui.available_width(), 32.),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let mut color = ui.visuals().text_color();
            if selected || r.hovered() && enabled {
                ui.painter()
                    .rect_filled(rect, 5., ui.visuals().selection.bg_fill);
            }
            if selected && self.chrome.scroll_cursor {
                r.scroll_to_me(None);
            }
            if !enabled {
                color = color.gamma_multiply(0.5);
            }
            let y = rect.center().y;
            icons::paint(
                ui,
                Rect::from_center_size(pos2(rect.left() + 18., y), vec2(16., 16.)),
                c.glyph(),
                if self.checked(c) { accent(ui) } else { color },
            );
            ui.painter().text(
                pos2(rect.left() + 36., y),
                Align2::LEFT_CENTER,
                c.title(),
                FontId::proportional(13.),
                color,
            );
            ui.painter().text(
                pos2(rect.right() - 10., y),
                Align2::RIGHT_CENTER,
                c.keys(),
                FontId::proportional(12.),
                color,
            );
            let r = if c == Send {
                r.on_hover_text(nisaba::selection_hint())
            } else {
                r
            };
            if enabled && r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                *cmd = Some(c);
            }
        }
    }

    fn tab_bar(&mut self, ctx: &Context, cmd: &mut Option<Command>) {
        let mut close = None;
        egui::TopBottomPanel::top(self.viewport.0.with("tabs"))
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let bg = if ui.visuals().dark_mode {
                    Color32::from_rgb(50, 43, 60)
                } else {
                    Color32::from_rgb(239, 235, 244)
                };
                row(ui, 42., bg, |ui| {
                    if tool(ui, Sidebar, true, self.chrome.show_folders(), "") {
                        *cmd = Some(Sidebar);
                    }
                    let available = (ui.available_width() - 77.).max(110.);
                    ui.allocate_ui_with_layout(
                        vec2(available, 42.),
                        Layout::top_down(Align::Min),
                        |ui| {
                            egui::ScrollArea::horizontal()
                                .id_salt("file-tabs")
                                .auto_shrink([false, false])
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.set_height(42.);
                                        for t in &self.tabs {
                                            let active = t.id == self.active;
                                            let font = FontId::proportional(13.);
                                            let color = if active { accent(ui) } else { muted(ui) };
                                            let mut job = egui::text::LayoutJob::simple_singleline(
                                                t.title.clone(),
                                                font,
                                                color,
                                            );
                                            job.wrap.max_rows = 1;
                                            // Reserve space for the icon, status dot and close button.
                                            let padding = 78.;
                                            job.wrap.max_width =
                                                (available - padding - 8.).clamp(24., 174.);
                                            job.wrap.break_anywhere = true;
                                            let text = ui.painter().layout_job(job);
                                            let (rect, _) = ui.allocate_exact_size(
                                                vec2(text.size().x + padding, 40.),
                                                Sense::hover(),
                                            );
                                            let tab = Rect::from_min_max(
                                                rect.min + vec2(1., 3.),
                                                rect.max + vec2(-1., 1.),
                                            );
                                            let close_rect = Rect::from_center_size(
                                                tab.right_center() - vec2(16., 0.),
                                                vec2(22., 22.),
                                            );
                                            let id = ui.id().with(("tab", t.id));
                                            let r = ui.interact(
                                                rect.with_max_x(close_rect.left()),
                                                id,
                                                Sense::click(),
                                            );
                                            if active || ui.rect_contains_pointer(tab) {
                                                ui.painter().rect_filled(
                                                    tab,
                                                    egui::CornerRadius {
                                                        nw: 7,
                                                        ne: 7,
                                                        sw: 0,
                                                        se: 0,
                                                    },
                                                    if active {
                                                        ui.visuals().panel_fill
                                                    } else {
                                                        ui.visuals().selection.bg_fill
                                                    },
                                                );
                                            }
                                            if active {
                                                ui.painter().hline(
                                                    tab.shrink(5.).x_range(),
                                                    tab.top() + 1.,
                                                    Stroke::new(2_f32, color),
                                                );
                                                let visible_key = Some((t.id, available as u32));
                                                if self.chrome.last_tab != visible_key {
                                                    ui.scroll_to_rect(rect, None);
                                                    self.chrome.last_tab = visible_key;
                                                }
                                            }
                                            let center = pos2(tab.left() + 18., tab.center().y);
                                            if t.pending.is_some() {
                                                egui::Spinner::new().paint_at(
                                                    ui,
                                                    Rect::from_center_size(center, vec2(14., 14.)),
                                                );
                                            } else {
                                                icons::paint(
                                                    ui,
                                                    Rect::from_center_size(center, vec2(15., 15.)),
                                                    "table-2",
                                                    color,
                                                );
                                            }
                                            ui.painter().galley(
                                                pos2(
                                                    tab.left() + 32.,
                                                    center.y - text.size().y / 2.,
                                                ),
                                                text,
                                                color,
                                            );
                                            if t.temporary || t.changed.is_some() {
                                                ui.painter().circle_filled(
                                                    pos2(close_rect.left() - 8., center.y),
                                                    3.5,
                                                    if t.temporary {
                                                        color
                                                    } else {
                                                        ui.visuals().warn_fg_color
                                                    },
                                                );
                                            }
                                            if r.clicked() {
                                                self.active = t.id;
                                            }
                                            let clicked_close = tab_close_button(
                                                ui,
                                                close_rect,
                                                id.with("close"),
                                                &t.title,
                                                !self.link.locked(t.id),
                                            );
                                            if clicked_close || r.middle_clicked() {
                                                close = Some(t.id);
                                            }
                                            r.on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .on_hover_text(t.path.as_ref().map_or_else(
                                                    || t.title.clone(),
                                                    |p| p.display().to_string(),
                                                ));
                                        }
                                        let (rect, r) =
                                            ui.allocate_exact_size(vec2(32., 32.), Sense::click());
                                        if r.hovered() {
                                            ui.painter().rect_filled(
                                                rect,
                                                5.,
                                                ui.visuals().selection.bg_fill,
                                            );
                                        }
                                        icons::paint(
                                            ui,
                                            rect.shrink(8.),
                                            "plus",
                                            ui.visuals().text_color(),
                                        );
                                        if r.on_hover_text(Open.hint()).clicked() {
                                            *cmd = Some(Open);
                                        }
                                    });
                                });
                        },
                    );
                    if tool(ui, Detach, self.enabled(Detach), false, "") {
                        *cmd = Some(Detach);
                    }
                    if tool(ui, Close, self.enabled(Close), false, "") {
                        *cmd = Some(Close);
                    }
                });
            });
        if let Some(id) = close {
            self.close(id);
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Modifiers, ViewportId};
    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }
    fn input(c: &mut Chrome, events: Vec<Event>, blocked: bool) -> (Option<Command>, Vec<Event>) {
        let ctx = Context::default();
        let mut result = None;
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                result = Some((c.keyboard(ctx, blocked), ctx.input(|i| i.events.clone())));
            },
        );
        result.unwrap()
    }
    #[test]
    fn folder_divider_tracks_drag_and_restores_width_after_window_shrinks() {
        let ctx = Context::default();
        let mut chrome = Chrome::default();
        let mut placement = Placement::default();
        let mut frame = |width, x, press: Option<bool>| {
            let pos = pos2(x, 130.);
            let mut events = vec![Event::PointerMoved(pos)];
            if let Some(pressed) = press {
                events.push(Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 480.))),
                events,
                ..Default::default()
            };
            let mut edge = 0.;
            let out = ctx.run(input, |ctx| {
                assert_eq!(
                    chrome.folder_panel(ctx, egui::Id::new("folders"), &mut placement, None),
                    None
                );
                edge = ctx.available_rect().left();
            });
            (edge, out.platform_output.cursor_icon)
        };
        assert_eq!(frame(1000., 231., None).0, 232.);
        assert_eq!(
            frame(1000., 231., None).1,
            egui::CursorIcon::ResizeHorizontal
        );
        frame(1000., 231., Some(true));
        assert_eq!(frame(1000., 900., None).0, 416.);
        assert_eq!(frame(1000., 350., Some(false)).0, 350.);
        assert_eq!(frame(500., 100., None).0, 180.);
        assert_eq!(frame(1000., 100., None).0, 350.);
        frame(1000., 351., Some(true));
        assert_eq!(frame(1000., 80., None).0, 168.);
        assert_eq!(frame(1000., 80., Some(false)).0, 168.);
    }

    #[test]
    fn label_close_targets_its_tab_without_switching_to_it() -> anyhow::Result<()> {
        let ctx = Context::default();
        let mut app = App::new(
            Rc::new(Queue::start()?),
            nisaba::Link::new(),
            ViewportId::ROOT,
        );
        app.tabs = (1..=3)
            .map(|id| Tab::new(id, format!("file{id}")))
            .collect();
        app.tabs[0].temporary = true;
        app.active = 3;
        let frame = |app: &mut App, events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800., 480.))),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| app.tab_bar(ctx, &mut None))
        };
        let click = |app: &mut App, label, offset, button| {
            let output = frame(app, vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => Some(
                        Rect::from_min_size(t.pos, t.galley.size()).right_center()
                            + vec2(offset, 0.),
                    ),
                    _ => None,
                })
                .expect("visible tab label");
            for pressed in [true, false] {
                frame(
                    app,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
        };
        use egui::PointerButton::{Middle, Primary};
        click(&mut app, "file1", 28., Primary);
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.tabs[0].id, 2);
        assert_eq!(app.active, 3);
        click(&mut app, "file2", -8., Primary);
        assert_eq!(app.active, 2);
        click(&mut app, "file2", 28., Primary);
        assert_eq!(app.active, 3);
        click(&mut app, "file3", -8., Middle);
        assert!(app.tabs.is_empty());
        assert_eq!(app.active, 0);
        Ok(())
    }

    #[test]
    fn navigation_consumes_keys_before_grid_and_only_in_its_window() {
        let mut main = Chrome::default();
        let mut detached = Chrome::default();
        let press = |k| key(k, Modifiers::NONE);
        let (cmd, events) = input(
            &mut detached,
            vec![
                press(Key::F10),
                press(Key::ArrowLeft),
                press(Key::ArrowDown),
                press(Key::Enter),
            ],
            false,
        );
        assert_eq!(cmd, Some(Detach));
        assert!(events.is_empty());
        assert_eq!(detached.group, Some(5));
        assert_eq!(
            input(&mut main, vec![press(Key::ArrowRight)], false)
                .1
                .len(),
            1
        );
        assert_eq!(main.group, None);
        assert!(
            input(
                &mut detached,
                vec![
                    press(Key::ArrowRight),
                    press(Key::ArrowUp),
                    press(Key::Escape)
                ],
                false
            )
            .1
            .is_empty()
        );
        assert_eq!(detached.group, None);
    }

    #[test]
    fn shortcuts_match_hints_and_do_not_steal_text_or_dialog_keys() {
        let mut c = Chrome::default();
        for cmd in [
            Open, Folder, Close, Sidebar, Filter, Next, Previous, Detach, Palette,
        ] {
            let (k, shift) = cmd.key().unwrap();
            let mods = Modifiers {
                shift,
                ..Modifiers::COMMAND
            };
            let (trigger, events) = input(&mut c, vec![key(k, mods)], false);
            assert_eq!(trigger, Some(cmd));
            assert!(cmd.hint().ends_with(&cmd.keys()) && events.is_empty());
            assert_eq!(input(&mut c, vec![key(k, mods)], true).0, None);
        }
        assert_eq!(
            input(
                &mut c,
                vec![Event::Copy, key(Key::C, Modifiers::COMMAND)],
                false
            )
            .1
            .len(),
            2
        );
        c.palette = true;
        assert_eq!(
            input(
                &mut c,
                vec![
                    Event::Ime(egui::ImeEvent::Preedit("表".into())),
                    key(Key::Enter, Modifiers::NONE)
                ],
                false
            )
            .0,
            None
        );
        assert_eq!(
            input(
                &mut c,
                vec![
                    Event::Ime(egui::ImeEvent::Commit("表".into())),
                    key(Key::Enter, Modifiers::NONE)
                ],
                false
            )
            .0,
            None
        );
        c.query = Detach.title().into();
        assert_eq!(
            input(&mut c, vec![key(Key::Enter, Modifiers::NONE)], false).0,
            Some(Detach)
        );
    }

    #[test]
    fn fork_keeps_snapshot_and_catalog_but_owns_selection_commands_and_tabs() -> anyhow::Result<()>
    {
        let ctx = Context::default();
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("明細.tsv");
        let bytes = include_bytes!("../../examples/multiple-tables.tsv");
        std::fs::write(&path, bytes)?;
        let mut main = App::new(
            Rc::new(Queue::start()?),
            nisaba::Link::new(),
            ViewportId::ROOT,
        );
        let wait = |t: &mut Tab| {
            let start = std::time::Instant::now();
            while t.pending.is_some() {
                assert!(start.elapsed().as_secs() < 15);
                t.poll();
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(t.error.is_empty(), "{}", t.error);
        };
        main.open(&ctx, path.clone(), Default::default());
        wait(&mut main.tabs[0]);
        main.tabs[0].grid.focus_row(0, 0);
        main.dispatch(&ctx, Detach);
        let mut child = App::new(
            main.queue.clone(),
            main.link.child(),
            ViewportId::from_hash_of("child"),
        );
        let mut fork = main.spawn.take().unwrap();
        wait(&mut fork);
        assert_eq!(fork.page.rows, main.tabs[0].page.rows);
        assert_eq!(fork.comparable(), 2);
        assert_ne!(fork.table_key(), main.tabs[0].table_key());
        child.active = fork.id;
        child.tabs.push(fork);
        assert!(main.enabled(Copy) && !child.enabled(Copy));
        child.tabs[0].grid.focus_row(1, 1);
        child.tabs[0].selected = 1;
        child.dispatch(&ctx, Detail);
        assert!(child.checked(Detail) && !main.checked(Detail));
        assert_eq!(main.tabs[0].grid.cursor(), Some((0, 0)));
        let Some(Action::Change(v)) = child.dispatch(&ctx, Desc) else {
            panic!()
        };
        assert_eq!(v.order, vec![(1, true)]);
        assert!(main.tabs[0].current.as_ref().unwrap().view.order.is_empty());
        main.dispatch(&ctx, Close);
        assert!(main.tabs.is_empty());
        assert_eq!(child.tabs.len(), 1);
        assert!(protected_sources(&child.tabs).contains(&path));
        assert_eq!(std::fs::read(path)?, bytes);
        Ok(())
    }
}
