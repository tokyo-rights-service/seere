//! File-local table picker and non-destructive range editor.
use crate::{
    engine::Row,
    headings::{Headings, letters},
    structure::{Kind, Part},
};
use eframe::egui::{self, Button, Color32, DragValue, RichText, Ui};

const PLUM: Color32 = Color32::from_rgb(112, 60, 106);

fn accent(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        ui.visuals().selection.stroke.color
    } else {
        PLUM
    }
}
fn muted(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(194, 185, 211)
    } else {
        Color32::from_rgb(104, 97, 122)
    }
}
fn amber(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        ui.visuals().warn_fg_color
    } else {
        Color32::from_rgb(147, 79, 15)
    }
}
fn error_color(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        ui.visuals().error_fg_color
    } else {
        Color32::from_rgb(160, 45, 63)
    }
}

#[derive(Debug)]
pub enum Action {
    Pick(usize),
    Edit(Part),
    Remove(usize),
    Reset,
}

#[derive(Default)]
pub struct PartsUi {
    counts: Vec<u64>,
    custom: Option<usize>,
    search: [String; 2],
    draft: Option<Part>,
    confirm: Option<Action>,
    preview: Option<Projection>,
    error: Option<String>,
}

struct Projection {
    part: Part,
    total: u64,
    excluded: u64,
    cells: Vec<Vec<String>>,
}

// Changing the display name does not affect the preview.
fn same_range(a: &Part, b: &Part) -> bool {
    a.start == b.start
        && a.end == b.end
        && a.first == b.first
        && a.last == b.last
        && a.headers == b.headers
        && a.exclude == b.exclude
}

fn clipped(s: &str, limit: usize) -> String {
    let mut chars = s.chars();
    let mut text: String = chars
        .by_ref()
        .take(limit)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if chars.next().is_some() {
        text.push('…');
    }
    text
}

fn location(p: &Part) -> String {
    let mut text = trf!(
        "{}{}〜{}{}",
        "{}{}–{}{}",
        "{}{}–{}{}",
        "{}{}–{}{}",
        letters(p.first),
        p.start,
        letters(p.last),
        p.end
    );
    if let Some((first, last)) = p.exclude {
        text.push_str(&trf!(
            "（{first}〜{last} 行を除外）",
            " (excluding rows {first}–{last})",
            "（排除第 {first}–{last} 行）",
            " ({first}–{last}행 제외)"
        ));
    }
    text
}
fn validation(p: &Part, all: &Part) -> Result<(), &'static str> {
    if p.label.trim().is_empty() {
        return Err(tr!(
            "表の名前を入力してください。",
            "Enter a table name.",
            "请输入表名。",
            "표 이름을 입력하세요."
        ));
    }
    if p.start < all.start || p.end > all.end || p.start > p.end {
        return Err(tr!(
            "開始行から終了行までを元の範囲内で指定してください。",
            "Select a valid row range within the source.",
            "请在原范围内指定起始行和结束行。",
            "원본 범위 내에서 시작 행과 끝 행을 지정하세요."
        ));
    }
    if p.first < all.first || p.last > all.last || p.first > p.last {
        return Err(tr!(
            "開始列から終了列までを元の範囲内で指定してください。",
            "Select a valid column range within the source.",
            "请在原范围内指定起始列和结束列。",
            "원본 범위 내에서 시작 열과 끝 열을 지정하세요."
        ));
    }
    if p.headers > 32 || p.headers as u64 > p.end - p.start + 1 {
        return Err(tr!(
            "見出しの行数が範囲を超えています。",
            "Too many header rows for this range.",
            "表头行数超出范围。",
            "머리글 행 수가 범위를 초과합니다."
        ));
    }
    if let Some((first, last)) = p.exclude
        && (first > last || first < p.start.saturating_add(p.headers as u64) || last > p.end)
    {
        return Err(tr!(
            "除外する行は、見出しより後の明細から指定してください。",
            "Exclude only data rows after the headers.",
            "请从表头后的明细行中选择要排除的行。",
            "머리글 뒤의 데이터 행 중에서 제외할 행을 지정하세요."
        ));
    }
    Ok(())
}

fn bounds<T: egui::emath::Numeric>(ui: &mut Ui, start: &mut T, end: &mut T, low: T, high: T) {
    for (i, (value, hint)) in [
        (start, tr!("開始", "Start", "开始", "시작")),
        (end, tr!("終了", "End", "结束", "끝")),
    ]
    .into_iter()
    .enumerate()
    {
        if i > 0 {
            ui.label(tr!("〜", "–", "–", "–"));
        }
        ui.add_sized(
            [85., 26.],
            DragValue::new(value)
                .range(low..=high)
                .update_while_editing(false),
        )
        .on_hover_text(hint);
    }
}

fn range_inputs(ui: &mut Ui, draft: &mut Part, all: &Part) {
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!("元の行", "Source rows", "原始行", "원본 행"));
        bounds(ui, &mut draft.start, &mut draft.end, all.start, all.end);
        if ui
            .small_button(tr!("全行", "All rows", "全部行", "모든 행"))
            .clicked()
        {
            draft.start = all.start;
            draft.end = all.end;
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!("元の列", "Source columns", "原始列", "원본 열"));
        bounds(ui, &mut draft.first, &mut draft.last, all.first, all.last);
        if ui
            .small_button(tr!("全列", "All columns", "全部列", "모든 열"))
            .clicked()
        {
            draft.first = all.first;
            draft.last = all.last;
        }
        ui.colored_label(
            muted(ui),
            trf!(
                "{}〜{} 列",
                "Columns {}–{}",
                "第 {}–{} 列",
                "{}–{}열",
                letters(draft.first),
                letters(draft.last)
            ),
        );
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!("見出し", "Headers", "表头", "머리글"));
        ui.add_sized(
            [85., 26.],
            DragValue::new(&mut draft.headers)
                .range(0..=32)
                .suffix(tr!(" 行", " rows", " 行", "행")),
        );
        ui.colored_label(
            muted(ui),
            tr!(
                "0 で見出しなし。空行は数えません。",
                "Use 0 for no headers. Empty rows are skipped.",
                "0 表示无表头。空行不计。",
                "머리글이 없으면 0을 입력하세요. 빈 행은 제외합니다."
            ),
        );
    });
    ui.horizontal_wrapped(|ui| {
        let mut enabled = draft.exclude.is_some();
        let available = draft.start.saturating_add(draft.headers as u64) <= draft.end;
        if ui
            .add_enabled(
                available || enabled,
                egui::Checkbox::new(
                    &mut enabled,
                    tr!(
                        "明細の一部を除外",
                        "Exclude data rows",
                        "排除部分明细行",
                        "일부 데이터 행 제외"
                    ),
                ),
            )
            .changed()
        {
            draft.exclude = enabled.then_some((draft.end, draft.end));
        }
        if let Some((first, last)) = &mut draft.exclude {
            bounds(ui, first, last, all.start, all.end);
            ui.label(tr!(
                "行目（両端を含む）",
                "inclusive",
                "行（含首尾）",
                "행 (양 끝 포함)"
            ));
        }
    });
    ui.colored_label(
        muted(ui),
        tr!(
            "数字をクリックすると直接入力できます。",
            "Click a number to edit it directly.",
            "点击数字可直接输入。",
            "숫자를 클릭하면 직접 입력할 수 있습니다."
        ),
    );
}

fn preview_grid(ui: &mut Ui, preview: &Projection) {
    ui.horizontal_wrapped(|ui| {
        ui.strong(trf!(
            "明細 {} 行",
            "Data rows {}",
            "明细 {} 行",
            "데이터 {}행",
            preview.total
        ));
        ui.colored_label(
            muted(ui),
            trf!(
                "見出し {} 行 ・ 対象外 {} 行",
                "Header rows {} · Excluded rows {}",
                "表头 {} 行 · 范围外 {} 行",
                "머리글 {}행 · 제외 {}행",
                preview.part.headers,
                preview.excluded
            ),
        );
    });
    ui.colored_label(
        muted(ui),
        tr!(
            "範囲の先頭を表示（最大 4 行 × 8 列）",
            "Preview of the first 4 rows and 8 columns",
            "显示范围开头（最多 4 行 × 8 列）",
            "범위 시작 부분 미리 보기 (최대 4행 × 8열)"
        ),
    );
    egui::ScrollArea::horizontal()
        .id_salt("range-preview")
        .show(ui, |ui| {
            egui::Grid::new("range-data")
                .striped(true)
                .spacing([13., 5.])
                .show(ui, |ui| {
                    for (r, row) in preview.cells.iter().enumerate() {
                        for (c, cell) in row.iter().enumerate() {
                            if r == 0 {
                                ui.strong(cell);
                            } else if c == 0 {
                                ui.colored_label(muted(ui), cell);
                            } else {
                                ui.label(cell);
                            }
                        }
                        ui.end_row();
                    }
                });
        });
}

impl PartsUi {
    pub fn visible(&self) -> bool {
        self.draft.is_some()
    }
    pub fn set_counts(&mut self, counts: &[u64]) {
        self.counts.clear();
        self.counts.extend_from_slice(counts);
    }
    pub fn set_custom_start(&mut self, n: usize) {
        self.custom = Some(n);
    }

    pub fn draft(&self) -> Option<&Part> {
        self.draft.as_ref()
    }

    pub fn set_error(&mut self, error: String) {
        self.preview = None;
        self.error = Some(error);
    }

    /// Input contains up to four rows, including headers, in source coordinates.
    /// Ignore stale replies when a user edits the range during a query.
    pub fn set_projection(
        &mut self,
        draft: &Part,
        total: u64,
        excluded: u64,
        headings: Headings<'_>,
        rows: &[Row],
    ) {
        if !self.draft().is_some_and(|p| same_range(p, draft)) {
            return;
        }
        let mut cells = Vec::new();
        let first = draft.first.max(1);
        let last = draft.last.min(headings.names.len()).min(first + 7);
        let cols = first..=last;
        cells.push(
            std::iter::once(tr!("元行", "Source row", "原始行", "원본 행").to_owned())
                .chain(cols.clone().map(|i| {
                    let position = headings.position(i - 1);
                    let name = clipped(&headings.names[i - 1], 10);
                    format!("{position} · {name}")
                }))
                .collect(),
        );
        for (index, (line, values)) in rows.iter().take(4).enumerate() {
            let line = if draft.exclude.is_some_and(|(a, b)| (a..=b).contains(line)) {
                trf!(
                    "{line} 除外",
                    "{line} Excluded",
                    "{line} 排除",
                    "{line} 제외"
                )
            } else if index < draft.headers {
                trf!(
                    "{line} 見出し",
                    "{line} Header",
                    "{line} 表头",
                    "{line} 머리글"
                )
            } else {
                line.to_string()
            };
            let values = cols.clone().map(|i| {
                values
                    .get(i - 1)
                    .and_then(Option::as_deref)
                    .map_or_else(String::new, |s| clipped(s, 12))
            });
            cells.push(std::iter::once(line).chain(values).collect());
        }
        self.error = None;
        self.preview = Some(Projection {
            part: draft.clone(),
            total,
            excluded,
            cells,
        });
    }

    fn chip(&self, i: usize, p: &Part) -> String {
        let label = clipped(&p.label, 14);
        match self.counts.get(i) {
            Some(n) => trf!(
                "{label}  {n}行",
                "{label}  ·  Rows {n}",
                "{label}  {n}行",
                "{label}  {n}행"
            ),
            None => label,
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        parts: &[Part],
        active: usize,
        busy: bool,
    ) -> Option<Action> {
        let current = parts.get(active)?;
        let all = parts.last().filter(|p| p.kind == Kind::All)?;
        let all_id = parts.len() - 1;
        let mut action = None;
        let data = parts.iter().filter(|p| p.kind == Kind::Data).count();
        let extra = all_id.saturating_sub(data);
        let suspects = parts.iter().filter(|p| p.kind == Kind::Suspect).count();
        let simple = data == 1 && extra == 0 && active != all_id;
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                if !simple {
                    if data > 3 || (ui.available_width() < 630. && data > 1) {
                        let text = if current.kind == Kind::Data {
                            self.chip(active, current)
                        } else {
                            trf!(
                                "表を選択（{data}）",
                                "Select table ({data})",
                                "选择表（{data}）",
                                "표 선택 ({data})"
                            )
                        };
                        action = self.picker(ui, parts, active, true, &text, accent(ui));
                    } else {
                        for (i, p) in parts
                            .iter()
                            .enumerate()
                            .filter(|(_, p)| p.kind == Kind::Data)
                        {
                            if ui
                                .selectable_label(
                                    active == i,
                                    RichText::new(self.chip(i, p)).color(accent(ui)),
                                )
                                .on_hover_text(trf!(
                                    "{}　{}　見出し {} 行",
                                    "{}   {}   Header rows {}",
                                    "{}　{}　表头 {} 行",
                                    "{}   {}   머리글 {}행",
                                    p.label,
                                    location(p),
                                    p.headers
                                ))
                                .clicked()
                                && active != i
                            {
                                action = Some(Action::Pick(i));
                            }
                        }
                    }
                    if extra > 0 {
                        let text = if matches!(current.kind, Kind::Metadata | Kind::Suspect) {
                            self.chip(active, current)
                        } else {
                            trf!(
                                "付帯情報（{extra}）",
                                "Metadata ({extra})",
                                "附加信息（{extra}）",
                                "부가 정보 ({extra})"
                            )
                        };
                        if let Some(choice) = self.picker(
                            ui,
                            parts,
                            active,
                            false,
                            &text,
                            if suspects > 0 { amber(ui) } else { muted(ui) },
                        ) {
                            action = Some(choice);
                        }
                    }
                    if ui
                        .selectable_label(active == all_id, all.label.as_str())
                        .on_hover_text(tr!(
                            "見出しや付帯情報を含めて元の順序で確認",
                            "View in source order, including headers and metadata",
                            "按原始顺序查看，包括表头和附加信息",
                            "머리글과 부가 정보를 포함하여 원본 순서대로 보기"
                        ))
                        .clicked()
                        && active != all_id
                    {
                        action = Some(Action::Pick(all_id));
                    }
                    ui.separator();
                }
                if simple
                    && ui
                        .selectable_label(false, all.label.as_str())
                        .on_hover_text(tr!(
                            "見出しを含めて元の順序で確認",
                            "View in source order, including headers",
                            "按原始顺序查看，包括表头",
                            "머리글을 포함하여 원본 순서대로 보기"
                        ))
                        .clicked()
                {
                    action = Some(Action::Pick(all_id));
                }
                if ui
                    .button(tr!(
                        "表の範囲を編集",
                        "Edit table range",
                        "编辑表格范围",
                        "표 범위 편집"
                    ))
                    .clicked()
                {
                    self.preview = None;
                    self.error = None;
                    let mut draft = current.clone();
                    draft.kind = Kind::Data;
                    let mut number = data + 1;
                    while parts
                        .iter()
                        .any(|part| part.label == Kind::Data.label(number))
                    {
                        number += 1;
                    }
                    draft.label = Kind::Data.label(number);
                    self.draft = Some(draft);
                    self.confirm = None;
                }
                if !simple {
                    ui.colored_label(muted(ui), location(current));
                }
                if suspects > 0 {
                    ui.colored_label(
                        amber(ui),
                        trf!(
                            "要確認 {suspects}件",
                            "Review ({suspects})",
                            "待确认 {suspects} 项",
                            "확인 필요 {suspects}건"
                        ),
                    )
                    .on_hover_text(tr!(
                        "「付帯情報」で該当行を確認できます。",
                        "Check these rows under Metadata.",
                        "可在“附加信息”中查看相应行。",
                        "‘부가 정보’에서 해당 행을 확인할 수 있습니다."
                    ));
                }
            });
        });
        if self.visible() {
            self.editor(ui, parts, active, all, busy)
        } else {
            action
        }
    }

    fn picker(
        &mut self,
        ui: &mut Ui,
        parts: &[Part],
        active: usize,
        data: bool,
        caption: &str,
        color: Color32,
    ) -> Option<Action> {
        let mut action = None;
        let show = egui::ComboBox::from_id_salt(("tables", data))
            .width(174.)
            .height(342.)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .truncate()
            .selected_text(RichText::new(caption).color(color))
            .show_ui(ui, |ui| {
                ui.set_min_width(274.);
                if parts.len() > 9 {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search[data as usize])
                            .hint_text(tr!(
                                "表名・範囲を検索",
                                "Search table names or ranges",
                                "搜索表名或范围",
                                "표 이름 또는 범위 검색"
                            ))
                            .desired_width(260.),
                    );
                    ui.separator();
                }
                let query = self.search[data as usize].trim().to_lowercase();
                let mut any = false;
                for (i, p) in parts.iter().enumerate() {
                    if p.kind == Kind::All || (p.kind == Kind::Data) != data {
                        continue;
                    }
                    let title = format!("{}   {}", self.chip(i, p), location(p));
                    if !query.is_empty()
                        && !title.to_lowercase().contains(&query)
                        && !p.label.to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    any = true;
                    let text = RichText::new(title).color(if p.kind == Kind::Suspect {
                        amber(ui)
                    } else {
                        accent(ui)
                    });
                    if ui
                        .selectable_label(active == i, text)
                        .on_hover_ui(|ui| {
                            ui.strong(&p.label);
                            if p.kind == Kind::Suspect {
                                ui.label(
                                    tr!(
                                        "表の区切りを確定できないため、別の範囲として表示しています。",
                                        "The table boundary is unclear, so these rows are shown separately.",
                                        "无法确定表格边界，因此单独显示该范围。",
                                        "표 경계가 명확하지 않아 별도 범위로 표시합니다."
                                    ),
                                );
                                ui.label(tr!(
                                    "「全体」で前後の行を確認してください。",
                                    "Use Full view to check surrounding rows.",
                                    "请在“全部”中查看前后行。",
                                    "‘전체’에서 앞뒤 행을 확인하세요."
                                ));
                                ui.label(tr!(
                                    "「表の範囲を編集」で明細に含められます。",
                                    "Use Edit table range to include them in the data.",
                                    "可用“编辑表格范围”将这些行纳入明细。",
                                    "‘표 범위 편집’에서 데이터에 포함할 수 있습니다."
                                ));
                            }
                        })
                        .clicked()
                    {
                        if active != i {
                            action = Some(Action::Pick(i));
                        }
                        ui.memory_mut(|m| m.close_popup());
                    }
                }
                if !any {
                    ui.label(tr!(
                        "一致する表がありません。",
                        "No matching tables.",
                        "没有匹配的表。",
                        "일치하는 표가 없습니다."
                    ));
                }
            });
        if show.inner.is_none() {
            self.search[data as usize].clear();
        }
        action
    }

    fn editor(
        &mut self,
        ui: &mut Ui,
        parts: &[Part],
        active: usize,
        all: &Part,
        busy: bool,
    ) -> Option<Action> {
        let id = ui.make_persistent_id("part-editor");
        let ctx = ui.ctx();
        let custom = self.custom.unwrap_or(parts.len() - 1);
        let removable = active >= custom && active + 1 < parts.len();
        let mut close = false;
        let mut action = None;
        let draft = self.draft.as_mut()?;
        let modal = egui::Modal::new(id)
            .frame(egui::Frame::popup(&ctx.style()).inner_margin(18))
            .show(ctx, |ui| {
                let width = (ctx.screen_rect().width() - 80.).clamp(320., 598.);
                ui.set_width(width);
                ui.heading(RichText::new(tr!(
                    "表の範囲を編集",
                    "Edit table range",
                    "编辑表格范围",
                    "표 범위 편집"
                )).color(accent(ui)));
                ui.separator();
                if let Some(confirm) = &self.confirm {
                    let removing = matches!(confirm, Action::Remove(_));
                    ui.strong(if removing {
                        trf!(
                            "「{}」を削除しますか？",
                            "Remove “{}”?",
                            "要删除“{}”吗？",
                            "‘{}’ 표를 삭제할까요?",
                            parts[active].label
                        )
                    } else {
                        tr!(
                            "自動判定に戻しますか？",
                            "Reset to automatic detection?",
                            "要恢复自动检测吗？",
                            "자동 감지로 되돌릴까요?"
                        ).into()
                    });
                    if removing {
                        ui.label(tr!(
                            "この表と表示設定を削除します。",
                            "This will remove this table and its display settings.",
                            "将删除此表及其显示设置。",
                            "이 표와 표시 설정을 삭제합니다."
                        ));
                    } else {
                        ui.label(tr!(
                            "手動で追加した表とその表示設定をすべて削除します。",
                            "This will remove all manually added tables and their display settings.",
                            "将删除所有手动添加的表及其显示设置。",
                            "수동으로 추가한 모든 표와 해당 표시 설정을 삭제합니다."
                        ));
                    }
                    ui.label(tr!(
                        "元のファイルは変更しません。",
                        "The original file will remain unchanged.",
                        "原文件不会更改。",
                        "원본 파일은 변경되지 않습니다."
                    ));
                    ui.horizontal(|ui| {
                        if ui.button(tr!(
                            "戻る",
                            "Back",
                            "返回",
                            "돌아가기"
                        )).clicked() {
                            self.confirm = None;
                        }
                        let text = if removing {
                            tr!(
                                "表を削除",
                                "Remove table",
                                "删除表",
                                "표 삭제"
                            )
                        } else {
                            tr!(
                                "自動判定に戻す",
                                "Reset to auto",
                                "恢复自动检测",
                                "자동 감지로 복원"
                            )
                        };
                        if ui
                            .add_enabled(!busy, Button::new(RichText::new(text).color(error_color(ui))))
                            .clicked()
                        {
                            action = self.confirm.take();
                        }
                    });
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt("range-form")
                    .max_height((ctx.screen_rect().height() - 176.).max(145.))
                    .show(ui, |ui| {
                        ui.set_min_width(width - 16.);
                        ui.label(tr!(
                            "元の表を残し、指定した範囲を新しい表として追加します。",
                            "Add the selected range as a new table and keep the original table.",
                            "保留原表并将指定范围添加为新表。",
                            "원본 표를 유지하고 지정한 범위를 새 표로 추가합니다."
                        ));
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr!(
                                "新しい表名",
                                "New table name",
                                "新表名",
                                "새 표 이름"
                            ));
                            ui.add(
                                egui::TextEdit::singleline(&mut draft.label)
                                    .desired_width(215.)
                                    .char_limit(60),
                            );
                            ui.colored_label(muted(ui), trf!("全体　{}", "Full view   {}", "全部　{}", "전체   {}", location(all)));
                        });
                        ui.add_space(4.);
                        let previous = draft.clone();
                        range_inputs(ui, draft, all);
                        if !same_range(&previous, draft) {
                            self.preview = None;
                            self.error = None;
                        }
                        let overlaps = parts
                            .iter()
                            .take(custom)
                            .filter(|p| {
                                p.kind != Kind::All && p.start <= draft.end && draft.start <= p.end
                            })
                            .count();
                        if overlaps > 1 {
                            ui.colored_label(
                                amber(ui),
                                tr!(
                                    "複数の範囲が含まれます。途中の見出しや集計行もデータになります。",
                                    "This spans multiple ranges. Intermediate headers and summary rows will count as data.",
                                    "包含多个范围。中间的表头和汇总行也会作为数据。",
                                    "여러 범위가 포함됩니다. 중간의 머리글과 집계 행도 데이터로 처리됩니다."
                                ),
                            );
                        }
                        ui.separator();
                        if let Some(preview) = &self.preview {
                            preview_grid(ui, preview);
                            if preview.total == 0 {
                                ui.colored_label(
                                    error_color(ui),
                                    tr!(
                                        "明細が 1 行以上ある範囲を指定してください。",
                                        "Select a range with at least one data row.",
                                        "请指定至少包含一行明细的范围。",
                                        "데이터 행이 하나 이상 있는 범위를 지정하세요."
                                    ),
                                );
                            }
                        } else if let Some(error) = &self.error {
                            ui.colored_label(error_color(ui), error);
                        } else if validation(draft, all).is_ok() {
                            ui.colored_label(muted(ui), tr!(
                                "プレビューを取得中…",
                                "Loading preview…",
                                "正在加载预览…",
                                "미리 보기 불러오는 중…"
                            ));
                        }
                        if custom < parts.len() - 1 {
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                if removable && ui.small_button(tr!(
                                    "この表を削除",
                                    "Remove this table",
                                    "删除此表",
                                    "이 표 삭제"
                                )).clicked() {
                                    self.confirm = Some(Action::Remove(active));
                                }
                                if ui.small_button(tr!(
                                    "自動判定に戻す",
                                    "Reset to auto",
                                    "恢复自动检测",
                                    "자동 감지로 복원"
                                )).clicked() {
                                    self.confirm = Some(Action::Reset);
                                }
                            });
                        }
                    });
                ui.separator();
                let valid = validation(draft, all).and_then(|()| {
                    if parts.iter().any(|p| p.label == draft.label.trim()) {
                        Err(tr!(
                            "同じ名前の表があります。別の名前を入力してください。",
                            "That table name is taken. Enter another name.",
                            "已有同名表。请输入其他名称。",
                            "같은 이름의 표가 있습니다. 다른 이름을 입력하세요."
                        ))
                    } else {
                        Ok(())
                    }
                });
                if let Err(message) = valid {
                    ui.colored_label(error_color(ui), message);
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !busy
                                && valid.is_ok()
                                && self.preview.as_ref().is_some_and(|p| p.total > 0),
                            Button::new(RichText::new(tr!(
                                "表を追加",
                                "Add table",
                                "添加表",
                                "표 추가"
                            )).color(Color32::WHITE)).fill(PLUM),
                        )
                        .clicked()
                    {
                        draft.label = draft.label.trim().to_owned();
                        action = Some(Action::Edit(draft.clone()));
                    }
                    close = ui.button(tr!(
                        "キャンセル",
                        "Cancel",
                        "取消",
                        "취소"
                    )).clicked();
                    if valid.is_ok() {
                        ui.colored_label(accent(ui), location(draft));
                    }
                });
            });
        if close
            || action.is_some()
            || modal.should_close()
            || ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::W))
        {
            self.draft = None;
            self.confirm = None;
            self.preview = None;
            self.error = None;
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn part() -> Part {
        Part {
            label: "表1".into(),
            start: 6,
            end: 15,
            first: 3,
            last: 5,
            headers: 2,
            exclude: None,
            kind: Kind::Data,
        }
    }
    #[test]
    fn selector_and_editor_render_at_minimum_width() {
        let mut ui = PartsUi::default();
        let mut parts = vec![
            part(),
            Part {
                kind: Kind::Metadata,
                ..part()
            },
            Part {
                kind: Kind::Suspect,
                ..part()
            },
            Part {
                kind: Kind::All,
                ..part()
            },
        ];
        ui.set_custom_start(3);
        ui.set_counts(&[8, 2, 1, 11]);
        let ctx = egui::Context::default();
        for open in [false, true] {
            if open {
                ui.draft = Some(part());
                ui.set_projection(
                    &part(),
                    8,
                    5,
                    Headings {
                        names: &std::array::from_fn::<_, 5, _>(|_| "name".into()),
                        first: 1,
                        excel: false,
                    },
                    &[(9, vec![None, None, None, Some("v".into())])],
                );
                parts.insert(0, part());
            }
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(760., 480.),
                )),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |frame| {
                    assert!(ui.show(frame, &parts, 0, false).is_none());
                });
            });
            assert_eq!(ui.visible(), open);
        }
    }

    #[test]
    fn bounds_and_header_counts() {
        let all = Part {
            kind: Kind::All,
            ..part()
        };
        assert_eq!(location(&all), "C6〜E15");
        assert_eq!(letters(16384), "XFD");
        for p in [
            Part { start: 5, ..part() },
            Part { end: 16, ..part() },
            Part { first: 2, ..part() },
            Part { last: 6, ..part() },
            Part {
                headers: 11,
                ..part()
            },
            Part {
                label: "　".into(),
                ..part()
            },
        ] {
            assert!(validation(&p, &all).is_err());
        }
        assert!(
            validation(
                &Part {
                    headers: 10,
                    ..part()
                },
                &all
            )
            .is_ok()
        );
        assert!(
            validation(
                &Part {
                    headers: 0,
                    ..part()
                },
                &all
            )
            .is_ok()
        );
    }
    #[test]
    fn exclusions_are_inclusive_and_after_headers() {
        let all = Part {
            kind: Kind::All,
            ..part()
        };
        for (range, valid) in [
            ((7, 9), false),
            ((9, 8), false),
            ((8, 8), true),
            ((14, 15), true),
            ((15, 16), false),
        ] {
            let draft = Part {
                exclude: Some(range),
                ..part()
            };
            assert_eq!(validation(&draft, &all).is_ok(), valid);
            assert!(!same_range(&draft, &part()));
        }
    }
    #[test]
    fn limited_preview_uses_original_coordinates() {
        let draft = Part { first: 4, ..part() };
        let mut editor = PartsUi {
            draft: Some(draft.clone()),
            ..Default::default()
        };
        let names = ["a", "b", "c", "d", "e"].map(str::to_string);
        let rows = [(9, vec![None, None, None, Some("vv".into()), None])];
        let mut headings = Headings {
            names: &names,
            first: 1,
            excel: true,
        };
        editor.set_projection(&part(), 1, 10, headings, &rows);
        assert!(editor.preview.is_none(), "stale preview should be ignored");
        editor.draft.as_mut().unwrap().label = "renamed".into();
        editor.set_projection(&draft, 2, 9, headings, &rows);
        let preview = editor.preview.as_ref().unwrap();
        assert_eq!((preview.total, preview.excluded), (2, 9));
        assert_eq!(
            preview.cells,
            [
                vec!["元行", "C4 (D) · d", "C5 (E) · e"],
                vec!["9 見出し", "vv", ""]
            ]
        );
        assert_eq!(clipped("あいうえ", 2), "あい…");
        editor.set_error("範囲外".into());
        assert_eq!(editor.error.as_deref(), Some("範囲外"));
        assert!(editor.preview.is_none());
        headings.excel = false;
        editor.set_projection(&draft, 0, 10, headings, &rows);
        assert_eq!(editor.preview.as_ref().unwrap().cells[0][1], "4 · d");
        assert!(editor.error.is_none());
        assert_eq!(editor.preview.unwrap().total, 0);
    }
}
