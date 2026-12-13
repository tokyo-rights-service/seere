//! One owner for the on-disk database. Each request gets a separate
//! connection and interrupt handle. Results belong to a single tab job.
use crate::{ImportOptions, engine::*};
use anyhow::Result;
use eframe::egui::Context;
use std::{
    cell::Cell,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread,
};

#[derive(Clone)]
pub struct Snapshot {
    pub table: Table,
    pub view: View,
}
pub enum Task {
    Import(PathBuf, ImportOptions),
    Query(Snapshot),
    Inspect(Table, crate::structure::Part),
    Region(Table, crate::structure::Part),
    Locate(Table, u64),
    Unique(Snapshot, usize),
    Compare(Box<Snapshot>, Box<Snapshot>, Vec<Mapping>, Vec<Mapping>),
    Save(Snapshot, u64, crate::export::Destination, bool, bool),
}
pub enum Outcome {
    Show(Box<Snapshot>, Page),
    Saved(u64),
    Preview(u64, u64, Vec<Row>),
}
enum Signal {
    Update(Notice),
    Done(Result<Outcome>),
}
type Handle = Arc<Mutex<Option<Arc<duckdb::InterruptHandle>>>>;
pub struct Pending {
    messages: mpsc::Receiver<Signal>,
    stop: Arc<Cancel>,
    handle: Handle,
}
impl Pending {
    pub fn cancel(&self) {
        if !self.stop.request() {
            return;
        }
        if let Some(h) = self.handle.lock().unwrap().as_ref() {
            h.interrupt();
        }
    }
    pub fn cancelled(&self) -> bool {
        self.stop.is_cancelled()
    }
    pub fn poll(&self, mut notice: impl FnMut(Notice)) -> Option<Result<Outcome>> {
        loop {
            match self.messages.try_recv() {
                Ok(Signal::Update(n)) => notice(n),
                Ok(Signal::Done(r)) => return Some(r),
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Some(Err(anyhow::anyhow!(
                        "処理が終了しました。もう一度お試しください。"
                    )));
                }
            }
        }
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel();
    }
}

struct Job {
    // A closed tab drops Pending, but the database worker may still be
    // finishing the job. Hold this token until its work actually ends.
    _active: Arc<()>,
    task: Task,
    stop: Arc<Cancel>,
    handle: Handle,
    tx: mpsc::Sender<Signal>,
    ctx: Context,
}
impl Job {
    fn run(self, store: &Store) {
        if self.stop.is_cancelled() {
            self.ctx.request_repaint();
            let _ = self.tx.send(Signal::Done(Err(anyhow::anyhow!("中止"))));
            self.ctx.request_repaint();
            return;
        }
        let outcome = (|| {
            let mut w = store.worker()?;
            store.clean(&w)?;
            w.cancel = self.stop;
            *self.handle.lock().unwrap() = Some(w.db.interrupt_handle());
            w.check()?;
            let mut snapshot = match self.task {
                Task::Import(path, opts) => {
                    let table = w.import(&path, &opts, |n| {
                        let _ = self.tx.send(Signal::Update(n));
                        self.ctx.request_repaint();
                    })?;
                    Snapshot {
                        view: table.initial_view(),
                        table,
                    }
                }
                Task::Query(s) => s,
                Task::Region(raw, p) => {
                    let table = w.region(&raw, &p)?;
                    Snapshot {
                        view: table.initial_view(),
                        table,
                    }
                }
                Task::Locate(table, line) => {
                    let mut view = table.initial_view();
                    view.size = view.size.min(table.page_limit());
                    view.page = w.position(&table, line)? as usize / view.size;
                    Snapshot { table, view }
                }
                Task::Inspect(raw, p) => {
                    let (n, excluded, rows) = w.inspect(&raw, &p)?;
                    return Ok(Outcome::Preview(n, excluded, rows));
                }
                Task::Unique(s, i) => {
                    let table = w.distinct(&s.table, &s.view, i)?;
                    let mut view = View::new(2);
                    view.cols[0].set_numeric(s.view.cols[i].numeric);
                    view.cols[1].set_numeric(true);
                    Snapshot { view, table }
                }
                Task::Compare(a, b, keys, metrics) => {
                    let table = w.compare(&a.table, &a.view, &b.table, &b.view, &keys, &metrics)?;
                    let mut view = View::new(table.names.len());
                    for (i, c) in view.cols.iter_mut().enumerate() {
                        let numeric = if i < keys.len() {
                            keys[i].numeric
                        } else {
                            i > keys.len()
                        };
                        c.set_numeric(numeric);
                    }
                    Snapshot { view, table }
                }
                Task::Save(s, count, path, bom, header) => {
                    return w
                        .save(
                            &s.table,
                            &s.view,
                            count,
                            &mut path.with_cancel(w.cancel.clone()),
                            bom,
                            header,
                        )
                        .map(Outcome::Saved);
                }
            };
            snapshot.view.size = snapshot.view.size.min(snapshot.table.page_limit());
            let page = w.page(&snapshot.table, &snapshot.view)?;
            w.check()?;
            Ok(Outcome::Show(Box::new(snapshot), page))
        })();
        *self.handle.lock().unwrap() = None;
        let _ = self.tx.send(Signal::Done(outcome));
        self.ctx.request_repaint();
    }
}

pub struct Queue {
    active: Arc<()>,
    submitted: Cell<u64>,
    queries: Option<mpsc::Sender<Job>>,
    reader: Option<thread::JoinHandle<()>>,
    tx: Option<mpsc::Sender<Job>>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Queue {
    pub fn start() -> Result<Self> {
        let store = Store::new()?;
        let reader = store.reader()?;
        let (queries, requests) = mpsc::channel::<Job>();
        let reader = thread::Builder::new()
            .name("seere-read".into())
            .spawn(move || {
                for job in requests {
                    job.run(&reader);
                }
            })?;
        let (tx, rx) = mpsc::channel::<Job>();
        let thread = thread::Builder::new()
            .name("seere-data".into())
            .spawn(move || {
                loop {
                    match rx.recv_timeout(std::time::Duration::from_secs(2)) {
                        Ok(job) => job.run(&store),
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            if let Ok(w) = store.worker() {
                                let _ = store.clean(&w);
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            })?;
        Ok(Self {
            active: Arc::new(()),
            submitted: Cell::new(0),
            queries: Some(queries),
            reader: Some(reader),
            tx: Some(tx),
            thread: Some(thread),
        })
    }
    pub fn activity(&self) -> (u64, bool) {
        (self.submitted.get(), Arc::strong_count(&self.active) > 1)
    }
    pub fn submit(&self, task: Task, ctx: &Context) -> Pending {
        let (tx, messages) = mpsc::channel();
        let stop = Arc::new(Cancel::default());
        let handle = Handle::default();
        let lane = if matches!(
            &task,
            Task::Query(_) | Task::Region(..) | Task::Locate(..) | Task::Inspect(..)
        ) {
            &self.queries
        } else {
            &self.tx
        };
        self.submitted.set(self.submitted.get().wrapping_add(1));
        let _ = lane.as_ref().unwrap().send(Job {
            _active: self.active.clone(),
            task,
            stop: stop.clone(),
            handle: handle.clone(),
            tx,
            ctx: ctx.clone(),
        });
        Pending {
            messages,
            stop,
            handle,
        }
    }
}
impl Drop for Queue {
    fn drop(&mut self) {
        self.tx.take();
        self.queries.take();
        if let Some(h) = self.reader.take() {
            let _ = h.join();
        }
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}
