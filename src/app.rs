mod tables;
use crate::headings::Headings;
use crate::i18n::{self, Language, Languages};
use crate::{ImportOptions, compare_ui::CompareUi, engine::*, grid::Grid, jobs::*, welcome};
use eframe::egui::{self, Button, Color32, ComboBox, Context, Key, RichText, Ui};
use std::path::PathBuf;
use tables::FileTables;

#[path = "update_ui.rs"]
mod update_ui;

const PURPLE: Color32 = Color32::from_rgb(112, 60, 106);
const TINT: Color32 = Color32::from_rgb(240, 233, 252);
const GRAY: Color32 = Color32::from_rgb(104, 97, 122);
fn primary(text: &str) -> Button<'_> {
    Button::new(RichText::new(text).color(Color32::WHITE).strong()).fill(PURPLE)
}
// Load a face for each script so the language menu and mixed-language
// source data remain readable. Prefer the active locale for shared Han glyphs.
fn setup_fonts(ctx: &Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut scripts = [
        (
            Language::Ja,
            "ja",
            &[
                "C:/Windows/Fonts/meiryo.ttc",
                "C:/Windows/Fonts/YuGothM.ttc",
                "C:/Windows/Fonts/msgothic.ttc",
                "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
                "/System/Library/Fonts/ヒラギノ角ゴシック W4.ttc",
                "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
            ][..],
        ),
        (
            Language::Zh,
            "zh",
            &[
                "C:/Windows/Fonts/msyh.ttc",
                "C:/Windows/Fonts/simsun.ttc",
                "/System/Library/Fonts/PingFang.ttc",
                "/System/Library/Fonts/STHeiti Light.ttc",
                "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
            ][..],
        ),
        (
            Language::Ko,
            "ko",
            &[
                "C:/Windows/Fonts/malgun.ttf",
                "C:/Windows/Fonts/gulim.ttc",
                "/System/Library/Fonts/AppleSDGothicNeo.ttc",
                "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
            ][..],
        ),
    ];
    scripts.sort_by_key(|(lang, ..)| *lang != i18n::language());
    for (_, key, paths) in scripts {
        if let Some(bytes) = paths.iter().find_map(|path| std::fs::read(path).ok()) {
            fonts
                .font_data
                .insert(key.into(), egui::FontData::from_owned(bytes).into());
            for names in fonts.families.values_mut() {
                names.push(key.into());
            }
        }
    }
    if let Ok(bytes) = std::fs::read("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc") {
        let mut data = egui::FontData::from_owned(bytes);
        data.index = match i18n::language() {
            Language::Zh => 2,
            Language::Ko => 1,
            _ => 0,
        };
        fonts.font_data.insert("cjk".into(), data.into());
        for names in fonts.families.values_mut() {
            names.insert(1, "cjk".into());
        }
    }
    ctx.set_fonts(fonts);
}

fn setup(ctx: &Context) {
    setup_fonts(ctx);
    let mut s = (*ctx.style()).clone();
    s.visuals = egui::Visuals::light();
    s.visuals.panel_fill = Color32::WHITE;
    s.visuals.extreme_bg_color = Color32::from_rgb(247, 246, 251);
    s.visuals.widgets.inactive.bg_stroke =
        egui::Stroke::new(1.0_f32, Color32::from_rgb(220, 215, 232));
    s.visuals.faint_bg_color = Color32::from_rgb(249, 248, 252);
    s.visuals.selection.bg_fill = TINT;
    s.visuals.selection.stroke = egui::Stroke::new(1.0_f32, PURPLE);
    s.visuals.widgets.inactive.bg_fill = Color32::from_rgb(245, 243, 249);
    s.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(245, 243, 249);
    s.visuals.widgets.hovered.weak_bg_fill = TINT;
    s.visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, PURPLE);
    s.visuals.override_text_color = None;
    s.spacing.interact_size.y = 27.;
    s.spacing.button_padding = egui::vec2(10., 5.);
    s.spacing.item_spacing = egui::vec2(7., 7.);
    ctx.set_style(s);
}

type Origins = Vec<(String, Snapshot, Vec<(usize, bool)>)>;
struct Tab {
    dataset: u64,
    id: u64,
    title: String,
    path: Option<PathBuf>,
    inputs: Vec<PathBuf>,
    opts: ImportOptions,
    imported: ImportOptions,
    tables: FileTables,
    siblings: Vec<Tab>,
    sheet: Option<String>,
    settings: bool,
    current: Option<Snapshot>,
    pending: Option<Pending>,
    grid: Grid,
    page: Page,
    preview: Vec<String>,
    sheets: Vec<String>,
    fmt: String,
    status: String,
    error: String,
    selected: usize,
    edit_col: usize,
    op: Op,
    term: String,
    jump: usize,
    origins: Origins,
}
fn protected_sources(tabs: &[Tab]) -> Vec<PathBuf> {
    let mut paths = std::collections::BTreeSet::new();
    for tab in tabs {
        paths.extend(tab.path.iter().cloned());
        paths.extend(tab.inputs.iter().cloned());
        for source in tab.current.iter().chain(tab.origins.iter().map(|o| &o.1)) {
            paths.extend(source.table.source.iter().cloned());
        }
    }
    paths.into_iter().collect()
}
impl Tab {
    fn new(id: u64, title: String) -> Self {
        Self {
            id,
            dataset: tables::next_key(),
            title,
            path: None,
            inputs: vec![],
            opts: ImportOptions::default(),
            imported: Default::default(),
            tables: Default::default(),
            siblings: vec![],
            sheet: None,
            settings: false,
            current: None,
            pending: None,
            grid: Grid::default(),
            page: Page::default(),
            preview: vec![],
            sheets: vec![],
            fmt: String::new(),
            status: String::new(),
            error: String::new(),
            selected: 0,
            edit_col: usize::MAX,
            op: Op::default(),
            term: String::new(),
            jump: 1,
            origins: vec![],
        }
    }
    fn run(&mut self, queue: &Queue, ctx: &Context, task: Task) {
        // Remember the inputs before queueing. The original tab can be closed
        // before a duplicate, drill-down, or comparison has finished loading.
        if let Task::Import(_, opts) = &task {
            self.imported = opts.clone();
            self.sheet = opts.sheet.clone();
        }
        if self.inputs.is_empty() {
            self.inputs = match &task {
                Task::Import(p, _) => vec![p.clone()],
                Task::Region(t, _) | Task::Inspect(t, _) | Task::Locate(t, _) => t.source.clone(),
                Task::Compare(a, b, ..) => a
                    .table
                    .source
                    .iter()
                    .chain(&b.table.source)
                    .cloned()
                    .collect(),
                Task::Query(s) | Task::Unique(s, _) | Task::Save(s, ..) => s.table.source.clone(),
            };
        }
        self.status = match task {
            Task::Import(..) => tr!(
                "読み込み待ち",
                "Waiting to import",
                "等待读取",
                "가져오기 대기 중"
            ),
            Task::Save(..) => tr!("出力中", "Exporting", "正在导出", "내보내는 중"),
            Task::Compare(..) => tr!("比較中", "Comparing", "正在比较", "비교 중"),
            Task::Unique(..) => tr!(
                "値を集計中",
                "Counting values",
                "正在统计各值",
                "값 집계 중"
            ),
            _ => tr!("計算中", "Calculating", "正在计算", "계산 중"),
        }
        .into();
        self.error.clear();
        self.pending = Some(queue.submit(task, ctx));
    }
    fn poll(&mut self) {
        let Some(job) = &self.pending else { return };
        let outcome = job.poll(|n| match n {
            Notice::Sheets(names) => {
                if self.sheet.is_none() {
                    self.sheet = names.first().cloned();
                }
                self.sheets = names;
            }
            Notice::Preview(names, rows, fmt) => {
                self.fmt = fmt;
                self.preview = names;
                self.page.rows = rows;
                self.status = tr!(
                    "プレビュー · 全件数未確定",
                    "Preview · Total pending",
                    "预览 · 总行数尚未确定",
                    "미리 보기 · 전체 행 수 미확정"
                )
                .into();
            }
            Notice::Progress(n) => {
                self.status = trf!(
                    "取り込み中 · {n} 行",
                    "Importing · Rows: {n}",
                    "正在导入 · {n} 行",
                    "가져오는 중 · {n}행"
                )
            }
        });
        if let Some(result) = outcome {
            let cancelled = job.cancelled();
            self.pending = None;
            self.status.clear();
            match result {
                Ok(Outcome::Show(mut s, page)) if !cancelled => {
                    self.commit(&mut s, &page);
                    self.fmt = s.table.format.clone();
                    self.sheets = s.table.sheets.clone();
                    self.preview.clear();
                    self.jump = s.view.page + 1;
                    self.current = Some(*s);
                    self.page = page;
                    self.edit_col = usize::MAX;
                }
                Ok(Outcome::Saved(n)) => {
                    self.status = trf!(
                        "{n} 行を出力しました",
                        "Rows exported: {n}",
                        "已导出 {n} 行",
                        "{n}행을 내보냈습니다"
                    )
                }
                _ if cancelled => {
                    self.status = tr!(
                        "処理を中止しました",
                        "Operation stopped",
                        "操作已停止",
                        "작업을 중지했습니다"
                    )
                    .into()
                }
                Err(e) => {
                    self.error = format!("{e:#}");
                    if self.current.is_none() && self.path.is_some() {
                        self.settings = true;
                    }
                }
                _ => {}
            }
            self.stop_switch();
            if self.current.is_none() {
                self.page = Page::default();
                self.preview.clear();
            }
        }
    }
    fn settings(&mut self, ui: &mut Ui) -> bool {
        let mut reload = false;
        ui.horizontal_wrapped(|ui| {
            if self
                .path
                .as_ref()
                .and_then(|p| p.extension())
                .is_some_and(|e| e.eq_ignore_ascii_case("xlsx"))
            {
                ui.label(tr!("シート", "Sheet", "工作表", "시트"));
                let sheet = self
                    .opts
                    .sheet
                    .clone()
                    .or_else(|| self.sheets.first().cloned())
                    .unwrap_or_default();
                ComboBox::from_id_salt("sheet")
                    .selected_text(sheet)
                    .show_ui(ui, |ui| {
                        for name in &self.sheets {
                            ui.selectable_value(&mut self.opts.sheet, Some(name.clone()), name);
                        }
                    });
            } else {
                ComboBox::from_id_salt("encoding")
                    .width(135.)
                    .selected_text(if self.opts.encoding.is_empty() {
                        tr!("文字コード自動", "Auto encoding", "自动检测编码", "인코딩 자동 감지")
                    } else {
                        &self.opts.encoding
                    })
                    .show_ui(ui, |ui| {
                        for e in ["", "UTF-8", "CP932", "UTF-16LE", "UTF-16BE"] {
                            ui.selectable_value(
                                &mut self.opts.encoding,
                                e.into(),
                                if e.is_empty() { tr!("自動", "Auto", "自动", "자동") } else { e },
                            );
                        }
                    });
                let delimiters = [
                    (None, tr!("区切り自動", "Auto delimiter", "自动检测分隔符", "구분 기호 자동 감지")),
                    (Some(','), tr!("カンマ", "Comma", "逗号", "쉼표")),
                    (Some('\t'), tr!("タブ", "Tab", "制表符", "탭")),
                    (Some(';'), tr!("セミコロン", "Semicolon", "分号", "세미콜론")),
                    (Some('|'), tr!("縦棒", "Vertical bar", "竖线", "세로 막대")),
                ];
                ComboBox::from_id_salt("delimiter")
                    .width(155.)
                    .selected_text(
                        delimiters
                            .iter()
                            .find(|x| x.0 == self.opts.delimiter)
                            .unwrap()
                            .1,
                    )
                    .show_ui(ui, |ui| {
                        for (val, name) in delimiters {
                            ui.selectable_value(&mut self.opts.delimiter, val, name);
                        }
                    });
            }
            let mut auto = !self.opts.strict && self.opts.header == Some(1);
            if ui
                .checkbox(&mut auto, tr!("表を自動判定", "Detect tables", "自动检测表格", "표 자동 감지"))
                .on_hover_text(
                    tr!("オフで単一表として読み込みます。区切りテキストは列数を厳密に確認します", "Turn off to read a single table and strictly check column counts in delimited files.", "关闭后按单个表格读取，并严格检查分隔文本的列数。", "끄면 하나의 표로 읽고 구분된 텍스트의 열 수를 엄격하게 검사합니다."),
                )
                .changed()
            {
                self.opts.strict = !auto;
                if auto {
                    self.opts.header = Some(1);
                }
            }
            if !auto {
                let mut header = self.opts.header.is_some();
                if ui.checkbox(&mut header, tr!("見出しあり", "Has headers", "有标题行", "머리글 있음")).changed() {
                    self.opts.header = header.then_some(1);
                }
                if let Some(h) = &mut self.opts.header {
                    ui.add(
                        egui::DragValue::new(h)
                            .range(1..=1_048_576)
                            .prefix(tr!("", "Row ", "第 ", ""))
                            .suffix(tr!(" 行目", "", " 行", "번째 행")),
                    );
                }
            }
            reload = ui.add(primary(tr!("新しいタブで開く", "Open in a new tab", "在新标签页中打开", "새 탭에서 열기"))).clicked();
        });
        reload
    }
}

enum Action {
    Parts(crate::parts_ui::Action),
    Sheet(String),
    Locate(u64, usize),
    New(String, Box<Task>, Origins),
    Reload(PathBuf, ImportOptions),
    Change(View),
    Duplicate,
}

fn filter_term(ui: &mut Ui, term: &mut String) -> bool {
    let id = ui.make_persistent_id("filter_term");
    // egui 0.31 surrenders single-line focus on Enter, even during IME input.
    // A key press can precede Commit by a frame or share its frame in either order.
    let mut composing =
        ui.memory(|m| m.has_focus(id) && m.data.get_temp::<bool>(id).unwrap_or_default());
    let mut ignore_enter = composing;
    ui.input(|input| {
        for event in &input.events {
            match event {
                egui::Event::Ime(egui::ImeEvent::Preedit(text)) => {
                    composing = !text.is_empty();
                    ignore_enter = true;
                }
                egui::Event::Ime(egui::ImeEvent::Commit(_)) => {
                    composing = false;
                    ignore_enter = true;
                }
                egui::Event::Ime(egui::ImeEvent::Disabled) => composing = false,
                egui::Event::Key {
                    key: Key::Enter,
                    repeat: true,
                    ..
                } => ignore_enter = true,
                _ => {}
            }
        }
    });
    let mut edit = egui::TextEdit::singleline(term)
        .id(id)
        .hint_text(tr!("絞り込み条件", "Filter value", "筛选条件", "필터 조건"))
        .desired_width(180.);
    if ignore_enter {
        edit = edit.return_key(None);
    }
    let r = ui.add(edit);
    ui.memory_mut(|m| m.data.insert_temp(id, composing && m.has_focus(id)));
    !ignore_enter && r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

fn filter_label(op: Op, value: &str) -> String {
    if value.is_empty() {
        op.label().into()
    } else {
        format!("{} {value}", op.label())
    }
}

fn filter_scope(s: &Snapshot) -> String {
    let mut terms = Vec::new();
    for (i, col) in s.view.cols.iter().enumerate() {
        if col.filters.is_empty() {
            continue;
        }
        let alternatives = col
            .filters
            .iter()
            .map(|(op, value)| filter_label(*op, value))
            .collect::<Vec<_>>()
            .join(" OR ");
        terms.push(format!("{} ({alternatives})", s.table.names[i]));
    }
    for (i, _, val) in &s.view.pinned {
        terms.push(format!("{} = {}", s.table.names[*i], val));
    }
    if terms.is_empty() {
        tr!("全件", "All rows", "全部行", "전체 행").into()
    } else {
        terms.join(" AND ")
    }
}

fn filter_chips(ui: &mut Ui, names: &[String], cols: &mut [Column]) -> bool {
    let mut changed = false;
    egui::ScrollArea::vertical()
        .id_salt("column_filters")
        .max_height(100.)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let groups = names
                    .iter()
                    .zip(cols)
                    .filter(|(_, c)| !c.filters.is_empty());
                for (group, (name, col)) in groups.enumerate() {
                    if group > 0 {
                        ui.strong("AND");
                    }
                    ui.colored_label(PURPLE, name);
                    let multiple = col.filters.len() > 1;
                    if multiple {
                        ui.label("(");
                    }
                    for (k, (op, value)) in col.filters.iter().enumerate() {
                        if k > 0 {
                            ui.strong("OR");
                        }
                        let label = format!("{} ×", filter_label(*op, value));
                        if ui.button(label).clicked() {
                            col.filters.remove(k);
                            changed = true;
                            break;
                        }
                    }
                    if multiple {
                        ui.label(")");
                    }
                }
            });
        });
    changed
}

fn controls(tab: &mut Tab, ui: &mut Ui, s: &Snapshot) -> Option<Action> {
    let mut a = None;
    let mut v = s.view.clone();
    let i = tab.selected.min(v.cols.len() - 1);
    if tab.edit_col != i {
        tab.edit_col = i;
        (tab.op, tab.term) = v.cols[i].filters.last().cloned().unwrap_or_else(|| {
            (
                if v.cols[i].numeric {
                    Op::Equal
                } else {
                    Op::Contains
                },
                String::new(),
            )
        });
    }
    let mut change = false;
    ui.horizontal_wrapped(|ui| {
        let position = Headings::from(&s.table).position(i);
        ui.label(
            RichText::new(trf!(
                "列 {position}",
                "Column {position}",
                "列 {position}",
                "열 {position}"
            ))
            .color(GRAY),
        );
        ui.add(
            egui::Label::new(RichText::new(&s.table.names[i]).strong().color(PURPLE)).truncate(),
        )
        .on_hover_text(&s.table.names[i]);
        let c = &mut v.cols[i];
        let mut numeric = c.numeric;
        if ui
            .checkbox(
                &mut numeric,
                tr!("数字とする", "Treat as number", "视为数字", "숫자로 처리"),
            )
            .changed()
        {
            c.set_numeric(numeric);
            change = true;
        }
        ui.separator();
        if ui
            .add_enabled(
                c.numeric,
                egui::Checkbox::new(&mut c.sum, tr!("合計", "Sum", "合计", "합계")),
            )
            .on_hover_text(tr!(
                "数字として扱う列を集計",
                "Sum this numeric column",
                "计算该数字列的总和",
                "숫자 열의 합계를 계산합니다"
            ))
            .changed()
        {
            change = true;
        }
        if ui
            .checkbox(
                &mut c.unique,
                tr!("ユニーク件数", "Distinct count", "唯一值数", "고유값 수"),
            )
            .changed()
        {
            change = true;
        }
        if ui
            .button(tr!("値の一覧", "List values", "值列表", "값 목록"))
            .clicked()
        {
            a = Some(Action::New(
                trf!(
                    "一覧 · {}",
                    "Values · {}",
                    "值列表 · {}",
                    "값 목록 · {}",
                    s.table.names[i]
                ),
                Box::new(Task::Unique(s.clone(), i)),
                vec![(
                    tr!("該当行", "Matching rows", "匹配行", "일치하는 행").into(),
                    s.clone(),
                    vec![(i, c.numeric)],
                )],
            ));
        }
        ui.separator();
        for (desc, label) in [
            (false, tr!("昇順", "Ascending", "升序", "오름차순")),
            (true, tr!("降順", "Descending", "降序", "내림차순")),
        ] {
            if ui
                .selectable_label(v.order.contains(&(i, desc)), label)
                .on_hover_text(tr!(
                    "Shift を押しながら追加で複数列順",
                    "Hold Shift to add a column to the sort order",
                    "按住 Shift 添加排序列",
                    "Shift 키를 누른 채 정렬할 열을 추가합니다"
                ))
                .clicked()
            {
                if !ui.input(|i| i.modifiers.shift) {
                    v.order.clear();
                }
                v.order.retain(|p| p.0 != i);
                v.order.push((i, desc));
                change = true;
            }
        }
        if !v.order.is_empty()
            && ui
                .button(tr!("元の順序", "Original order", "原始顺序", "원래 순서"))
                .clicked()
        {
            v.order.clear();
            change = true;
        }
        if ui
            .button(tr!(
                "表示中の表を複製",
                "Duplicate table",
                "复制当前表格",
                "표 복제"
            ))
            .clicked()
        {
            a = Some(Action::Duplicate);
        }
    });
    let has_filters = s.view.cols.iter().any(|c| !c.filters.is_empty());
    ui.horizontal_wrapped(|ui| {
        let c = &mut v.cols[i];
        ComboBox::from_id_salt("filter")
            .width(135.)
            .selected_text(tab.op.label())
            .show_ui(ui, |ui| {
                let mut ops = vec![Op::Equal, Op::NotEqual, Op::Empty, Op::Filled];
                if c.numeric {
                    ops.extend([Op::Greater, Op::AtLeast, Op::Less, Op::AtMost, Op::Invalid]);
                } else {
                    ops.extend([Op::Contains, Op::Prefix, Op::Suffix]);
                }
                for op in ops {
                    ui.selectable_value(&mut tab.op, op, op.label());
                }
            });
        let needs_value = !matches!(tab.op, Op::Empty | Op::Filled | Op::Invalid);
        let enter = needs_value && filter_term(ui, &mut tab.term);
        let value = if needs_value { tab.term.as_str() } else { "" };
        let valid = !needs_value || !value.is_empty();
        let first = c.filters.is_empty();
        let label = if first { tr!("適用", "Apply", "应用", "적용") } else { tr!("置き換え", "Replace", "替换", "바꾸기") };
        let apply = ui.add_enabled(valid, primary(label))
            .on_hover_text(tr!("選択中の列の条件をこの条件だけにします（Enter）", "Replace all filters on this column with this condition (Enter)", "用此条件替换当前列的所有筛选条件 (Enter)", "선택한 열의 모든 조건을 이 조건으로 바꿉니다 (Enter)"))
            .clicked();
        let duplicate = c.filters.iter().any(|(op, s)| *op == tab.op && s == value);
        let append = !first && ui
            .add_enabled(valid && !duplicate, Button::new(tr!("ORで追加", "Add with OR", "以 OR 添加", "OR로 추가")))
            .on_hover_text(tr!("同じ列ではいずれかの条件に合う行を表示し、別の列の条件とは AND で組み合わせます", "Match any condition in this column (OR) and all filtered columns (AND).", "同一列满足任一条件即可 (OR)，不同列需同时满足 (AND)。", "같은 열에서는 하나 이상의 조건을 충족하고(OR) 열 간에는 모든 조건을 충족해야 합니다(AND)."))
            .on_disabled_hover_text(tr!("新しい条件を入力してください", "Enter a new condition", "请输入新条件", "새 조건을 입력하세요"))
            .clicked();
        if append {
            c.filters.push((tab.op, value.to_owned()));
            change = true;
        } else if apply || (enter && valid) {
            c.filters = vec![(tab.op, value.to_owned())];
            change = true;
        }
        if has_filters && ui.button(tr!("列条件を解除", "Clear column filters", "清除列筛选", "열 필터 지우기")).clicked() {
            for col in &mut v.cols {
                col.filters.clear();
            }
            change = true;
        }
    });
    if has_filters {
        change |= filter_chips(ui, &s.table.names, &mut v.cols);
    }
    if !tab.origins.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!(
                "行を選択して元データを表示",
                "Select a row to see its source data",
                "选择一行以查看原始数据",
                "행을 선택하여 원본 데이터 보기"
            ));
            let row = tab.grid.cursor().and_then(|(r, _)| tab.page.rows.get(r));
            for (pos, (label, source, keys)) in tab.origins.iter().enumerate() {
                let present = row
                    .is_some_and(|r| tab.origins.len() == 1 || r.1[keys.len() + 1 + pos].is_some());
                if ui.add_enabled(present, Button::new(label)).clicked() {
                    let mut snapshot = source.clone();
                    snapshot.view.page = 0;
                    for (k, (j, numeric)) in keys.iter().enumerate() {
                        if let Some(value) = &row.unwrap().1[k] {
                            snapshot.view.pinned.push((*j, *numeric, value.clone()));
                        }
                    }
                    a = Some(Action::New(
                        trf!(
                            "明細 · {label}",
                            "Details · {label}",
                            "明细 · {label}",
                            "상세 · {label}"
                        ),
                        Box::new(Task::Query(snapshot)),
                        vec![],
                    ));
                }
            }
        });
    }
    if !s.view.pinned.is_empty() {
        ui.label(
            RichText::new(tr!(
                "選択したグループの明細",
                "Selected group details",
                "所选组的明细",
                "선택한 그룹의 상세 내역"
            ))
            .color(PURPLE),
        );
    }
    if change {
        v.page = 0;
        return Some(Action::Change(v));
    }
    a
}

fn pager(tab: &mut Tab, ui: &mut Ui, s: &Snapshot) -> Option<Action> {
    let mut v = s.view.clone();
    let mut next = v.page + 1;
    let pages = (tab.page.count as usize).div_ceil(v.size).max(1);
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(trf!(
                "{} 件 / 全 {} 件",
                "{} of {} rows",
                "{} 行 / 共 {} 行",
                "{}행 / 전체 {}행",
                tab.page.count,
                s.table.total
            ))
            .strong()
            .color(PURPLE),
        );
        ui.separator();
        ui.label(trf!(
            "{} 列",
            "Columns: {}",
            "{} 列",
            "{}열",
            s.table.names.len()
        ));
        if s.table.page_limit() < 1000 {
            ui.label(tr!(
                "大きな行のため表示件数を制限",
                "Page size limited due to large rows",
                "单行数据过大，已限制每页行数",
                "행 크기가 커서 표시 행 수를 제한합니다"
            ));
        }
        ui.label(if s.view.filtered() {
            tr!(
                "抽出した全行",
                "All matching rows",
                "所有匹配行",
                "일치하는 모든 행"
            )
        } else {
            tr!("全件", "All rows", "全部行", "전체 행")
        });
        ui.separator();
        if ui
            .add_enabled(next > 1, Button::new(tr!("先頭", "First", "首页", "처음")))
            .clicked()
        {
            next = 1;
        }
        if ui
            .add_enabled(
                next > 1,
                Button::new(tr!("前", "Previous", "上一页", "이전")),
            )
            .clicked()
        {
            next -= 1;
        }
        ui.add(egui::DragValue::new(&mut tab.jump).range(1..=pages));
        ui.label(format!("/ {pages}"));
        if ui.button(tr!("移動", "Go", "跳转", "이동")).clicked() {
            next = tab.jump;
        }
        if ui
            .add_enabled(
                next < pages,
                Button::new(tr!("次", "Next", "下一页", "다음")),
            )
            .clicked()
        {
            next += 1;
        }
        if ui
            .add_enabled(
                next < pages,
                Button::new(tr!("末尾", "Last", "末页", "마지막")),
            )
            .clicked()
        {
            next = pages;
        }
        ComboBox::from_id_salt("page_size")
            .width(122.)
            .selected_text(trf!(
                "{} 行/頁",
                "{} rows/page",
                "{} 行/页",
                "페이지당 {}행",
                v.size
            ))
            .show_ui(ui, |ui| {
                let max = s.table.page_limit();
                for n in [1, 10, 100, 500, 1000, 5000]
                    .into_iter()
                    .filter(|&size| size <= max)
                {
                    ui.selectable_value(&mut v.size, n, n.to_string());
                }
            });
    });
    if v.size != s.view.size {
        v.page = v.page * s.view.size / v.size;
    } else {
        v.page = next - 1;
    }
    (v.page != s.view.page || v.size != s.view.size).then_some(Action::Change(v))
}
pub struct App {
    languages: Languages,
    updates: update_ui::Updates,
    artwork: Option<egui::TextureHandle>,
    tabs: Vec<Tab>,
    active: u64,
    seq: u64,
    queue: Queue,
    compare: CompareUi,
    comparing: bool,
    saving: bool,
    header: bool,
    bom: bool,
    path_edit: String,
    open_by_path: bool,
}
impl App {
    pub fn new(ctx: &Context, queue: Queue, files: Vec<PathBuf>, languages: Languages) -> Self {
        setup(ctx);
        let mut app = Self {
            languages,
            updates: update_ui::Updates::new(ctx),
            artwork: None,
            tabs: vec![],
            active: 0,
            seq: 0,
            queue,
            compare: CompareUi::default(),
            comparing: false,
            saving: false,
            header: true,
            bom: false,
            path_edit: String::new(),
            open_by_path: false,
        };
        for path in files {
            app.open(ctx, path, ImportOptions::default());
        }
        app
    }
    fn open(&mut self, ctx: &Context, path: PathBuf, opts: ImportOptions) {
        self.seq += 1;
        let mut tab = Tab::new(
            self.seq,
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
        );
        tab.path = Some(path.clone());
        tab.opts = opts.clone();
        tab.run(&self.queue, ctx, Task::Import(path, opts));
        self.active = tab.id;
        self.tabs.push(tab);
    }
    fn create(&mut self, ctx: &Context, title: String, task: Task, origins: Origins) {
        self.seq += 1;
        let mut tab = Tab::new(self.seq, title);
        tab.origins = origins;
        tab.run(&self.queue, ctx, task);
        self.active = tab.id;
        self.tabs.push(tab);
    }
    fn index(&self) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == self.active)
    }
    fn open_picker(&mut self, ctx: &Context) {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter(
                tr!("テーブル", "Tables", "表格", "표"),
                &["csv", "tsv", "txt", "xlsx"],
            )
            .pick_files()
        {
            for path in paths {
                self.open(ctx, path, ImportOptions::default());
            }
        } else if cfg!(target_os = "linux") {
            self.open_by_path = true;
        }
    }
    fn dialogs(&mut self, ctx: &Context) {
        if self.open_by_path {
            let mut path = None;
            egui::Window::new(tr!(
                "パスから開く",
                "Open by path",
                "从路径打开",
                "경로로 열기"
            ))
            .open(&mut self.open_by_path)
            .resizable(false)
            .show(ctx, |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.path_edit).desired_width(440.));
                if ui
                    .add(primary(tr!("開く", "Open", "打开", "열기")))
                    .clicked()
                {
                    path = Some(PathBuf::from(self.path_edit.trim()));
                }
            });
            if let Some(path) = path {
                self.open(ctx, path, ImportOptions::default());
                self.open_by_path = false;
            }
        }
        if self.comparing {
            let sources = self
                .tabs
                .iter()
                .flat_map(|t| std::iter::once(t).chain(&t.siblings))
                .flat_map(Tab::sources)
                .collect::<Vec<_>>();
            let active = self
                .index()
                .map(|i| self.tabs[i].table_key())
                .unwrap_or(self.active);
            let choices = sources
                .iter()
                .map(|(id, label, s, count)| {
                    let scope = filter_scope(s);
                    (
                        *id,
                        trf!(
                            "{label}  {count}件  {scope}",
                            "{label}  {count} rows  {scope}",
                            "{label}  {count} 行  {scope}",
                            "{label}  {count}행  {scope}"
                        ),
                        s.table.names.clone(),
                    )
                })
                .collect::<Vec<_>>();
            if let Some((left, right, keys, metrics)) =
                self.compare
                    .show(ctx, &mut self.comparing, &choices, active)
            {
                let find = |id| sources.iter().find(|x| x.0 == id).unwrap();
                let l = find(left);
                let r = find(right);
                let a = l.2.clone();
                let b = r.2.clone();
                let origins = vec![
                    (
                        trf!("左 · {}", "Left · {}", "左 · {}", "왼쪽 · {}", l.1),
                        a.clone(),
                        keys.iter().map(|m| (m.left, m.numeric)).collect(),
                    ),
                    (
                        trf!("右 · {}", "Right · {}", "右 · {}", "오른쪽 · {}", r.1),
                        b.clone(),
                        keys.iter().map(|m| (m.right, m.numeric)).collect(),
                    ),
                ];
                self.create(
                    ctx,
                    tr!("集計比較", "Comparison", "汇总比较", "집계 비교").into(),
                    Task::Compare(Box::new(a), Box::new(b), keys, metrics),
                    origins,
                );
            }
        }
        if self.saving {
            let Some(idx) = self.index() else {
                self.saving = false;
                return;
            };
            let t = &mut self.tabs[idx];
            let Some(snapshot) = &t.current else {
                self.saving = false;
                return;
            };
            let mut save = None;
            let scope = t.scope_label();
            egui::Modal::new("export".into()).show(ctx, |ui| {
                ui.heading(tr!(
                    "抽出結果を出力",
                    "Export matching rows",
                    "导出匹配行",
                    "일치하는 행 내보내기"
                ));
                ui.label(trf!(
                    "{}    {} 件  /  {} 列",
                    "{}    {} rows  /  {} columns",
                    "{}    {} 行  /  {} 列",
                    "{}    {}행  /  {}열",
                    scope,
                    t.page.count,
                    snapshot.table.names.len()
                ));
                ui.label(tr!(
                    "現在の順序で全ページを出力します。元の表記を保持します。",
                    "Export all pages in the current order, preserving the original text.",
                    "按当前顺序导出所有页面，保留原始文本。",
                    "원본 표기를 유지하고 현재 순서대로 모든 페이지를 내보냅니다."
                ));
                ui.label(tr!(
                    "表計算ソフトで開くと数字や数式として解釈される場合があります。",
                    "Spreadsheet apps may interpret text as numbers or formulas.",
                    "电子表格软件可能会将文本识别为数字或公式。",
                    "스프레드시트에서 열면 숫자나 수식으로 해석될 수 있습니다."
                ));
                ui.checkbox(
                    &mut self.header,
                    tr!(
                        "見出しを含める",
                        "Include headers",
                        "包含标题行",
                        "머리글 포함"
                    ),
                );
                ui.checkbox(
                    &mut self.bom,
                    tr!(
                        "UTF-8 BOM 付き",
                        "Add UTF-8 BOM",
                        "添加 UTF-8 BOM",
                        "UTF-8 BOM 추가"
                    ),
                );
                ui.horizontal(|ui| {
                    if ui
                        .button(tr!("キャンセル", "Cancel", "取消", "취소"))
                        .clicked()
                    {
                        self.saving = false;
                    }
                    for ext in ["csv", "tsv"] {
                        if ui
                            .add(primary(&trf!(
                                "{} を保存",
                                "Save {}",
                                "保存 {}",
                                "{} 저장",
                                ext.to_uppercase()
                            )))
                            .clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter(ext, &[ext])
                                .set_file_name(format!("seere.{ext}"))
                                .save_file()
                        {
                            let selected = path.with_extension(ext);
                            let p = match crate::export::Destination::capture(&selected) {
                                Ok(p) => p,
                                Err(e) => {
                                    t.error = format!("{e:#}");
                                    self.saving = false;
                                    return;
                                }
                            };
                            if !p.exists()
                                || rfd::MessageDialog::new()
                                    .set_title(tr!(
                                        "上書き確認",
                                        "Confirm overwrite",
                                        "确认覆盖",
                                        "덮어쓰기 확인"
                                    ))
                                    .set_description(trf!(
                                        "{} を置き換えますか？",
                                        "Replace {}?",
                                        "要替换 {} 吗？",
                                        "{} 파일을 바꾸시겠습니까?",
                                        p.path().display()
                                    ))
                                    .set_buttons(rfd::MessageButtons::YesNo)
                                    .show()
                                    == rfd::MessageDialogResult::Yes
                            {
                                save = Some(p);
                            }
                        }
                    }
                });
            });
            if let Some(p) = save {
                let mut snapshot = snapshot.clone();
                snapshot.table.source = protected_sources(&self.tabs);
                let t = &mut self.tabs[idx];
                t.run(
                    &self.queue,
                    ctx,
                    Task::Save(snapshot, t.page.count, p, self.bom, self.header),
                );
                self.saving = false;
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        for t in &mut self.tabs {
            t.poll();
        }
        let shortcuts = !self.updates.visible() && !self.tabs.iter().any(|t| t.tables.ui.visible());
        let mut picker =
            shortcuts && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::O));
        let mut close = (shortcuts
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::W)))
        .then_some(self.active);
        for f in ctx.input(|i| i.raw.dropped_files.clone()) {
            if let Some(path) = f.path {
                self.open(ctx, path, ImportOptions::default());
            }
        }
        let can_compare = self
            .tabs
            .iter()
            .flat_map(|t| std::iter::once(t).chain(&t.siblings))
            .map(Tab::comparable)
            .sum::<usize>()
            >= 2;
        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.add_space(5.);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("seere").size(28.).strong().color(PURPLE));
                ui.add_space(18.);
                picker |= ui
                    .add(primary(tr!(
                        "ファイルを開く",
                        "Open files",
                        "打开文件",
                        "파일 열기"
                    )))
                    .clicked();
                if ui
                    .button(tr!("パス指定", "Enter a path", "输入路径", "경로 입력"))
                    .clicked()
                {
                    self.open_by_path = true;
                }
                if ui
                    .add_enabled(
                        can_compare,
                        Button::new(tr!(
                            "集計して比較",
                            "Compare totals",
                            "汇总比较",
                            "집계 비교"
                        )),
                    )
                    .on_disabled_hover_text(tr!(
                        "読み込み済みの表が2つ必要です",
                        "Load two tables to compare them",
                        "需要先加载两个表格",
                        "비교하려면 표 두 개를 불러오세요"
                    ))
                    .clicked()
                {
                    self.comparing = true;
                }
                if ui
                    .add_enabled(
                        self.index().is_some_and(|i| {
                            self.tabs[i].current.is_some() && self.tabs[i].pending.is_none()
                        }),
                        Button::new(tr!("出力", "Export", "导出", "내보내기")),
                    )
                    .clicked()
                {
                    self.saving = true;
                }
                ui.add_space((ui.available_rect_before_wrap().width() - 286.).max(0.));
                ui.label(
                    RichText::new(tr!("読み取り専用", "Read-only", "只读", "읽기 전용"))
                        .color(GRAY)
                        .size(12.),
                );
                self.languages.menu(ui);
                self.updates.header(ui);
            });
            if self.languages.apply(self.tabs.is_empty()) {
                setup_fonts(ctx);
                ctx.request_repaint();
            }
            self.languages.notice(ui);
            ui.add_space(4.);
            if !self.tabs.is_empty() {
                egui::ScrollArea::horizontal()
                    .id_salt("tabs")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for t in &self.tabs {
                                ui.push_id(t.id, |ui| {
                                    ui.horizontal(|ui| {
                                        if t.pending.is_some() {
                                            ui.spinner();
                                        }
                                        let selected = t.id == self.active;
                                        let text = RichText::new(&t.title).color(if selected {
                                            PURPLE
                                        } else {
                                            GRAY
                                        });
                                        let response =
                                            ui.add(Button::new(text).fill(if selected {
                                                TINT
                                            } else {
                                                Color32::WHITE
                                            }));
                                        if response.clicked() {
                                            self.active = t.id;
                                        }
                                        if response.middle_clicked()
                                            || ui.small_button("×").clicked()
                                        {
                                            close = Some(t.id);
                                        }
                                        if let Some(p) = &t.path {
                                            response.on_hover_text(p.display().to_string());
                                        }
                                    })
                                });
                                ui.separator();
                            }
                        })
                    });
            }
        });
        if let Some(id) = close
            && let Some(i) = self.tabs.iter().position(|t| t.id == id)
        {
            self.tabs.remove(i);
            if id == self.active {
                self.active = self
                    .tabs
                    .get(i)
                    .or_else(|| self.tabs.last())
                    .map_or(0, |t| t.id);
            }
        }
        if self.tabs.is_empty() {
            self.updates.welcome(ctx);
        }
        let mut action = None;
        if let Some(idx) = self.index() {
            let t = &mut self.tabs[idx];
            let ready = t.pending.is_none();
            let key = (t.id, t.table_key());
            if let Some(s) = t.current.clone() {
                egui::TopBottomPanel::bottom("page").show(ctx, |ui| {
                    ui.add_enabled_ui(ready, |ui| {
                        action = pager(t, ui, &s.clone());
                    });
                });
            }
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.push_id(key, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if t.path.is_some()
                            && ui
                                .add_enabled(
                                    ready,
                                    Button::new(tr!(
                                        "読込設定",
                                        "Import settings",
                                        "导入设置",
                                        "가져오기 설정"
                                    )),
                                )
                                .clicked()
                        {
                            t.settings = !t.settings;
                        }
                        if t.sheets.len() > 1 {
                            ui.add_enabled_ui(ready, |ui| {
                                ComboBox::from_id_salt("current_sheet")
                                    .selected_text(t.sheet.as_deref().unwrap_or(tr!(
                                        "シート",
                                        "Sheet",
                                        "工作表",
                                        "시트"
                                    )))
                                    .show_ui(ui, |ui| {
                                        for name in &t.sheets {
                                            let active = t.sheet.as_ref() == Some(name);
                                            if ui.selectable_label(active, name).clicked()
                                                && !active
                                            {
                                                action = Some(Action::Sheet(name.clone()));
                                            }
                                        }
                                    });
                            });
                        }
                        if ready && let Some(a) = t.original(ui) {
                            action = Some(a);
                        }
                        ui.label(RichText::new(&t.fmt).color(GRAY));
                        if !t.status.is_empty() {
                            ui.label(RichText::new(&t.status).color(PURPLE));
                        }
                        if let Some(job) = &t.pending {
                            ui.spinner();
                            if ui
                                .add_enabled(
                                    !job.cancelled(),
                                    Button::new(tr!("中止", "Stop", "停止", "중지")),
                                )
                                .clicked()
                            {
                                job.cancel();
                                t.status = tr!("中止中", "Stopping", "正在停止", "중지 중").into();
                            }
                        }
                    });
                    if !t.error.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(Color32::from_rgb(160, 45, 63), &t.error);
                            if ui
                                .small_button(tr!("閉じる", "Close", "关闭", "닫기"))
                                .clicked()
                            {
                                t.error.clear();
                            }
                        });
                    }
                    if t.settings && t.settings(ui) {
                        action = Some(Action::Reload(t.path.clone().unwrap(), t.opts.clone()));
                    }
                    if let Some(a) = t.tables.show(ui, !ready, &self.queue) {
                        action = Some(a);
                    }
                    let mut numeric = vec![];
                    if let Some(s) = t.current.clone() {
                        ui.add_enabled_ui(ready, |ui| {
                            if let Some(a) = controls(t, ui, &s) {
                                action = Some(a);
                            }
                        });
                        numeric = s.view.cols.iter().map(|c| c.numeric).collect();
                    }
                    let headings = t.current.as_ref().map_or(
                        Headings {
                            names: &t.preview,
                            first: 1,
                            excel: !t.sheets.is_empty(),
                        },
                        |s| Headings::from(&s.table),
                    );
                    if !headings.names.is_empty() {
                        t.grid.show(
                            ui,
                            headings,
                            &t.page.rows,
                            &numeric,
                            &mut t.selected,
                            &t.page.summary,
                        );
                    }
                })
            });
            if let Some(a) = action {
                match a {
                    Action::Sheet(name) => t.select_sheet(&self.queue, ctx, name),
                    Action::Locate(line, c) => t.locate(&self.queue, ctx, line, c),
                    Action::Parts(a) => t.switch(&self.queue, ctx, a),
                    Action::Change(view) => {
                        let mut s = t.current.clone().unwrap();
                        s.view = view;
                        t.run(&self.queue, ctx, Task::Query(s));
                    }
                    Action::Duplicate => {
                        let title = t.title.clone();
                        let source = t.current.clone().unwrap();
                        let origins = t.origins.clone();
                        self.create(ctx, title, Task::Query(source), origins);
                    }
                    Action::New(title, task, origins) => self.create(ctx, title, *task, origins),
                    Action::Reload(path, opts) => self.open(ctx, path, opts),
                }
            }
        } else {
            egui::CentralPanel::default()
                .frame(egui::Frame::central_panel(&ctx.style()).fill(welcome::CREAM))
                .show(ctx, |ui| {
                    let artwork = self.artwork.get_or_insert_with(|| welcome::load(ctx));
                    picker |= welcome::show(ui, artwork);
                });
        }
        if picker {
            self.open_picker(ctx);
        }
        self.dialogs(ctx);
        let (submitted, running) = self.queue.activity();
        self.updates.show(
            ctx,
            update_ui::Work {
                tabs: self.tabs.len(),
                submitted,
                busy: running
                    || self.saving
                    || self.comparing
                    || self.open_by_path
                    || self
                        .tabs
                        .iter()
                        .any(|tab| tab.pending.is_some() || tab.tables.ui.visible()),
            },
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_or_filters_without_losing_other_columns() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("filters.csv");
        std::fs::write(&path, "type,n\nx,2\ny,3\n")?;
        let store = Store::new()?;
        let table = store
            .worker()?
            .import(&path, &ImportOptions::default(), |_| {})?;
        let mut s = Snapshot {
            view: table.initial_view(),
            table,
        };
        s.view.cols[1].filters.push((Op::AtLeast, "2".into()));
        s.view.page = 1;
        let ctx = Context::default();
        let mut tab = Tab::new(1, "test".into());
        tab.edit_col = 0;
        let mut click = |s: &mut Snapshot, op: Op, term: &str, label: &str| {
            tab.op = op;
            tab.term = term.into();
            let mut action = None;
            let mut render = |events| {
                ctx.run(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            action = controls(&mut tab, ui, s);
                        });
                    },
                )
            };
            let pos = render(vec![])
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing button {label}"));
            for pressed in [true, false] {
                render(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: Default::default(),
                    },
                ]);
            }
            if let Some(Action::Change(view)) = action {
                s.view = view;
                true
            } else {
                false
            }
        };
        assert!(click(&mut s, Op::Equal, "x", "適用"));
        assert_eq!(s.view.page, 0);
        assert!(!click(&mut s, Op::Equal, "x", "ORで追加"));
        assert!(click(&mut s, Op::Equal, "y", "ORで追加"));
        assert!(click(&mut s, Op::Empty, "y", "ORで追加"));
        assert_eq!(
            filter_scope(&s),
            "type (一致 x OR 一致 y OR 空欄) AND n (以上 2)"
        );
        assert!(click(&mut s, Op::Empty, "", "一致 y ×"));
        assert_eq!(filter_scope(&s), "type (一致 x OR 空欄) AND n (以上 2)");
        assert!(click(&mut s, Op::Prefix, "a", "置き換え"));
        assert_eq!(filter_scope(&s), "type (前方一致 a) AND n (以上 2)");
        assert!(click(&mut s, Op::Prefix, "a", "列条件を解除"));
        assert!(!s.view.filtered());
        Ok(())
    }

    #[test]
    fn filter_ime_enter_keeps_focus_until_separate_enter() {
        use egui::{Event, ImeEvent::*};
        let key = |pressed| Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let commit = Event::Ime(Commit("日本".into()));
        let end = Event::Ime(Disabled);
        for frames in [
            // Windows: egui-winit converts Preedit("", None) to Disabled.
            vec![vec![end.clone(), commit.clone(), end.clone(), key(true)]],
            vec![vec![commit.clone(), end.clone(), key(true)]],
            vec![vec![key(true), commit.clone(), end.clone()]],
            vec![vec![key(true)], vec![commit, end]],
        ] {
            let ctx = Context::default();
            let mut term = String::new();
            let frame = |term: &mut String, events: Vec<Event>| {
                let mut result = (false, false);
                let input = egui::RawInput {
                    events,
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let id = ui.make_persistent_id("filter_term");
                        if ui.input(|i| i.events.is_empty()) {
                            ui.memory_mut(|m| m.request_focus(id));
                        }
                        result = (filter_term(ui, term), ui.memory(|m| m.has_focus(id)));
                    });
                });
                result
            };
            assert_eq!(frame(&mut term, vec![]), (false, true));
            let start = vec![Event::Ime(Enabled), Event::Ime(Preedit("にほん".into()))];
            assert_eq!(frame(&mut term, start), (false, true));
            assert_eq!(term, "にほん");
            for events in frames {
                assert_eq!(frame(&mut term, events), (false, true));
            }
            assert_eq!(term, "日本");
            // Holding down the IME key must not submit on the next repeat.
            assert_eq!(frame(&mut term, vec![key(true)]), (false, true));
            assert_eq!(
                frame(&mut term, vec![Event::Text("語".into())]),
                (false, true)
            );
            assert_eq!(term, "日本語");
            assert_eq!(frame(&mut term, vec![key(false), key(true)]), (true, false));
        }
    }

    // Exercise the same drop, background job and grid rendering path as the desktop app.
    fn check_tab_text(
        path: PathBuf,
        lang: Language,
        expected_sum: Option<&str>,
    ) -> anyhow::Result<Vec<usize>> {
        use eframe::App as _;
        use std::time::{Duration, Instant};
        let mut expected = csv::ReaderBuilder::new()
            .delimiter(b'\t')
            .from_path(&path)?;
        let names = expected.headers()?.clone();
        let ctx = Context::default();
        let mut app = App::new(&ctx, Queue::start()?, vec![], Languages::new(None, lang));
        let mut frame = eframe::Frame::_new_kittest();
        let mut input = egui::RawInput {
            dropped_files: vec![egui::DroppedFile {
                path: Some(path),
                ..Default::default()
            }],
            ..Default::default()
        };
        let start = Instant::now();
        let output = loop {
            input.screen_rect = Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1220., 780.),
            ));
            let out = ctx.run(std::mem::take(&mut input), |ctx| {
                app.update(ctx, &mut frame)
            });
            let tab = &app.tabs[app.index().expect("active tab")];
            if tab.pending.is_none() {
                anyhow::ensure!(tab.error.is_empty(), "{}", tab.error);
                break out;
            }
            anyhow::ensure!(
                start.elapsed() < Duration::from_secs(15),
                "import timed out"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        let tab = &app.tabs[app.index().unwrap()];
        let snapshot = tab.current.as_ref().expect("imported table");
        let table = &snapshot.table;
        assert!(names.iter().eq(table.names.iter().map(String::as_str)));
        let page = &tab.page;
        assert_eq!(page.rows.len() as u64, page.count);
        let mut rows = expected.records();
        for (_, values) in &page.rows {
            let row = rows.next().expect("extra output row")?;
            assert!(
                row.iter()
                    .eq(values.iter().map(|v| v.as_deref().unwrap_or_default()))
            );
        }
        assert!(rows.next().is_none());
        let first = page.rows[0].1[0].as_deref().unwrap();
        let rendered = |text: &str| {
            output.shapes.iter().any(|s| {
                matches!(&s.shape,
                egui::Shape::Text(t) if t.galley.text() == text)
            })
        };
        assert!(rendered(first));
        let (open, apply, export) = match lang {
            Language::Ja => ("ファイルを開く", "適用", "出力"),
            Language::En => ("Open files", "Apply", "Export"),
            Language::Zh => ("打开文件", "应用", "导出"),
            Language::Ko => ("파일 열기", "적용", "내보내기"),
        };
        for label in ["Language", open, apply, export] {
            assert!(rendered(label), "missing {label}");
        }
        assert!(snapshot.view.cols.iter().all(|c| c.sum == c.numeric));
        if let Some(sum) = expected_sum {
            assert!(rendered(sum));
        }
        let numeric = snapshot
            .view
            .cols
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.numeric.then_some(i + 1))
            .collect::<Vec<_>>();
        eprintln!(
            "{} rows x {} columns verified, numeric columns: {numeric:?}",
            page.count,
            names.len()
        );
        Ok(numeric)
    }

    #[test]
    fn dropped_txt_renders_table() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("明細.一覧.TxT");
        std::fs::write(
            &path,
            // Tabs and commas are equally consistent. TXT should prefer tabs.
            "id\tname,code\tmemo\tamount\r\n00123\tA,B\t\t10\r\n00002\tC,D\t\"x\ty\"\t0.5\r\n",
        )?;
        for (lang, sum) in [
            (Language::Ja, "合計 10.5"),
            (Language::En, "Sum 10.5"),
            (Language::Zh, "合计 10.5"),
            (Language::Ko, "합계 10.5"),
        ] {
            assert_eq!(check_tab_text(path.clone(), lang, Some(sum))?, [4]);
        }
        Ok(())
    }

    #[test]
    #[ignore = "Set SEERE_TEST_TSV to a small UTF-8 tab-delimited table with at most one page"]
    fn local_tab_text() -> anyhow::Result<()> {
        if let Some(path) = std::env::var_os("SEERE_TEST_TSV") {
            check_tab_text(path.into(), Language::Ja, None)?;
        } else {
            eprintln!("SEERE_TEST_TSV not set, skipping local table check");
        }
        Ok(())
    }
    #[test]
    fn duplicate_protects_original_even_before_first_frame() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let original = dir.path().join("input.csv");
        std::fs::write(&original, "name\nA\n")?;
        let queue = Queue::start()?;
        let ctx = Context::default();
        let mut source = Tab::new(1, "source".into());
        source.run(
            &queue,
            &ctx,
            Task::Import(original.clone(), ImportOptions::default()),
        );
        let complete = |tab: &mut Tab| {
            let start = std::time::Instant::now();
            while tab.pending.is_some() {
                assert!(start.elapsed().as_secs() < 15);
                tab.poll();
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            assert!(tab.error.is_empty(), "{}", tab.error);
        };
        complete(&mut source);
        let table = source.current.take().unwrap().table;
        drop(source);
        let mut tab = Tab::new(2, "copy".into());
        tab.run(
            &queue,
            &Context::default(),
            Task::Query(Snapshot {
                table,
                view: View::new(1),
            }),
        );
        assert!(tab.current.is_none() && tab.path.is_none());
        let sources = protected_sources(std::slice::from_ref(&tab));
        complete(&mut tab);
        assert_eq!(tab.page.rows[0].1[0].as_deref(), Some("A"));
        assert_eq!(sources, protected_sources(&[tab]));
        let mut dst = crate::export::Destination::capture(&original)?;
        let result = crate::export::write(
            &mut dst,
            &sources,
            &["column".into()],
            b',',
            false,
            true,
            |_| Ok(()),
        );
        assert!(result.is_err());
        assert_eq!(std::fs::read_to_string(&original)?, "name\nA\n");
        Ok(())
    }
}
