use crate::engine::Mapping;
use eframe::egui::{self, Color32, RichText, Ui, vec2};

type Choice = (u64, String, Vec<String>);
type Request = (u64, u64, Vec<Mapping>, Vec<Mapping>);

const PURPLE: Color32 = Color32::from_rgb(102, 54, 166);

fn accent(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        ui.visuals().selection.stroke.color
    } else {
        PURPLE
    }
}

#[derive(Default)]
pub struct CompareUi {
    pair: Option<(u64, u64)>,
    keys: Vec<Mapping>,
    metrics: Vec<Mapping>,
}

impl CompareUi {
    fn swap(&mut self) {
        if let Some((left, right)) = self.pair {
            self.pair = Some((right, left));
            for m in self.keys.iter_mut().chain(&mut self.metrics) {
                std::mem::swap(&mut m.left, &mut m.right);
            }
        }
    }

    fn choose(&mut self, left: &Choice, right: &Choice) {
        if self.pair == Some((left.0, right.0)) {
            return;
        }
        self.pair = Some((left.0, right.0));
        self.keys = vec![Mapping::default()];
        self.metrics = vec![Mapping {
            left: usize::from(left.2.len() > 1),
            right: usize::from(right.2.len() > 1),
            numeric: true,
            unique: false,
        }];
    }

    fn validate(&self, left: usize, right: usize) -> Result<(), &'static str> {
        if self.keys.is_empty() || self.metrics.is_empty() {
            return Err(tr!(
                "グループ化する列と集計項目をそれぞれ1組以上指定してください。",
                "Select at least one pair of grouping columns and one metric.",
                "请至少指定一组分组列和一项汇总项。",
                "그룹화할 열과 집계 항목을 각각 한 쌍 이상 지정하세요."
            ));
        }
        if self
            .keys
            .iter()
            .chain(&self.metrics)
            .any(|m| m.left >= left || m.right >= right)
        {
            return Err(tr!(
                "左右それぞれに利用可能な列を指定してください。",
                "Select available columns on both sides.",
                "请分别指定左右两侧可用的列。",
                "양쪽에서 사용 가능한 열을 지정하세요."
            ));
        }
        for (index, m) in self.keys.iter().enumerate() {
            if self.keys[..index]
                .iter()
                .any(|prev| prev.left == m.left || prev.right == m.right)
            {
                return Err(tr!(
                    "グループ化する列に同じ列を複数回指定することはできません。",
                    "Use each grouping column only once.",
                    "不能重复指定同一分组列。",
                    "같은 열을 그룹화에 여러 번 사용할 수 없습니다."
                ));
            }
        }
        for (index, m) in self.metrics.iter().enumerate() {
            if self.metrics[..index]
                .iter()
                .any(|prev| prev.left == m.left && prev.right == m.right && prev.unique == m.unique)
            {
                return Err(tr!(
                    "集計する列の組み合わせと方法が重複しています。",
                    "This column pair and aggregation method are already in use.",
                    "汇总列组合及方法重复。",
                    "집계할 열 조합과 방법이 중복되었습니다."
                ));
            }
        }
        Ok(())
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        open: &mut bool,
        tables: &[Choice],
        active: u64,
    ) -> Option<Request> {
        if !*open {
            return None;
        }
        let mut cancel = false;
        let mut submit = false;
        let modal = egui::Modal::new(egui::Id::new(("seere_compare", ctx.viewport_id())))
            .frame(egui::Frame::popup(&ctx.style()).inner_margin(18))
            .show(ctx, |ui| {
                let screen = ctx.screen_rect();
                let width = (screen.width() - 72.0).clamp(300.0, 762.0);
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(8., 8.);
                ui.heading(
                    RichText::new(tr!(
                        "集計して比較",
                        "Compare totals",
                        "汇总比较",
                        "집계 비교"
                    ))
                    .color(accent(ui)),
                );
                ui.label(tr!(
                    "各表で現在抽出している全行を集計します。差は「右 − 左」です。",
                    "Includes all filtered rows in each table. Difference = right − left.",
                    "汇总各表当前筛选出的所有行。差值 = 右 − 左。",
                    "각 표에서 필터링된 모든 행을 집계합니다. 차이 = 오른쪽 − 왼쪽."
                ));
                ui.separator();
                let index = |id| tables.iter().position(|item| item.0 == id);
                let left_index = self
                    .pair
                    .and_then(|pair| index(pair.0))
                    .or_else(|| index(active))
                    .unwrap_or(0);
                let Some(first) = tables.get(left_index) else {
                    ui.label(tr!(
                        "取り込みが完了した表が2つ必要です。",
                        "Two fully loaded tables are required.",
                        "需要两个已加载完毕的表。",
                        "불러오기가 완료된 표 두 개가 필요합니다."
                    ));
                    cancel = ui.button(tr!("閉じる", "Close", "关闭", "닫기")).clicked();
                    return;
                };
                let right_index = self
                    .pair
                    .and_then(|pair| index(pair.1))
                    .filter(|&i| tables[i].0 != first.0)
                    .or_else(|| tables.iter().position(|item| item.0 != first.0));
                let Some(right_index) = right_index else {
                    ui.label(tr!(
                        "比較する別の表を開き、取り込みの完了後にお試しください。",
                        "Open another table and wait for it to load, then try again.",
                        "请打开另一个要比较的表，加载完成后重试。",
                        "비교할 다른 표를 열고 불러오기가 끝나면 다시 시도하세요."
                    ));
                    cancel = ui.button(tr!("閉じる", "Close", "关闭", "닫기")).clicked();
                    return;
                };
                let mut left = left_index;
                let mut right = right_index;
                self.choose(&tables[left], &tables[right]);
                egui::ScrollArea::both()
                    .auto_shrink([false, true])
                    .max_height((screen.height() - 220.).max(100.))
                    .show(ui, |ui| {
                        let inner = width.max(652.) - 18.;
                        ui.set_min_width(inner);
                        let tab_width = (inner - 160.) / 2.;
                        ui.horizontal(|ui| {
                            ui.strong(tr!("左", "Left", "左侧", "왼쪽"));
                            table_picker(ui, "left", &mut left, right, tables, tab_width);
                            if ui.button(tr!("入替", "Swap", "交换", "바꾸기")).clicked() {
                                self.swap();
                                std::mem::swap(&mut left, &mut right);
                            }
                            ui.strong(tr!("右", "Right", "右侧", "오른쪽"));
                            table_picker(ui, "right", &mut right, left, tables, tab_width);
                        });
                        self.choose(&tables[left], &tables[right]);
                        let a = &tables[left].2;
                        let b = &tables[right].2;
                        let col_width = (inner - 380.) / 2.;
                        ui.add_space(6.);
                        ui.push_id("keys", |ui| {
                            mapping_section(ui, &mut self.keys, a, b, false, col_width)
                        });
                        ui.separator();
                        ui.push_id("metrics", |ui| {
                            mapping_section(ui, &mut self.metrics, a, b, true, col_width)
                        });
                    });
                ui.separator();
                let check = self.validate(tables[left].2.len(), tables[right].2.len());
                if let Err(reason) = check {
                    ui.colored_label(
                        if ui.visuals().dark_mode {
                            ui.visuals().error_fg_color
                        } else {
                            Color32::from_rgb(160, 46, 52)
                        },
                        reason,
                    );
                }
                ui.horizontal(|ui| {
                    let start = egui::Button::new(
                        RichText::new(tr!("比較を実行", "Compare", "开始比较", "비교 실행"))
                            .color(Color32::WHITE),
                    )
                    .fill(PURPLE)
                    .min_size(vec2(116., 32.));
                    submit = ui.add_enabled(check.is_ok(), start).clicked();
                    cancel = ui
                        .button(tr!("キャンセル", "Cancel", "取消", "취소"))
                        .clicked();
                });
            });
        if submit {
            *open = false;
            let (left, right) = self.pair.take()?;
            return Some((
                left,
                right,
                std::mem::take(&mut self.keys),
                std::mem::take(&mut self.metrics),
            ));
        }
        if cancel || modal.should_close() {
            *open = false;
            *self = Self::default();
        }
        None
    }
}

fn table_picker(
    ui: &mut Ui,
    id: &str,
    current: &mut usize,
    exclude: usize,
    tables: &[Choice],
    width: f32,
) {
    let display = |i: usize| format!("{}  {}", i + 1, tables[i].1);
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .truncate()
        .selected_text(display(*current))
        .show_ui(ui, |ui| {
            for (i, item) in tables.iter().enumerate() {
                if item.0 != tables[exclude].0 {
                    ui.selectable_value(current, i, display(i));
                }
            }
        });
}

fn column_picker(ui: &mut Ui, id: &str, current: &mut usize, names: &[String], width: f32) {
    let display = |i: usize| {
        let Some(s) = names.get(i) else {
            return tr!("列を選択", "Select column", "选择列", "열 선택").to_owned();
        };
        let mut name: String = s.chars().take(96).collect();
        if name.len() < s.len() {
            name.push('…');
        }
        format!("{}  {}", i + 1, name)
    };
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .truncate()
        .selected_text(display(*current))
        .show_ui(ui, |ui| {
            for i in 0..names.len() {
                ui.selectable_value(current, i, display(i));
            }
        });
}

fn mapping_section(
    ui: &mut Ui,
    fields: &mut Vec<Mapping>,
    left: &[String],
    right: &[String],
    metrics: bool,
    width: f32,
) {
    ui.horizontal(|ui| {
        ui.strong(if metrics {
            tr!("集計項目", "Metrics", "汇总项", "집계 항목")
        } else {
            tr!("グループ化する列", "Group by", "分组列", "그룹화할 열")
        });
        let allow = metrics || fields.len() < left.len().min(right.len());
        if ui
            .add_enabled(
                allow,
                egui::Button::new(
                    RichText::new(tr!("＋ 追加", "+ Add", "＋ 添加", "＋ 추가")).color(accent(ui)),
                ),
            )
            .clicked()
        {
            let a = (0..left.len())
                .find(|i| !fields.iter().any(|m| m.left == *i))
                .unwrap_or_default();
            let b = (0..right.len())
                .find(|i| !fields.iter().any(|m| m.right == *i))
                .unwrap_or_default();
            let unique = metrics
                && fields
                    .iter()
                    .any(|m| m.left == a && m.right == b && !m.unique);
            fields.push(Mapping {
                left: a,
                right: b,
                numeric: metrics && !unique,
                unique,
            });
        }
    });
    let mut remove = None;
    let can_remove = fields.len() > 1;
    for (i, m) in fields.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("{:>2}", i + 1));
                column_picker(ui, "left", &mut m.left, left, width);
                ui.weak("↔");
                column_picker(ui, "right", &mut m.right, right, width);
                if metrics {
                    let before = m.unique;
                    egui::ComboBox::from_id_salt("method")
                        .width(108.)
                        .selected_text(if m.unique {
                            tr!("ユニーク件数", "Distinct count", "唯一值数", "고유값 수")
                        } else {
                            tr!("合計", "Sum", "合计", "합계")
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut m.unique,
                                false,
                                tr!("合計", "Sum", "合计", "합계"),
                            );
                            ui.selectable_value(
                                &mut m.unique,
                                true,
                                tr!("ユニーク件数", "Distinct count", "唯一值数", "고유값 수"),
                            );
                        });
                    if !m.unique || before != m.unique {
                        m.numeric = !m.unique;
                    }
                }
                ui.add_enabled(
                    !metrics || m.unique,
                    egui::Checkbox::new(
                        &mut m.numeric,
                        tr!("数字とする", "Treat as number", "视为数字", "숫자로 처리"),
                    ),
                );
                if ui
                    .add_enabled(
                        can_remove,
                        egui::Button::new(tr!("削除", "Remove", "删除", "삭제")),
                    )
                    .clicked()
                {
                    remove = Some(i);
                }
            })
        });
    }
    if let Some(i) = remove {
        fields.remove(i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mappings_stay_paired_when_sides_swap() {
        let a = (1, "a".into(), vec!["A".into(), "B".into()]);
        let b = (2, "b".into(), vec!["X".into()]);
        let mut dialog = CompareUi::default();
        dialog.choose(&a, &b);
        assert!(!dialog.keys[0].numeric);
        assert!(dialog.metrics[0].numeric);
        assert!(dialog.validate(2, 1).is_ok());
        dialog.swap();
        assert_eq!(dialog.pair, Some((2, 1)));
        assert_eq!((dialog.metrics[0].left, dialog.metrics[0].right), (0, 1));
        assert!(dialog.validate(1, 2).is_ok());
    }

    #[test]
    fn repeated_key_and_metric_are_rejected() {
        let mut dlg = CompareUi::default();
        dlg.keys.push(Mapping::default());
        dlg.metrics.push(Mapping {
            numeric: true,
            ..Default::default()
        });
        dlg.metrics.push(dlg.metrics[0].clone());
        assert!(dlg.validate(1, 1).is_err());
        dlg.metrics[1].unique = true;
        assert!(dlg.validate(1, 1).is_ok());
        dlg.keys.push(Mapping::default());
        assert!(dlg.validate(1, 1).is_err());
    }
}
