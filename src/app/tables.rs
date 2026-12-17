//! A file tab owns independent view state for each table. Switching issues
//! only a page query. A failed or cancelled query never commits a switch.
use super::*;
use crate::{
    parts_ui::{Action as Pick, PartsUi},
    structure::{Kind, Part},
};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) fn next_key() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
struct Slot {
    key: u64,
    data: Snapshot,
    count: u64,
    grid: Grid,
    selected: usize,
}
impl Slot {
    fn new(table: Table) -> Self {
        let mut view = table.initial_view();
        view.size = view.size.min(table.page_limit());
        Self {
            key: next_key(),
            count: table.total,
            data: Snapshot { table, view },
            grid: Grid::default(),
            selected: 0,
        }
    }
}
#[derive(Default)]
pub(super) struct FileTables {
    parts: Vec<Part>,
    slots: Vec<Slot>,
    active: usize,
    initial: usize,
    manual: usize,
    pub ui: PartsUi,
    pub switching: Option<Pick>,
    locate: Option<(u64, usize)>,
    requested: Option<Part>,
    preview: Option<Pending>,
}
impl FileTables {
    pub(super) fn fork(&self, grid: &mut Grid) -> Self {
        let mut file = Self {
            parts: self.parts.clone(),
            active: self.active,
            initial: self.initial,
            manual: self.manual,
            slots: self
                .slots
                .iter()
                .map(|slot| Slot {
                    key: next_key(),
                    data: slot.data.clone(),
                    count: slot.count,
                    grid: Default::default(),
                    selected: slot.selected,
                })
                .collect(),
            ..Default::default()
        };
        if let Some(last) = file.slots.last_mut() {
            if file.active + 1 == self.slots.len() {
                grid.set_sections(&file.parts[..file.manual]);
            } else {
                last.grid.set_sections(&file.parts[..file.manual]);
            }
            file.counts();
        }
        file
    }

    // The final slot always represents the full source. It remains valid
    // when a selected region has a header layout the bridge cannot express.
    pub(super) fn file_source(&self) -> Option<&crate::bridge::Source> {
        self.slots.last()?.data.table.original.as_ref()
    }

    fn counts(&mut self) {
        self.ui.set_custom_start(self.manual);
        self.ui.set_counts(
            &self
                .slots
                .iter()
                .map(|s| s.data.table.total)
                .collect::<Vec<_>>(),
        );
    }
    fn from_catalog(c: Catalog) -> Self {
        let mut file = Self {
            active: c.active,
            initial: c.active,
            manual: c.tables.len() - 1,
            ..Default::default()
        };
        for (p, t) in c.tables {
            file.parts.push(p);
            file.slots.push(Slot::new(t));
        }
        file.slots
            .last_mut()
            .unwrap()
            .grid
            .set_sections(&file.parts[..file.manual]);
        file.counts();
        file
    }
    pub fn show(&mut self, ui: &mut Ui, busy: bool, q: &Queue) -> Option<Action> {
        if self.parts.is_empty() {
            return None;
        }
        let action = self
            .ui
            .show(ui, &self.parts, self.active, busy)
            .map(Action::Parts);
        let draft = self.ui.draft().cloned().map(|mut p| {
            p.label.clear();
            p
        });
        if self.requested != draft {
            self.preview = None;

            if let Some(ref p) = draft {
                self.preview = Some(q.submit(
                    Task::Inspect(self.slots.last().unwrap().data.table.clone(), p.clone()),
                    ui.ctx(),
                ));
            }
            self.requested = draft;
        }
        if let Some(job) = &self.preview
            && let Some(result) = job.poll(|_| {})
        {
            self.preview = None;
            match result {
                Ok(Outcome::Preview(n, excluded, rows)) => self.ui.set_projection(
                    self.requested.as_ref().unwrap(),
                    n,
                    excluded,
                    Headings::from(&self.slots.last().unwrap().data.table),
                    &rows,
                ),
                Err(e) => self.ui.set_error(e.to_string()),
                _ => {}
            }
            ui.ctx().request_repaint();
        }
        action
    }
}

impl Tab {
    pub(super) fn scope_label(&self) -> String {
        let mut label = self.title.clone();
        if let Some(sheet) = &self.sheet {
            label.push_str(&format!(" / {sheet}"));
        }
        if let Some(p) = self.tables.parts.get(self.tables.active) {
            label.push_str(&trf!(
                " / {}（元行 {}–{}）",
                " / {} (source rows {}–{})",
                " / {}（原始行 {}–{}）",
                " / {} (원본 행 {}–{})",
                p.label,
                p.start,
                p.end
            ));
        }
        label
    }

    pub(super) fn table_key(&self) -> u64 {
        self.tables
            .slots
            .get(self.tables.active)
            .map_or(self.dataset, |s| s.key)
    }
    pub(super) fn comparable(&self) -> usize {
        if self.pending.is_some() {
            return 0;
        }
        if self.tables.parts.is_empty() {
            return usize::from(self.current.is_some());
        }
        self.tables
            .parts
            .iter()
            .filter(|p| p.kind == Kind::Data)
            .count()
    }
    pub(super) fn sources(&self) -> Vec<(u64, String, &Snapshot, u64)> {
        if self.pending.is_some() {
            return vec![];
        }
        let mut label = format!("{} · {}", self.id, self.title);
        if let Some(sheet) = &self.sheet {
            label.push_str(&format!(" / {sheet}"));
        }
        if self.tables.parts.is_empty() {
            return self
                .current
                .as_ref()
                .map(|s| (self.dataset, label, s, self.page.count))
                .into_iter()
                .collect();
        }
        self.tables
            .parts
            .iter()
            .zip(&self.tables.slots)
            .filter(|(p, _)| p.kind == Kind::Data)
            .map(|(p, s)| {
                (
                    s.key,
                    format!("{label} / {} ({}–{})", p.label, p.start, p.end),
                    &s.data,
                    s.count,
                )
            })
            .collect()
    }
    pub(super) fn switch(&mut self, q: &Queue, ctx: &Context, pick: Pick) {
        let f = &mut self.tables;
        let task = match &pick {
            Pick::Pick(i) => Task::Query(f.slots[*i].data.clone()),
            Pick::Edit(p) => Task::Region(f.slots.last().unwrap().data.table.clone(), p.clone()),
            Pick::Reset | Pick::Remove(_) => Task::Query(f.slots[f.initial].data.clone()),
        };
        f.switching = Some(pick);
        self.run(q, ctx, task);
    }
    pub(super) fn original(&self, ui: &mut Ui) -> Option<Action> {
        let f = &self.tables;
        let p = f.parts.get(f.active)?;
        if p.kind == Kind::All {
            return None;
        }
        let (r, c) = self.grid.cursor()?;
        let line = self.page.rows.get(r)?.0;
        ui.small_button(trf!(
            "元の{line}行目へ",
            "Go to source row {line}",
            "转到原始行 {line}",
            "원본 {line}행으로 이동"
        ))
        .on_hover_text(tr!(
            "全体の絞り込みと並べ替えを解除して移動",
            "Clear filters and sorting in the full view and go to this row",
            "清除全表的筛选和排序并转到该行",
            "전체 보기의 필터와 정렬을 해제하고 이동합니다"
        ))
        .clicked()
        .then_some(Action::Locate(line, p.first - 1 + c))
    }
    pub(super) fn locate(&mut self, q: &Queue, ctx: &Context, line: u64, col: usize) {
        let f = &mut self.tables;
        let i = f.slots.len() - 1;
        f.switching = Some(Pick::Pick(i));
        f.locate = Some((line, col));
        let table = f.slots[i].data.table.clone();
        self.run(q, ctx, Task::Locate(table, line));
    }
    pub(super) fn commit(&mut self, s: &mut Snapshot, page: &Page) {
        if let Some(c) = s.table.catalog.take() {
            self.tables = FileTables::from_catalog(*c);
        }
        let f = &mut self.tables;
        if let Some(switch) = f.switching.take() {
            let old = &mut f.slots[f.active];
            old.grid = std::mem::take(&mut self.grid);
            old.selected = self.selected;
            f.active = match switch {
                Pick::Pick(i) => i,
                Pick::Edit(p) => {
                    let i = f.slots.len() - 1;
                    f.parts.insert(i, p);
                    f.slots.insert(i, Slot::new(s.table.clone()));
                    i
                }
                Pick::Remove(i) => {
                    if i >= f.manual && i + 1 < f.slots.len() {
                        f.parts.remove(i);
                        f.slots.remove(i);
                    }
                    f.initial
                }
                Pick::Reset => {
                    let range = f.manual..f.slots.len() - 1;
                    f.parts.drain(range.clone());
                    f.slots.drain(range);
                    f.initial
                }
            };
            f.counts();
            self.grid = std::mem::take(&mut f.slots[f.active].grid);
            self.selected = f.slots[f.active].selected;
            if let Some((line, c)) = f.locate.take()
                && let Some(r) = page.rows.iter().position(|row| row.0 == line)
            {
                self.grid.reset();
                self.grid.focus_row(r, c);
                self.selected = c;
            }
        } else {
            self.grid.reset();
        }
        if let Some(slot) = f.slots.get_mut(f.active) {
            slot.data = s.clone();
            slot.count = page.count;
        }
    }
    pub(super) fn stop_switch(&mut self) {
        self.tables.switching = None;
        self.tables.locate = None;
    }
    pub(super) fn select_sheet(&mut self, q: &Queue, ctx: &Context, sheet: String) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let mut cached = std::mem::take(&mut self.siblings);
        let next = if let Some(i) = cached
            .iter()
            .position(|t| t.sheet.as_ref() == Some(&sheet) && t.current.is_some())
        {
            cached.remove(i)
        } else {
            let mut t = Tab::new(self.id, self.title.clone());
            t.path = Some(path.clone());
            t.opts = self.imported.clone();
            t.opts.sheet = Some(sheet);
            t.sheets = self.sheets.clone();
            t.run(q, ctx, Task::Import(path, t.opts.clone()));
            t
        };
        let old = std::mem::replace(self, next);
        if old.current.is_some() {
            cached.push(old);
        }
        self.siblings = cached;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Result;
    fn wait(t: &mut Tab) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while t.pending.is_some() {
            assert!(std::time::Instant::now() < deadline);
            t.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(t.error.is_empty(), "{}", t.error);
    }
    #[test]
    fn switches_preserve_filters_and_comparison_sources() -> Result<()> {
        let ctx = Context::default();
        let q = Queue::start()?;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("example.tsv");
        std::fs::write(&path, include_bytes!("../../examples/multiple-tables.tsv"))?;
        let mut t = Tab::new(3, "test".into());
        t.run(&q, &ctx, Task::Import(path, Default::default()));
        wait(&mut t);
        assert_eq!(t.comparable(), 2);
        let mut s = t.current.clone().unwrap();
        s.view.cols[1].filters = vec![(Op::Equal, "野菜".into()), (Op::Equal, "穀類".into())];
        t.run(&q, &ctx, Task::Query(s));
        wait(&mut t);
        t.selected = 3;
        t.switch(&q, &ctx, Pick::Pick(3));
        wait(&mut t);
        assert_eq!(t.selected, 0);
        assert_eq!(t.sources()[0].3, 5);
        assert_eq!(t.page.count, 8);
        t.locate(&q, &ctx, 15, 1);
        wait(&mut t);
        assert_eq!(t.grid.cursor(), Some((14, 1)));
        t.switch(&q, &ctx, Pick::Pick(1));
        wait(&mut t);
        assert_eq!((t.page.count, t.selected), (5, 3));
        let mut p = t.tables.parts[1].clone();
        p.headers = 2;
        t.switch(&q, &ctx, Pick::Edit(p));
        wait(&mut t);
        assert_eq!(t.page.count, 7);
        assert_eq!(t.current.as_ref().unwrap().table.names[0], "商品ID / 001");
        assert_eq!(t.sources().len(), 3);
        t.switch(&q, &ctx, Pick::Reset);
        wait(&mut t);
        assert_eq!(t.sources().len(), 2);
        assert_eq!(t.page.count, 5);
        let mut left = Tab::new(3, "test".into());
        let mut right = Tab::new(3, "test".into());
        left.current = t.current.clone();
        right.current = t.current.clone();
        assert_ne!(left.sources()[0].0, right.sources()[0].0);
        assert_eq!(left.sources()[0].0, left.table_key());
        Ok(())
    }
}
