//! File-local table picker and non-destructive range editor.
use crate::{
    engine::Row,
    headings::{Headings, letters},
    structure::{Kind, Part},
};
use eframe::egui::{self, Button, Color32, DragValue, RichText, Ui};

const PLUM: Color32 = Color32::from_rgb(112, 60, 106);
const GRAY: Color32 = Color32::from_rgb(104, 97, 122);
const AMBER: Color32 = Color32::from_rgb(147, 79, 15);
const ERROR: Color32 = Color32::from_rgb(160, 45, 63);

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
    let mut text = format!(
        "{}{}〜{}{}",
        letters(p.first),
        p.start,
        letters(p.last),
        p.end
    );
    if let Some((first, last)) = p.exclude {
        text.push_str(&format!("（{first}〜{last} 行を除外）"));
    }
    text
}
fn validation(p: &Part, all: &Part) -> Result<(), &'static str> {
    if p.label.trim().is_empty() {
        return Err("表の名前を入力してください。");
    }
    if p.start < all.start || p.end > all.end || p.start > p.end {
        return Err("開始行から終了行までを元の範囲内で指定してください。");
    }
    if p.first < all.first || p.last > all.last || p.first > p.last {
        return Err("開始列から終了列までを元の範囲内で指定してください。");
    }
    if p.headers > 32 || p.headers as u64 > p.end - p.start + 1 {
        return Err("見出しの行数が範囲を超えています。");
    }
    if let Some((first, last)) = p.exclude
        && (first > last || first < p.start.saturating_add(p.headers as u64) || last > p.end)
    {
        return Err("除外する行は、見出しより後の明細から指定してください。");
    }
    Ok(())
}

fn bounds<T: egui::emath::Numeric>(ui: &mut Ui, start: &mut T, end: &mut T, low: T, high: T) {
    for (i, (value, hint)) in [(start, "開始"), (end, "終了")].into_iter().enumerate() {
        if i > 0 {
            ui.label("〜");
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
        ui.label("元の行");
        bounds(ui, &mut draft.start, &mut draft.end, all.start, all.end);
        if ui.small_button("全行").clicked() {
            draft.start = all.start;
            draft.end = all.end;
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("元の列");
        bounds(ui, &mut draft.first, &mut draft.last, all.first, all.last);
        if ui.small_button("全列").clicked() {
            draft.first = all.first;
            draft.last = all.last;
        }
        ui.colored_label(
            GRAY,
            format!("{}〜{} 列", letters(draft.first), letters(draft.last)),
        );
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("見出し");
        ui.add_sized(
            [85., 26.],
            DragValue::new(&mut draft.headers)
                .range(0..=32)
                .suffix(" 行"),
        );
        ui.colored_label(GRAY, "0 で見出しなし。空行は数えません。");
    });
    ui.horizontal_wrapped(|ui| {
        let mut enabled = draft.exclude.is_some();
        let available = draft.start.saturating_add(draft.headers as u64) <= draft.end;
        if ui
            .add_enabled(
                available || enabled,
                egui::Checkbox::new(&mut enabled, "明細の一部を除外"),
            )
            .changed()
        {
            draft.exclude = enabled.then_some((draft.end, draft.end));
        }
        if let Some((first, last)) = &mut draft.exclude {
            bounds(ui, first, last, all.start, all.end);
            ui.label("行目（両端を含む）");
        }
    });
    ui.colored_label(GRAY, "数字をクリックすると直接入力できます。");
}

fn preview_grid(ui: &mut Ui, preview: &Projection) {
    ui.horizontal_wrapped(|ui| {
        ui.strong(format!("明細 {} 行", preview.total));
        ui.colored_label(
            GRAY,
            format!(
                "見出し {} 行 ・ 対象外 {} 行",
                preview.part.headers, preview.excluded
            ),
        );
    });
    ui.colored_label(GRAY, "範囲の先頭を表示（最大 4 行 × 8 列）");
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
                                ui.colored_label(GRAY, cell);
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
            std::iter::once("元行".to_owned())
                .chain(cols.clone().map(|i| {
                    let position = headings.position(i - 1);
                    let name = clipped(&headings.names[i - 1], 10);
                    format!("{position} · {name}")
                }))
                .collect(),
        );
        for (index, (line, values)) in rows.iter().take(4).enumerate() {
            let line = if draft.exclude.is_some_and(|(a, b)| (a..=b).contains(line)) {
                format!("{line} 除外")
            } else if index < draft.headers {
                format!("{line} 見出し")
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
            Some(n) => format!("{label}  {n}行"),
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
                            format!("表を選択（{data}）")
                        };
                        action = self.picker(ui, parts, active, true, &text, PLUM);
                    } else {
                        for (i, p) in parts
                            .iter()
                            .enumerate()
                            .filter(|(_, p)| p.kind == Kind::Data)
                        {
                            if ui
                                .selectable_label(
                                    active == i,
                                    RichText::new(self.chip(i, p)).color(PLUM),
                                )
                                .on_hover_text(format!(
                                    "{}　{}　見出し {} 行",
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
                            format!("付帯情報（{extra}）")
                        };
                        if let Some(choice) = self.picker(
                            ui,
                            parts,
                            active,
                            false,
                            &text,
                            if suspects > 0 { AMBER } else { GRAY },
                        ) {
                            action = Some(choice);
                        }
                    }
                    if ui
                        .selectable_label(active == all_id, "全体")
                        .on_hover_text("見出しや付帯情報を含めて元の順序で確認")
                        .clicked()
                        && active != all_id
                    {
                        action = Some(Action::Pick(all_id));
                    }
                    ui.separator();
                }
                if simple
                    && ui
                        .selectable_label(false, "全体")
                        .on_hover_text("見出しを含めて元の順序で確認")
                        .clicked()
                {
                    action = Some(Action::Pick(all_id));
                }
                if ui.button("表の範囲を編集").clicked() {
                    self.preview = None;
                    self.error = None;
                    let mut draft = current.clone();
                    draft.kind = Kind::Data;
                    let mut number = data + 1;
                    while parts.iter().any(|part| part.label == format!("表{number}")) {
                        number += 1;
                    }
                    draft.label = format!("表{number}");
                    self.draft = Some(draft);
                    self.confirm = None;
                }
                if !simple {
                    ui.colored_label(GRAY, location(current));
                }
                if suspects > 0 {
                    ui.colored_label(AMBER, format!("要確認 {suspects}件"))
                        .on_hover_text("「付帯情報」で該当行を確認できます。");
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
                            .hint_text("表名・範囲を検索")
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
                        AMBER
                    } else {
                        PLUM
                    });
                    if ui
                        .selectable_label(active == i, text)
                        .on_hover_ui(|ui| {
                            ui.strong(&p.label);
                            if p.kind == Kind::Suspect {
                                ui.label(
                                    "表の区切りを確定できないため、別の範囲として表示しています。",
                                );
                                ui.label("「全体」で前後の行を確認してください。");
                                ui.label("「表の範囲を編集」で明細に含められます。");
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
                    ui.label("一致する表がありません。");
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
                ui.heading(RichText::new("表の範囲を編集").color(PLUM));
                ui.separator();
                if let Some(confirm) = &self.confirm {
                    let removing = matches!(confirm, Action::Remove(_));
                    ui.strong(if removing {
                        format!("「{}」を削除しますか？", parts[active].label)
                    } else {
                        "自動判定に戻しますか？".into()
                    });
                    if removing {
                        ui.label("この表と表示設定を削除します。");
                    } else {
                        ui.label("手動で追加した表とその表示設定をすべて削除します。");
                    }
                    ui.label("元のファイルは変更しません。");
                    ui.horizontal(|ui| {
                        if ui.button("戻る").clicked() {
                            self.confirm = None;
                        }
                        let text = if removing {
                            "表を削除"
                        } else {
                            "自動判定に戻す"
                        };
                        if ui
                            .add_enabled(!busy, Button::new(RichText::new(text).color(ERROR)))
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
                        ui.label("元の表を残し、指定した範囲を新しい表として追加します。");
                        ui.horizontal_wrapped(|ui| {
                            ui.label("新しい表名");
                            ui.add(
                                egui::TextEdit::singleline(&mut draft.label)
                                    .desired_width(215.)
                                    .char_limit(60),
                            );
                            ui.colored_label(GRAY, format!("全体　{}", location(all)));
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
                                AMBER,
                                "複数の範囲が含まれます。途中の見出しや集計行もデータになります。",
                            );
                        }
                        ui.separator();
                        if let Some(preview) = &self.preview {
                            preview_grid(ui, preview);
                            if preview.total == 0 {
                                ui.colored_label(
                                    ERROR,
                                    "明細が 1 行以上ある範囲を指定してください。",
                                );
                            }
                        } else if let Some(error) = &self.error {
                            ui.colored_label(ERROR, error);
                        } else if validation(draft, all).is_ok() {
                            ui.colored_label(GRAY, "プレビューを取得中…");
                        }
                        if custom < parts.len() - 1 {
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                if removable && ui.small_button("この表を削除").clicked() {
                                    self.confirm = Some(Action::Remove(active));
                                }
                                if ui.small_button("自動判定に戻す").clicked() {
                                    self.confirm = Some(Action::Reset);
                                }
                            });
                        }
                    });
                ui.separator();
                let valid = validation(draft, all).and_then(|()| {
                    if parts.iter().any(|p| p.label == draft.label.trim()) {
                        Err("同じ名前の表があります。別の名前を入力してください。")
                    } else {
                        Ok(())
                    }
                });
                if let Err(message) = valid {
                    ui.colored_label(ERROR, message);
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !busy
                                && valid.is_ok()
                                && self.preview.as_ref().is_some_and(|p| p.total > 0),
                            Button::new(RichText::new("表を追加").color(Color32::WHITE)).fill(PLUM),
                        )
                        .clicked()
                    {
                        draft.label = draft.label.trim().to_owned();
                        action = Some(Action::Edit(draft.clone()));
                    }
                    close = ui.button("キャンセル").clicked();
                    if valid.is_ok() {
                        ui.colored_label(PLUM, location(draft));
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
