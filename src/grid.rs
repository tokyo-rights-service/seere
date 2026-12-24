use crate::headings::Headings;
use crate::structure::{Kind, Part};
use eframe::egui;
use egui::{Align2, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};

const ROW: f32 = 28.0;
const HEADER: f32 = 46.0;
const GUTTER: f32 = 90.0;
struct Colors {
    ink: Color32,
    muted: Color32,
    accent: Color32,
    selected: Color32,
    rule: Color32,
    header: Color32,
    stripe: Color32,
}

impl Colors {
    fn for_ui(ui: &Ui) -> Self {
        let visuals = ui.visuals();
        if visuals.dark_mode {
            Self {
                ink: visuals.strong_text_color(),
                muted: Color32::from_rgb(194, 185, 211),
                accent: visuals.selection.stroke.color,
                selected: visuals.selection.bg_fill,
                rule: Color32::from_rgb(77, 69, 91),
                header: Color32::from_rgb(49, 43, 60),
                stripe: visuals.faint_bg_color,
            }
        } else {
            Self {
                ink: Color32::from_rgb(43, 38, 56),
                muted: Color32::from_rgb(103, 96, 121),
                accent: Color32::from_rgb(102, 54, 166),
                selected: visuals.selection.bg_fill,
                rule: Color32::from_rgb(229, 225, 236),
                header: Color32::from_rgb(249, 248, 252),
                stripe: Color32::from_rgb(252, 251, 254),
            }
        }
    }
}

const COPY_LIMIT: usize = 16 * 1024 * 1024;
type Row = (u64, Vec<Option<String>>);
type Cell = (usize, usize);

#[derive(Default)]
pub struct Grid {
    widths: Vec<f32>,
    offset: Vec2,
    anchor: Option<Cell>,
    cursor: Option<Cell>,
    detail: bool,
    detail_start: usize,
    warn_copy: bool,
    copied_summary: Option<(egui::Id, f64)>,
    sections: Vec<Part>,
    follow_cursor: bool,
}

fn value(row: &Row, column: usize) -> Option<&str> {
    row.1.get(column).and_then(Option::as_deref)
}

// Restrict work *before* laying out a cell, including cells with very long lines.
fn preview(s: &str, width: f32) -> String {
    let mut chars = s.chars();
    let mut out: String = chars
        .by_ref()
        .take((width / 5.0) as usize)
        .map(|ch| match ch {
            '\n' | '\r' => '↵',
            '\t' => ' ',
            _ => ch,
        })
        .collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

fn label(p: &egui::Painter, cell: Rect, s: &str, right: bool, color: Color32) {
    let clip = cell.shrink2(vec2(8.0, 0.0));
    // Keep a visible overflow marker even for right-aligned numbers. Losing
    // high digits at the left edge could make a large value look smaller.
    let mut job = egui::text::LayoutJob::simple_singleline(
        preview(s, cell.width()),
        FontId::proportional(13.0),
        color,
    );
    job.wrap.max_width = clip.width();
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = p.layout_job(job);
    let x = if right {
        clip.right() - galley.size().x
    } else {
        clip.left()
    };
    let y = clip.center().y - galley.size().y / 2.0;
    p.with_clip_rect(clip).galley(pos2(x, y), galley, color);
}

fn section_mark(
    ui: &mut Ui,
    p: &egui::Painter,
    cell: Rect,
    part: &Part,
    colors: &Colors,
    line: u64,
    jump: Option<u64>,
) {
    let (tag, color) = match part.kind {
        Kind::Data => (tr!("表", "T", "表", "표"), colors.accent),
        Kind::Metadata => (
            tr!("付", "M", "附", "부"),
            if ui.visuals().dark_mode {
                Color32::from_rgb(122, 214, 204)
            } else {
                Color32::from_rgb(31, 110, 104)
            },
        ),
        Kind::Suspect => (
            "!",
            if ui.visuals().dark_mode {
                ui.visuals().warn_fg_color
            } else {
                Color32::from_rgb(162, 79, 10)
            },
        ),
        Kind::All => return,
    };
    let first = line == part.start;
    let last = line == part.end;
    let rail = cell.left() + 4.0;
    let stroke = Stroke::new(2.0_f32, color);
    p.line_segment([pos2(rail, cell.top()), pos2(rail, cell.bottom())], stroke);
    for (boundary, y) in [(first, cell.top() + 1.0), (last, cell.bottom() - 2.0)] {
        if boundary {
            p.line_segment([pos2(rail, y), pos2(rail + 19.0, y)], stroke);
        }
    }
    p.text(
        pos2(rail + 11.0, cell.center().y),
        Align2::CENTER_CENTER,
        tag,
        FontId::proportional(12.0),
        color,
    );
    if jump.is_some() {
        for x in [26.0, 30.0, 34.0] {
            p.circle_filled(pos2(cell.left() + x, cell.top() + 2.0), 1.2, colors.muted);
        }
    }
    ui.interact(
        cell.intersect(p.clip_rect()),
        ui.id().with(("section", line)),
        Sense::hover(),
    )
    .on_hover_ui(|ui| {
        let boundary = match (first, last) {
            (true, true) => tr!(
                "（1行のみ）",
                " (one row)",
                "（仅一行）",
                " (한 행)"
            ),
            (true, false) => tr!(
                "（先頭）",
                " (start)",
                "（开头）",
                " (시작)"
            ),
            (false, true) => tr!(
                "（末尾）",
                " (end)",
                "（末尾）",
                " (끝)"
            ),
            _ => "",
        };
        ui.strong(format!("{}{boundary}", part.label));
        ui.label(trf!(
            "元行 {}–{}　列 {}–{}",
            "Source rows {}–{} · Columns {}–{}",
            "原始行 {}–{} · 列 {}–{}",
            "원본 행 {}–{} · 열 {}–{}",
            part.start, part.end, part.first, part.last
        ));
        if let Some(prev) = jump {
            ui.label(trf!(
                "直前の表示行からの変化　元行 {prev} → {line}",
                "Change from the previous visible row · Source {prev} → {line}",
                "相对上一显示行的变化 · 原始行 {prev} → {line}",
                "이전 표시 행과의 차이 · 원본 행 {prev} → {line}"
            ));
            ui.weak(tr!(
                "空行やセル内の改行のほか、絞り込みや並べ替えでも元行番号が飛びます。",
                "Gaps in source row numbers can result from empty rows, line breaks in cells, filtering or sorting.",
                "空行、单元格内换行、筛选或排序都可能导致原始行号不连续。",
                "빈 행, 셀 안의 줄 바꿈, 필터링 또는 정렬로 인해 원본 행 번호가 연속되지 않을 수 있습니다."
            ));
        }
    });
}

fn selected_bounds(a: Cell, b: Cell) -> (Cell, Cell) {
    ((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)))
}

fn copy_range(names: &[String], rows: &[Row], a: Cell, b: Cell, headers: bool) -> Option<String> {
    let ((top, left), (bottom, right)) = selected_bounds(a, b);
    if bottom >= rows.len() || right >= names.len() {
        return None;
    }
    if a == b && !headers {
        let text = value(&rows[top], left).unwrap_or_default();
        return (text.len() <= COPY_LIMIT).then(|| text.to_owned());
    }
    let mut out = String::new();
    if headers {
        append_record(&mut out, names[left..=right].iter().map(String::as_str))?;
    }
    for row in &rows[top..=bottom] {
        append_record(
            &mut out,
            (left..=right).map(|c| value(row, c).unwrap_or_default()),
        )?;
    }
    out.pop();
    Some(out)
}

fn append_record<'a>(out: &mut String, fields: impl Iterator<Item = &'a str>) -> Option<()> {
    for (i, s) in fields.enumerate() {
        if i > 0 {
            out.push('\t');
        }
        if s.len() > COPY_LIMIT.saturating_sub(out.len()) {
            return None;
        }
        if s.contains(['\t', '\r', '\n', '"']) {
            let doubled = s.bytes().filter(|b| *b == b'"').count();
            if out.len() + s.len() + doubled + 2 > COPY_LIMIT {
                return None;
            }
            out.push('"');
            for chunk in s.split_inclusive('"') {
                out.push_str(chunk);
                if chunk.ends_with('"') {
                    out.push('"');
                }
            }
            out.push('"');
        } else {
            out.push_str(s);
        }
    }
    out.push('\n');
    (out.len() <= COPY_LIMIT + 1).then_some(())
}

fn column_at(edges: &[f32], x: f32) -> usize {
    edges
        .partition_point(|&edge| edge <= x)
        .saturating_sub(1)
        .min(edges.len() - 2)
}

impl Grid {
    /// Preserve tabular quoting even for one cell. A blank one-column
    /// record needs explicit quotes so a receiver won't discard that row.
    pub fn selection_tsv(&self, rows: &[Row]) -> Option<String> {
        let ((top, left), (bottom, right)) = selected_bounds(self.anchor?, self.cursor?);
        let mut out = String::new();
        for row in rows.get(top..=bottom)? {
            let cells = row.1.get(left..=right)?;
            if cells.len() == 1 && cells[0].as_deref().unwrap_or_default().is_empty() {
                out.push_str("\"\"\n");
            } else {
                append_record(
                    &mut out,
                    cells.iter().map(|v| v.as_deref().unwrap_or_default()),
                )?;
            }
            if out.len() > 8 * 1024 * 1024 + 1 {
                return None;
            }
        }
        out.pop()?;
        Some(out)
    }

    pub fn cursor(&self) -> Option<(usize, usize)> {
        self.cursor
    }

    pub fn copy_selection(
        &mut self,
        ctx: &egui::Context,
        names: &[String],
        rows: &[Row],
        headers: bool,
    ) {
        let Some((a, b)) = self.anchor.zip(self.cursor) else {
            return;
        };
        if let Some(text) = copy_range(names, rows, a, b, headers) {
            ctx.copy_text(text);
        } else {
            self.warn_copy = true;
        }
    }

    pub fn detail_open(&self) -> bool {
        self.detail
    }

    pub fn set_detail(&mut self, open: bool) {
        self.detail = open && self.cursor.is_some();
        self.detail_start = 0;
    }

    /// Only the full source view has an overlay. The detected ranges are
    /// disjoint and ordered by source line, independently of the view order.
    pub fn set_sections(&mut self, parts: &[Part]) {
        self.sections = parts
            .iter()
            .filter(|p| p.kind != Kind::All)
            .cloned()
            .collect();
        self.sections.sort_by_key(|p| p.start);
    }

    fn section_at(&self, line: u64) -> Option<&Part> {
        let idx = self.sections.partition_point(|part| part.end < line);
        self.sections.get(idx).filter(|part| part.start <= line)
    }

    /// Focus a zero-based cell on the loaded page. Scroll after column widths
    /// and the actual viewport (including any footer) are known.
    pub fn focus_row(&mut self, row: usize, col: usize) {
        self.anchor = Some((row, col));
        self.cursor = self.anchor;
        self.detail = false;
        self.follow_cursor = true;
    }

    pub fn reset(&mut self) {
        let widths = std::mem::take(&mut self.widths);
        *self = Self {
            widths,
            sections: std::mem::take(&mut self.sections),
            ..Self::default()
        };
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        headings: Headings<'_>,
        rows: &[Row],
        numeric: &[bool],
        selected: &mut usize,
        summary: &[String],
    ) {
        let names = headings.names;
        let (frame, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let p = ui.painter_at(frame);
        let colors = Colors::for_ui(ui);
        p.rect_filled(frame, 0.0, ui.visuals().panel_fill);
        let gutter_width = if self.sections.is_empty() {
            GUTTER
        } else {
            GUTTER + 32.0
        };
        if names.is_empty() || frame.width() < gutter_width + 24.0 || frame.height() < HEADER + ROW
        {
            return;
        }
        *selected = (*selected).min(names.len() - 1);
        if self
            .cursor
            .is_some_and(|(r, c)| r >= rows.len() || c >= names.len())
            || self
                .anchor
                .is_some_and(|(r, c)| r >= rows.len() || c >= names.len())
        {
            self.reset();
        }
        self.widths.resize(names.len(), 165.0);
        let mut edges = Vec::with_capacity(names.len() + 1);
        edges.push(0.0);
        for width in &self.widths {
            edges.push(edges.last().unwrap() + width);
        }

        let line_count = summary.iter().map(|v| v.lines().count()).max().unwrap_or(0);
        let footer_height = if line_count > 0 && frame.height() > HEADER + 3.0 * ROW {
            (8.0 + 19.0 * line_count as f32).min(frame.height() / 3.0)
        } else {
            0.0
        };
        let body = Rect::from_min_max(
            frame.min + vec2(gutter_width, HEADER),
            frame.max - vec2(0.0, footer_height),
        );
        let size = vec2(edges[names.len()], rows.len() as f32 * ROW);

        // Let egui own scrollbars, inertia and input; the fixed areas share the
        // exact viewport used during this paint, not the next frame's offset.
        let area = ui
            .scope_builder(egui::UiBuilder::new().max_rect(body), |child| {
                child.spacing_mut().scroll = egui::style::ScrollStyle {
                    bar_width: 10.,
                    bar_inner_margin: 2.,
                    bar_outer_margin: 2.,
                    ..egui::style::ScrollStyle::solid()
                };
                // Solid bars use widget background fills for their thumbs.
                // Give them contrast even when the pointer is outside the table.
                let visuals = child.visuals_mut();
                visuals.extreme_bg_color = colors.rule;
                visuals.widgets.inactive.bg_fill = colors.muted;
                visuals.widgets.hovered.bg_fill = colors.accent;
                visuals.widgets.active.bg_fill = colors.accent;
                egui::ScrollArea::both()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .auto_shrink([false, false])
                    .min_scrolled_width(0.0)
                    .min_scrolled_height(0.0)
                    .drag_to_scroll(false)
                    .scroll_offset(self.offset)
                    .show_viewport(child, |content, viewport| {
                        content.set_min_size(size.max(viewport.size()));
                        let origin = content.max_rect().min;
                        let response = content.interact(
                            viewport.translate(origin.to_vec2()),
                            content.id().with("cells"),
                            Sense::click_and_drag(),
                        );
                        (origin, viewport, response)
                    })
            })
            .inner;
        let (origin, viewport, response) = area.inner;
        let visible = area.inner_rect.intersect(body);
        self.offset = area.state.offset;
        let first = (viewport.top().max(0.0) / ROW).floor() as usize;
        let last = ((viewport.bottom() / ROW).ceil() as usize).min(rows.len());
        let first_col = column_at(&edges, viewport.left());
        let last_col = column_at(&edges, viewport.right());
        let head = Rect::from_min_max(frame.min, pos2(frame.right(), body.top()));
        let foot = Rect::from_min_max(pos2(frame.left(), body.bottom()), frame.max);
        let strip = Rect::from_min_max(
            pos2(visible.left(), frame.top()),
            pos2(visible.right(), frame.bottom()),
        );
        let cells = p.with_clip_rect(visible);
        let column_painter = p.with_clip_rect(strip);
        let left = p.with_clip_rect(Rect::from_min_max(
            pos2(frame.left(), visible.top()),
            pos2(body.left(), visible.bottom()),
        ));
        let line = Stroke::new(1.0_f32, colors.rule);

        let pick = |pos: Pos2| -> Option<Cell> {
            let delta = pos - origin;
            if delta.x < 0.0 || delta.x >= size.x || delta.y < 0.0 || delta.y >= size.y {
                return None;
            }
            Some(((delta.y / ROW) as usize, column_at(&edges, delta.x)))
        };
        if response.clicked() || response.drag_started() {
            response.request_focus();
            let pos = if response.drag_started() {
                ui.input(|i| i.pointer.press_origin())
            } else {
                response.interact_pointer_pos()
            };
            if let Some(cell) = pos.and_then(pick) {
                self.select(cell, ui.input(|i| i.modifiers.shift), selected);
                if response.double_clicked() {
                    self.set_detail(true);
                }
            }
        }
        if response.dragged()
            && let Some(cell) = response.interact_pointer_pos().and_then(pick)
        {
            self.select(cell, true, selected);
        }
        if std::mem::take(&mut self.follow_cursor)
            && let Some((r, c)) = self.cursor
        {
            *selected = c;
            let available = visible.size();
            let target = vec2(edges[c], r as f32 * ROW);
            let padding = (available - vec2(self.widths[c], ROW)).max(Vec2::ZERO) * 0.5;
            self.offset = (target - padding).clamp(Vec2::ZERO, (size - available).max(Vec2::ZERO));
            response.request_focus();
            ui.ctx().request_repaint();
        } else if response.has_focus() && !rows.is_empty() && !self.detail {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                )
            });
            if let Some(cell) = self.keyboard(ui, names, rows, *selected, visible.height()) {
                self.select(cell, ui.input(|i| i.modifiers.shift), selected);
                let (r, c) = cell;
                let target = Rect::from_min_size(
                    origin + vec2(edges[c], r as f32 * ROW),
                    vec2(self.widths[c], ROW),
                );
                self.offset.x += (target.right() - visible.right()).max(0.0);
                self.offset.x += (target.left() - visible.left()).min(0.0);
                self.offset.y += (target.bottom() - visible.bottom()).max(0.0);
                self.offset.y += (target.top() - visible.top()).min(0.0);
                ui.ctx().request_repaint();
            }
        }

        p.rect_filled(head, 0.0, colors.header);
        p.rect_filled(foot, 0.0, colors.header);
        p.rect_filled(
            Rect::from_min_max(frame.min, pos2(body.left(), frame.bottom())),
            0.0,
            colors.header,
        );
        let gutter = |y, h| Rect::from_min_size(pos2(frame.left(), y), vec2(gutter_width, h));
        let gutter_header = gutter(head.top(), HEADER);
        label(
            &p,
            gutter_header,
            tr!("元行", "Source row", "原始行", "원본 행"),
            true,
            colors.muted,
        );
        if !self.sections.is_empty() {
            label(
                &p,
                gutter_header,
                tr!("区間", "Part", "区段", "구간"),
                false,
                colors.muted,
            );
            ui.interact(gutter_header, ui.id().with("sections"), Sense::hover())
                .on_hover_text(tr!(
                    "表＝明細表　付＝付帯情報　!＝要確認\n上下の線は元の区間の先頭・末尾、点は直前の表示行から元行番号が連続していない箇所です。",
                    "T = table · M = metadata · ! = review\nLines mark the first and last rows of a section. Dots indicate a gap in source row numbers.",
                    "表＝明细表　附＝附加信息　!＝待确认\n上下横线标记原区段的首尾。点表示原始行号与上一显示行不连续。",
                    "표 = 데이터 표 · 부 = 부가 정보 · ! = 확인 필요\n위아래 선은 원래 구간의 시작과 끝을 나타냅니다. 점은 원본 행 번호가 이전 표시 행과 이어지지 않음을 나타냅니다."
                ));
        }
        if footer_height > 0.0 {
            label(
                &p,
                gutter(foot.top(), footer_height),
                tr!("集計", "Summary", "汇总", "집계"),
                true,
                colors.accent,
            );
        }

        let bounds = self
            .anchor
            .zip(self.cursor)
            .map(|(a, b)| selected_bounds(a, b));
        for (r, row) in rows.iter().enumerate().take(last).skip(first) {
            let y = origin.y + r as f32 * ROW;
            let rect = Rect::from_min_size(pos2(body.left(), y), vec2(visible.width(), ROW));
            if r % 2 == 1 {
                cells.rect_filled(rect, 0.0, colors.stripe);
            }
            let number = gutter(y, ROW);
            if self.cursor.is_some_and(|c| c.0 == r) {
                left.rect_filled(number, 0.0, colors.selected);
            }
            if let Some(part) = self.section_at(row.0) {
                // Gaps between displayed source numbers may also come from
                // quoted newlines, filtering or sorting. Never infer blank rows.
                let jump = r
                    .checked_sub(1)
                    .map(|prev| rows[prev].0)
                    .filter(|prev| prev.checked_add(1) != Some(row.0));
                section_mark(ui, &left, number, part, &colors, row.0, jump);
            }
            let mut digits = number;
            digits.min.x = digits.max.x - GUTTER;
            label(&left, digits, &row.0.to_string(), true, colors.muted);
            left.line_segment([number.left_bottom(), number.right_bottom()], line);
            cells.line_segment([rect.left_bottom(), rect.right_bottom()], line);
        }
        if rows.is_empty() {
            cells.text(
                visible.center(),
                Align2::CENTER_CENTER,
                tr!(
                    "表示する行がありません",
                    "No rows to display",
                    "没有可显示的行",
                    "표시할 행이 없습니다"
                ),
                FontId::proportional(14.0),
                colors.muted,
            );
        }
        for c in first_col..=last_col {
            let x = origin.x + edges[c];
            let width = self.widths[c];
            let title = Rect::from_min_size(pos2(x, head.top()), vec2(width, HEADER));
            let hit = title.shrink2(vec2(4., 0.)).intersect(strip);
            let id = response.id.with(c);
            let header_response = ui.interact(hit, id, Sense::click());
            let active = *selected == c;
            if active || header_response.hovered() {
                column_painter.rect_filled(
                    title,
                    0.0,
                    if active { colors.selected } else { colors.rule },
                );
            }
            if header_response.clicked() {
                *selected = c;
                self.cursor = None;
                self.anchor = None;
                self.detail = false;
                ui.ctx().request_repaint();
            }
            if active {
                column_painter.line_segment(
                    [title.left_bottom(), title.right_bottom()],
                    Stroke::new(3.0_f32, colors.accent),
                );
            }
            let number = numeric.get(c).copied().unwrap_or(false);
            let position = headings.position(c);
            let kind = if numeric.is_empty() {
                tr!("判定中", "Checking", "检测中", "확인 중")
            } else if number {
                tr!("数字", "Number", "数字", "숫자")
            } else {
                tr!("文字", "Text", "文本", "텍스트")
            };
            // Keep the address visible even at minimum width. On narrow
            // columns the type can share the second line with the name.
            let top = title.top() + 12.0;
            let address = column_painter.text(
                pos2(title.left() + 8.0, top),
                Align2::LEFT_CENTER,
                &position,
                FontId::proportional(11.5),
                if active { colors.accent } else { colors.muted },
            );
            let mut name_rect = title;
            name_rect.min.y += 19.0;
            name_rect.max.y -= 2.0;
            let kind_text = column_painter.layout_no_wrap(
                kind.to_owned(),
                FontId::proportional(11.0),
                colors.muted,
            );
            let kind_x = title.right() - 9.0 - kind_text.size().x;
            let kind_y = if kind_x < address.right() + 5.0 {
                name_rect.max.x = kind_x;
                name_rect.center().y
            } else {
                top
            };
            let kind_pos = pos2(kind_x, kind_y - kind_text.size().y * 0.5);
            column_painter.galley(kind_pos, kind_text, colors.muted);
            label(
                &column_painter,
                name_rect,
                &names[c],
                false,
                if active { colors.accent } else { colors.ink },
            );

            let handle =
                Rect::from_center_size(title.right_center(), vec2(8.0, HEADER)).intersect(strip);
            let resize = ui
                .interact(handle, id.with("resize"), Sense::click_and_drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            if resize.dragged() {
                self.widths[c] = (width + resize.drag_delta().x).clamp(92.0, 960.0);
                ui.ctx().request_repaint();
            }
            if resize.double_clicked() {
                let measure = |s: &str| {
                    p.layout_no_wrap(preview(s, 960.0), FontId::proportional(13.0), colors.ink)
                        .size()
                        .x
                };
                let mut best =
                    (measure(&names[c]) + 20.0).max(address.width() + measure(kind) + 24.0);
                for row in rows.iter().take(last).skip(first) {
                    best = best.max(measure(value(row, c).unwrap_or_default()) + 20.);
                }
                self.widths[c] = best.clamp(92.0, 960.0);
                ui.ctx().request_repaint();
            }

            for (r, row) in rows.iter().enumerate().take(last).skip(first) {
                let rect =
                    Rect::from_min_size(pos2(x, origin.y + r as f32 * ROW), vec2(width, ROW));
                if bounds
                    .is_some_and(|((a, b), (z, w))| (a..=z).contains(&r) && (b..=w).contains(&c))
                {
                    cells.rect_filled(rect.shrink(0.5), 0.0, colors.selected);
                }
                if self.cursor == Some((r, c)) {
                    cells.rect_stroke(
                        rect,
                        0.0,
                        Stroke::new(1.6_f32, colors.accent),
                        egui::StrokeKind::Inside,
                    );
                }
                if let Some(s) = value(row, c) {
                    label(&cells, rect, s, number, colors.ink);
                }
            }
            if let Some(s) = summary.get(c).filter(|_| footer_height > 0.0) {
                let foot_painter = column_painter.with_clip_rect(foot);
                for (n, item) in s.lines().enumerate() {
                    let rect = Rect::from_min_size(
                        pos2(x, foot.top() + 4.0 + n as f32 * 19.0),
                        vec2(width, 19.0),
                    );
                    let hit = rect.intersect(foot_painter.clip_rect());
                    if hit.is_positive()
                        && let Some(value) = crate::engine::summary_number(item)
                    {
                        self.summary_interaction(
                            ui,
                            &response,
                            hit,
                            id.with(("summary", n, item)),
                            item,
                            value,
                        );
                    }
                    label(&foot_painter, rect, item, number, colors.accent);
                }
            }
            let x = title.right();
            column_painter.line_segment([pos2(x, frame.top()), pos2(x, visible.bottom())], line);
            column_painter.line_segment([pos2(x, foot.top()), pos2(x, frame.bottom())], line);
        }
        p.line_segment([head.left_bottom(), head.right_bottom()], line);
        p.line_segment([foot.left_top(), foot.right_top()], line);
        p.line_segment(
            [
                pos2(body.left(), frame.top()),
                pos2(body.left(), frame.bottom()),
            ],
            line,
        );
        p.rect_stroke(frame, 0.0, line, egui::StrokeKind::Inside);
        self.dialogs(ui, response.id, rows, headings);
    }

    fn summary_interaction(
        &mut self,
        ui: &Ui,
        grid: &egui::Response,
        hit: Rect,
        id: egui::Id,
        item: &str,
        value: &str,
    ) {
        let metric = ui
            .interact(hit, id, Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if metric.hovered() {
            ui.painter().rect_filled(hit, 0.0, Colors::for_ui(ui).rule);
        }
        if metric.clicked() {
            ui.ctx().copy_text(value.to_owned());
            self.copied_summary = Some((metric.id, ui.input(|i| i.time)));
            grid.request_focus();
        }
        if metric.hovered()
            && self
                .copied_summary
                .is_some_and(|(id, at)| id == metric.id && ui.input(|i| i.time) - at < 1.0)
        {
            metric.show_tooltip_text(trf!(
                "{value} をコピーしました",
                "Copied {value}",
                "已复制 {value}",
                "{value} 복사됨"
            ));
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(1));
        } else {
            metric.on_hover_ui(|ui| {
                ui.label(item);
                ui.label(tr!(
                    "クリックで数値をコピー",
                    "Click to copy the number",
                    "点击复制数值",
                    "클릭하여 숫자 복사"
                ));
            });
        }
    }

    fn select(&mut self, cell: Cell, extend: bool, selected: &mut usize) {
        if !extend || self.anchor.is_none() {
            self.anchor = Some(cell);
        }
        self.cursor = Some(cell);
        *selected = cell.1;
    }

    fn keyboard(
        &mut self,
        ui: &Ui,
        names: &[String],
        rows: &[Row],
        selected: usize,
        height: f32,
    ) -> Option<Cell> {
        let page = ((height / ROW).floor() as usize).max(1);
        let (r, c) = self.cursor.unwrap_or((0, selected));
        let (key, copy, headers) = ui.input(|i| {
            let key = [
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::ArrowUp,
                Key::ArrowDown,
                Key::PageUp,
                Key::PageDown,
                Key::Enter,
                Key::Escape,
            ]
            .into_iter()
            .find(|&k| i.key_pressed(k));
            let copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy))
                || (i.modifiers.command && i.key_pressed(Key::C));
            (key, copy, i.modifiers.shift)
        });
        if copy {
            self.copy_selection(ui.ctx(), names, rows, headers);
        }
        match key? {
            Key::ArrowLeft => Some((r, c.saturating_sub(1))),
            Key::ArrowRight => Some((r, (c + 1).min(names.len() - 1))),
            Key::ArrowUp => Some((r.saturating_sub(1), c)),
            Key::ArrowDown => Some(((r + 1).min(rows.len() - 1), c)),
            Key::PageUp => Some((r.saturating_sub(page), c)),
            Key::PageDown => Some(((r + page).min(rows.len() - 1), c)),
            Key::Enter => {
                self.detail = true;
                self.detail_start = 0;
                Some((r, c))
            }
            Key::Escape => {
                self.cursor = None;
                self.anchor = None;
                None
            }
            _ => None,
        }
    }

    fn dialogs(&mut self, ui: &Ui, id: egui::Id, rows: &[Row], headings: Headings<'_>) {
        if self.warn_copy {
            egui::Window::new(tr!(
                "コピーできません",
                "Cannot copy",
                "无法复制",
                "복사할 수 없습니다"
            )).id(id.with("limit")).collapsible(false)
                .open(&mut self.warn_copy).show(ui.ctx(), |ui|{
                    ui.label(tr!(
                        "16 MiB を超える選択範囲です。範囲を小さくするか、ファイル出力を使ってください。",
                        "Selection exceeds 16 MiB. Select a smaller range or export to a file.",
                        "所选范围超过 16 MiB。请缩小范围或导出到文件。",
                        "선택 범위가 16 MiB를 초과합니다. 범위를 줄이거나 파일로 내보내세요."
                    ));
                });
        }
        if self.detail
            && let Some((r, c)) = self.cursor
        {
            let text = value(&rows[r], c);
            let content = text.unwrap_or_default();
            let from = content.floor_char_boundary(self.detail_start.min(content.len()));
            let to = content.floor_char_boundary((from + 4096).min(content.len()));
            let mut open = true;
            egui::Window::new(tr!(
                "セルの詳細",
                "Cell details",
                "单元格详情",
                "셀 세부 정보"
            ))
            .id(id.with("details"))
            .open(&mut open)
            .default_width(450.0_f32.min(ui.ctx().screen_rect().width() - 40.0))
            .collapsible(false)
            .show(ui.ctx(), |ui| {
                ui.strong(trf!(
                    "元行 {}   ·   列 {}   ·   {}",
                    "Source row {}   ·   Column {}   ·   {}",
                    "原始行 {}   ·   列 {}   ·   {}",
                    "원본 행 {}   ·   열 {}   ·   {}",
                    rows[r].0,
                    headings.position(c),
                    preview(&headings.names[c], 320.0)
                ));
                ui.separator();
                if content.is_empty() {
                    ui.weak(if text.is_some() {
                        tr!("空文字", "Empty string", "空字符串", "빈 문자열")
                    } else {
                        tr!("未入力", "No value", "未输入", "미입력")
                    });
                } else {
                    egui::ScrollArea::both().max_height(280.).show(ui, |ui| {
                        ui.add(
                            egui::Label::new(&content[from..to])
                                .selectable(true)
                                .extend(),
                        );
                    });
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if content.len() > 4096 {
                        if ui
                            .add_enabled(
                                from > 0,
                                egui::Button::new(tr!("前", "Previous", "上一页", "이전")),
                            )
                            .clicked()
                        {
                            self.detail_start =
                                content.ceil_char_boundary(from.saturating_sub(4096));
                        }
                        ui.label(format!("{}–{} / {} B", from + 1, to, content.len()));
                        if ui
                            .add_enabled(
                                to < content.len(),
                                egui::Button::new(tr!("次", "Next", "下一页", "다음")),
                            )
                            .clicked()
                        {
                            self.detail_start = to;
                        }
                    }
                    if ui
                        .button(tr!("全体をコピー", "Copy all", "复制全部", "전체 복사"))
                        .clicked()
                    {
                        if content.len() <= COPY_LIMIT {
                            ui.ctx().copy_text(content.to_owned());
                        } else {
                            self.warn_copy = true;
                        }
                    }
                });
            });
            self.detail = open && !ui.input(|i| i.key_pressed(Key::Escape));
            if !self.detail {
                ui.memory_mut(|m| m.request_focus(id));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_only_use_the_current_grid_and_keep_the_copy_limit() {
        let ctx = egui::Context::default();
        let names = ["A".into(), "B".into()];
        let rows = [(1, vec![Some("0012".into()), Some("102".into())])];
        let mut first = Grid::default();
        let mut second = Grid::default();
        first.focus_row(0, 0);
        second.set_detail(true);
        assert!(!second.detail_open());
        second.focus_row(0, 1);
        second.set_detail(true);
        assert!(second.detail_open() && !first.detail_open());
        let output = ctx.run(Default::default(), |ctx| {
            second.copy_selection(ctx, &names, &rows, true);
            first.copy_selection(ctx, &names, &rows, false);
        });
        assert_eq!(
            output.platform_output.commands,
            [
                egui::OutputCommand::CopyText("B\n102".into()),
                egui::OutputCommand::CopyText("0012".into())
            ]
        );
        second.set_detail(false);
        assert!(!second.detail_open());
        let huge = [(1, vec![Some("a".repeat(COPY_LIMIT + 1))])];
        let output = ctx.run(Default::default(), |ctx| {
            first.copy_selection(ctx, &names, &huge, false);
        });
        assert!(output.platform_output.commands.is_empty());
        assert!(first.warn_copy && !second.warn_copy);
    }

    #[test]
    fn clicking_summary_copies_only_the_clicked_number_and_preserves_selection() {
        let ctx = egui::Context::default();
        let mut grid = Grid::default();
        grid.focus_row(0, 0);
        let mut selected = 0;
        let names = ["Item".into(), "Amount".into(), "Other".into()];
        let rows = [(1, vec![Some("A".into()), None, None])];
        let summary = [
            String::new(),
            "Partial Sum -12.00\nBlank 2".into(),
            "Sum —\n合計 桁数超過".into(),
        ];
        let mut frame = |events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640., 300.))),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    grid.show(
                        ui,
                        Headings {
                            names: &names,
                            first: 1,
                            excel: false,
                        },
                        &rows,
                        &[false, true, true],
                        &mut selected,
                        &summary,
                    );
                });
            })
        };
        let initial = frame(vec![]);
        for (label, expected) in [
            ("Partial Sum -12.00", Some("-12.00")),
            ("Blank 2", Some("2")),
            ("Sum —", None),
            ("合計 桁数超過", None),
        ] {
            let pos = initial
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => Some(s.clip_rect.center()),
                    _ => None,
                })
                .unwrap();
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let output = frame(vec![
                egui::Event::PointerMoved(pos),
                button(true),
                button(false),
            ]);
            let commands = expected.map(|v| egui::OutputCommand::CopyText(v.into()));
            assert_eq!(
                output.platform_output.commands,
                commands.as_slice(),
                "{label}"
            );
        }
        assert_eq!(selected, 0);
        assert_eq!(grid.cursor(), Some((0, 0)));
        assert_eq!(grid.anchor, Some((0, 0)));
    }

    #[test]
    fn narrow_table_keeps_original_values_and_selection_in_both_themes() {
        for visuals in [egui::Visuals::light(), egui::Visuals::dark()] {
            let ctx = egui::Context::default();
            let selection = visuals.selection.bg_fill;
            ctx.set_visuals(visuals);
            let names = ["Product".into(), "Qty".into()];
            let rows = [(1, vec![Some("00013".into()), Some("50".into())])];
            let mut grid = Grid::default();
            grid.focus_row(0, 0);
            for scale in [1., 2.] {
                let mut input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 190.))),
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(scale);
                let output = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        grid.show(
                            ui,
                            Headings {
                                names: &names,
                                first: 1,
                                excel: false,
                            },
                            &rows,
                            &[false, true],
                            &mut 0,
                            &[String::new(), "Total 50".into()],
                        );
                    });
                });
                assert_eq!(output.pixels_per_point, scale);
                let shapes = &output.shapes;
                assert!(
                    shapes
                        .iter()
                        .any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == selection))
                );
                for text in ["Product", "00013", "Total 50"] {
                    assert!(shapes.iter().any(|s| matches!(&s.shape,
                        egui::Shape::Text(t) if t.galley.text() == text && s.clip_rect.contains(t.pos))));
                }
            }
        }
    }

    #[test]
    fn narrow_headers_show_position_separately_from_name_and_type() {
        use crate::i18n::{Language::*, set_language};

        for (language, label) in [(Ja, "数字"), (En, "Number"), (Zh, "数字"), (Ko, "숫자")] {
            set_language(language);
            check_header_layout(label);
        }
    }

    fn check_header_layout(type_label: &str) {
        let ctx = egui::Context::default();
        let mut grid = Grid {
            widths: vec![92.0],
            ..Default::default()
        };
        let names = ["ID".to_owned()];
        let mut selected = 0;
        for (excel, position) in [(true, "C16384 (XFD)"), (false, "16384")] {
            let headings = Headings {
                names: &names,
                first: 16384,
                excel,
            };
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    grid.show(ui, headings, &[], &[true], &mut selected, &[]);
                });
            });
            let rect = |text: &str| {
                output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == text => {
                            Some(Rect::from_min_size(t.pos, t.galley.size()))
                        }
                        _ => None,
                    })
                    .expect("missing header text")
            };
            let marker = rect(position);
            let name = rect("ID");
            let kind = rect(type_label);
            assert!(marker.bottom() <= name.top());
            assert!(!marker.intersects(kind));
            assert!(!name.intersects(kind));
        }
    }

    #[test]
    fn both_scrollbars_are_visible_without_hover_even_when_rows_fit() {
        for visuals in [egui::Visuals::light(), egui::Visuals::dark()] {
            let ctx = egui::Context::default();
            ctx.set_visuals(visuals);
            for (cols, count) in [(1, 0), (1, 2), (12, 100)] {
                let names = vec![String::new(); cols];
                let rows: Vec<Row> = (1..=count).map(|n| (n, vec![])).collect();
                let mut grid = Grid::default();
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(520., 300.))),
                    ..Default::default()
                };
                let mut thumbs = Color32::TRANSPARENT;
                let output = ctx.run(input, |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            thumbs = Colors::for_ui(ui).muted;
                            grid.show(
                                ui,
                                Headings {
                                    names: &names,
                                    first: 1,
                                    excel: false,
                                },
                                &rows,
                                &[],
                                &mut 0,
                                &[],
                            );
                        });
                });
                // Sample the first part of each track, outside the data cells.
                for point in [pos2(513., HEADER + 6.), pos2(GUTTER + 6., 293.)] {
                    assert!(
                        output.shapes.iter().any(|s| matches!(&s.shape,
                        egui::Shape::Rect(r) if r.fill == thumbs && r.rect.contains(point)
                            && s.clip_rect.contains(point))),
                        "missing thumb at {point:?}"
                    );
                }
                assert_eq!(grid.offset, Vec2::ZERO);
            }
        }
    }

    #[test]
    fn paint_and_select_in_large_grid_without_window() {
        let ctx = egui::Context::default();
        let mut grid = Grid::default();
        let names: Vec<_> = (0..2000).map(|i| format!("Col {i}")).collect();
        let rows: Vec<Row> = (0..5000)
            .map(|i| (i + 1, vec![Some(i.to_string())]))
            .collect();
        let mut selected = 0;
        let click = pos2(284.0, 8.0 + HEADER + ROW * 0.5);
        for action in [None, Some(true), Some(false)] {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640., 480.))),
                ..Default::default()
            };
            if let Some(pressed) = action {
                input.events.push(egui::Event::PointerMoved(click));
                input.events.push(egui::Event::PointerButton {
                    pos: click,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    grid.show(
                        ui,
                        Headings {
                            names: &names,
                            first: 1,
                            excel: false,
                        },
                        &rows,
                        &[],
                        &mut selected,
                        &["5000".into()],
                    );
                });
            });
            assert!(output.shapes.len() < 1000);
        }
        assert_eq!(selected, 1);
        assert_eq!(grid.cursor, Some((0, 1)));
        grid.reset();
        assert!(grid.cursor.is_none());
    }

    #[test]
    fn original_line_overlay_survives_reset_and_follow_uses_both_axes() {
        let mut grid = Grid::default();
        let data = Part {
            label: "表1".into(),
            start: 5,
            end: 1200,
            first: 1,
            last: 40,
            headers: 1,
            exclude: None,
            kind: Kind::Data,
        };
        let info = Part {
            label: "付帯情報1".into(),
            start: 1,
            end: 2,
            headers: 0,
            kind: Kind::Metadata,
            ..data.clone()
        };
        let all = Part {
            start: 1,
            kind: Kind::All,
            ..data.clone()
        };
        grid.set_sections(&[data.clone(), all, info.clone()]);
        grid.reset();
        assert_eq!(grid.section_at(5), Some(&data));
        assert_eq!(grid.section_at(1200), Some(&data));
        assert_eq!(grid.section_at(3), None);
        assert_eq!(grid.section_at(2), Some(&info));

        let ctx = egui::Context::default();
        let names = vec![String::new(); 40];
        // Reversed source order and skipped numbers, as in a sorted filter.
        let rows: Vec<Row> = (1..=1200).rev().step_by(2).map(|i| (i, vec![])).collect();
        let mut selected = 0;
        grid.focus_row(599, 39);
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640., 480.))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    grid.show(
                        ui,
                        Headings {
                            names: &names,
                            first: 1,
                            excel: false,
                        },
                        &rows,
                        &[],
                        &mut selected,
                        &[],
                    );
                });
            });
        }
        assert_eq!(grid.cursor(), Some((599, 39)));
        assert_eq!(selected, 39);
        assert!((40.0 * 165.0 - 640.0..=39.0 * 165.0).contains(&grid.offset.x));
        assert!((600.0 * ROW - 480.0..=599.0 * ROW).contains(&grid.offset.y));
        grid.set_sections(&[]);
        assert_eq!(grid.section_at(2), None);
    }

    #[test]
    fn visible_columns_follow_width_boundaries() {
        let edges = [0.0, 120.0, 220.0, 800.0];
        assert_eq!(column_at(&edges, 119.9), 0);
        assert_eq!(column_at(&edges, 120.0), 1);
        assert_eq!(column_at(&edges, 900.0), 2);
    }

    #[test]
    fn copy_preserves_original_values_and_quotes_fields() {
        let names = ["列1".to_owned(), "列2".to_owned()];
        let rows = [
            (10, vec![Some("001".into()), Some("A\tB".into())]),
            (12, vec![None, Some("\"C\"\nD".into())]),
        ];
        assert_eq!(
            copy_range(&names, &rows, (1, 1), (0, 0), true).unwrap(),
            "列1\t列2\n001\t\"A\tB\"\n\t\"\"\"C\"\"\nD\""
        );
        assert_eq!(
            copy_range(&names, &rows, (1, 1), (1, 1), false).unwrap(),
            "\"C\"\nD"
        );
    }

    #[test]
    fn huge_cell_preview_is_bounded() {
        let s = "今".repeat(1_000_000);
        let display = preview(&s, 100.);
        assert!(display.ends_with('…'));
        assert!(display.len() <= 63);
    }
}
