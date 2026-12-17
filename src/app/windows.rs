//! A viewport owns its tabs and dialogs. Only the data workers, preferences,
//! source-file protection and the authenticated bridge span all viewports.
use super::*;
use egui::ViewportId;

pub(super) struct Shared {
    pub languages: Languages,
    pub updates: update_ui::Updates,
    pub about: ViewportId,
}

pub struct Desktop {
    pub(super) windows: Vec<App>,
    shared: Shared,
    last_active: ViewportId,
}

impl Desktop {
    pub fn new(
        ctx: &Context,
        queue: Queue,
        files: Vec<PathBuf>,
        languages: Languages,
        placement: Placement,
    ) -> Self {
        setup(ctx);
        let mut main = App::new(Rc::new(queue), nisaba::Link::new(), ViewportId::ROOT);
        main.placement = placement;
        for path in files {
            main.open_path(ctx, path);
        }
        Self {
            windows: vec![main],
            shared: Shared {
                languages,
                updates: update_ui::Updates::new(ctx),
                about: ViewportId::ROOT,
            },
            last_active: ViewportId::ROOT,
        }
    }

    fn close_main(&mut self, ctx: &Context) {
        if self.windows.len() == 1 || self.shared.updates.restarting() {
            return;
        }
        // eframe treats a root close as an application exit. Move the last
        // child into that native viewport, retaining its entire session.
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        ctx.memory_mut(|m| m.close_popup());
        let mut next = self.windows.pop().unwrap();
        if self.shared.about == next.viewport {
            self.shared.about = ViewportId::ROOT;
        }
        std::mem::swap(&mut next.placement, &mut self.windows[0].placement);
        next.viewport = ViewportId::ROOT;
        next.link.take_server(&mut self.windows[0].link);
        self.windows[0] = next;
        self.last_active = ViewportId::ROOT;
        ctx.request_repaint();
    }

    fn work(&self) -> update_ui::Work {
        let (submitted, running) = self.windows[0].queue.activity();
        update_ui::Work {
            tabs: self.windows.iter().map(|w| w.tabs.len()).sum(),
            submitted,
            busy: running
                || self.windows.iter().any(|w| {
                    w.link.busy()
                        || w.saving
                        || w.comparing
                        || w.open_by_path
                        || w.spawn.is_some()
                        || w.tabs
                            .iter()
                            .any(|t| t.pending.is_some() || t.tables.ui.visible())
                }),
        }
    }

    pub(super) fn export_sources(&self) -> Vec<PathBuf> {
        self.windows
            .iter()
            .flat_map(|w| {
                let mut paths = protected_sources(&w.tabs);
                paths.extend(w.link.staged_source().cloned());
                paths
            })
            .collect()
    }

    fn show(&mut self, ctx: &Context, index: usize) {
        if ctx.input(|i| i.focused) && self.last_active != self.windows[index].viewport {
            // egui 0.31 has a single popup slot across all viewports.
            ctx.memory_mut(|m| m.close_popup());
            self.last_active = self.windows[index].viewport;
        }
        self.windows[index].show(ctx, &mut self.shared);
        let protected = if self.windows[index].saving {
            self.export_sources()
        } else {
            vec![]
        };
        let window = &mut self.windows[index];
        window.dialogs(ctx, protected);
        if self.shared.about == window.viewport {
            let work = self.work();
            self.shared.updates.show(ctx, work);
        }
    }
}

impl eframe::App for Desktop {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.windows[0].placement.track(ctx);
        if ctx.input(|i| i.viewport().close_requested()) {
            self.close_main(ctx);
        }
        for window in &mut self.windows {
            for tab in &mut window.tabs {
                tab.poll();
            }
            window.poll_link(ctx);
        }
        nisaba::route(&mut self.windows, self.last_active, ctx);
        if self.shared.languages.apply(
            self.windows
                .iter()
                .all(|w| w.tabs.is_empty() && !w.link.busy()),
        ) {
            setup_fonts(ctx);
            ctx.request_repaint();
        }
        self.show(ctx, 0);
        let mut i = 1;
        while i < self.windows.len() {
            let id = self.windows[i].viewport;
            let close = ctx.show_viewport_immediate(
                id,
                self.windows[i]
                    .placement
                    .builder
                    .clone()
                    .with_title("seere"),
                |ctx, _| {
                    self.windows[i].placement.track(ctx);
                    if ctx.input(|i| i.viewport().close_requested()) {
                        return true;
                    }
                    self.show(ctx, i);
                    false
                },
            );
            if close {
                if self.shared.about == id {
                    self.shared.about = ViewportId::ROOT;
                }
                if self.last_active == id {
                    ctx.memory_mut(|m| m.close_popup());
                    self.last_active = ViewportId::ROOT;
                }
                self.windows.remove(i);
                ctx.request_repaint();
            } else {
                i += 1;
            }
        }
        for i in 0..self.windows.len() {
            let w = &mut self.windows[i];
            if let Some(tab) = w.spawn.take() {
                let mut child = App::new(
                    w.queue.clone(),
                    w.link.child(),
                    ViewportId::from_hash_of(("seere", tables::next_key())),
                );
                child.chrome.sidebar = w.chrome.sidebar.clone();
                child.chrome.folders = w.chrome.folders;
                child.seq = tab.id;
                child.active = tab.id;
                child.tabs.push(tab);
                ctx.memory_mut(|m| m.close_popup());
                let slot = (1..)
                    .find(|slot| self.windows.iter().all(|w| w.placement.slot != *slot))
                    .unwrap();
                child.placement = Placement::load(slot, ctx.zoom_factor());
                self.last_active = child.viewport;
                self.windows.push(child);
                ctx.request_repaint();
            }
        }
    }
}

impl Tab {
    pub(super) fn fork(&self, queue: &Queue, ctx: &Context) -> Self {
        // Query the same immutable snapshot. Never re-read a possibly changed
        // source file or share grid selection, pending work or editor state.
        let mut t = Tab::new(1, self.title.clone());
        t.path = self.path.clone();
        t.opts = self.opts.clone();
        t.imported = self.imported.clone();
        t.sheet = self.sheet.clone();
        t.origins = self.origins.clone();
        t.changed = self.changed.clone();
        t.temporary = self.temporary;
        t.selected = self.selected;
        t.tables = self.tables.fork(&mut t.grid);
        t.run(queue, ctx, Task::Query(self.current.clone().unwrap()));
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::App as _;

    #[test]
    fn closing_main_preserves_the_other_window_and_releases_its_popup() -> anyhow::Result<()> {
        let ctx = Context::default();
        let mut app = Desktop::new(
            &ctx,
            Queue::start()?,
            vec![],
            Languages::new(None, Language::Ja),
            Placement::default(),
        );
        let root = &app.windows[0];
        let id = ViewportId::from_hash_of("other");
        let mut other = App::new(root.queue.clone(), root.link.child(), id);
        let mut tab = Tab::new(1, "copy".into());
        tab.temporary = true;
        tab.term = "keep".into();
        other.active = 1;
        other.tabs.push(tab);
        app.windows.push(other);
        ctx.memory_mut(|m| m.open_popup("combo".into()));
        let mut raw = egui::RawInput::default();
        raw.viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        let out = ctx.run(raw, |ctx| {
            app.update(ctx, &mut eframe::Frame::_new_kittest())
        });
        assert!(
            out.viewport_output[&ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::CancelClose)
        );
        assert_eq!(app.windows.len(), 1);
        let main = &app.windows[0];
        assert_eq!(main.viewport, ViewportId::ROOT);
        assert!(main.tabs[0].temporary);
        assert_eq!(main.tabs[0].term, "keep");
        assert!(!ctx.memory(|m| m.any_popup_open()));
        Ok(())
    }
}
