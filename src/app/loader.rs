use crate::document::source::HighlightCache;
use crate::document::{self, FileData, FileEntry};
use crate::git::{ChangedFile, Repo, Scope, ScopeSpec, files};
use anyhow::Result;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};

pub struct Scan {
    pub scope: Scope,
    pub changed: Vec<ChangedFile>,
    pub all_files: Vec<String>,
}

pub fn scan(repo: &Repo, spec: &ScopeSpec) -> Result<Scan> {
    let scope = Scope::resolve(repo, spec)?;
    let changed = files::changed_files(repo, &scope)?;
    let all_files = files::all_files(repo, &scope)?;
    Ok(Scan {
        scope,
        changed,
        all_files,
    })
}

pub enum Msg {
    Scanned { seq: u64, result: Result<Scan> },
    File { seq: u64, data: Arc<FileData> },
    RepoChanged,
    StateChanged,
}

pub(super) enum Request {
    Scan {
        seq: u64,
    },
    File {
        seq: u64,
        entry: Box<FileEntry>,
        scope: Box<Scope>,
    },
}

struct Work {
    repo: Repo,
    spec: ScopeSpec,
    context: u32,
    cache: HighlightCache,
}

impl Work {
    fn run(&mut self, request: Request) -> Msg {
        match request {
            Request::Scan { seq } => Msg::Scanned {
                seq,
                result: scan(&self.repo, &self.spec),
            },
            Request::File { seq, entry, scope } => Msg::File {
                seq,
                data: Arc::new(document::load(
                    &self.repo,
                    &scope,
                    &entry,
                    self.context,
                    &mut self.cache,
                )),
            },
        }
    }
}

/// Runs Git and highlighting work off the input path. Requests that were
/// superseded while queued are dropped before any work is done.
pub struct Loader(LoaderKind);

enum LoaderKind {
    Threaded(Sender<Request>),
    Inline(Box<Work>, VecDeque<Msg>),
}

impl Loader {
    pub fn threaded(repo: &Repo, spec: &ScopeSpec, context: u32, results: Sender<Msg>) -> Loader {
        let (tx, rx) = mpsc::channel::<Request>();
        let mut work = Work::new(repo, spec, context);
        std::thread::spawn(move || {
            while let Ok(first) = rx.recv() {
                let (mut scan, mut file) = (None, None);
                for request in std::iter::once(first).chain(rx.try_iter()) {
                    match request {
                        Request::Scan { .. } => scan = Some(request),
                        Request::File { .. } => file = Some(request),
                    }
                }
                for request in scan.into_iter().chain(file) {
                    if results.send(work.run(request)).is_err() {
                        return;
                    }
                }
            }
        });
        Loader(LoaderKind::Threaded(tx))
    }

    /// Executes requests immediately on the calling thread; used by tests.
    pub fn inline(repo: &Repo, spec: &ScopeSpec, context: u32) -> Loader {
        Loader(LoaderKind::Inline(
            Box::new(Work::new(repo, spec, context)),
            VecDeque::new(),
        ))
    }

    pub(super) fn request(&mut self, request: Request) {
        match &mut self.0 {
            LoaderKind::Threaded(tx) => {
                let _ = tx.send(request);
            }
            LoaderKind::Inline(work, queue) => {
                let msg = work.run(request);
                queue.push_back(msg);
            }
        }
    }

    pub(super) fn take(&mut self) -> Option<Msg> {
        match &mut self.0 {
            LoaderKind::Threaded(_) => None,
            LoaderKind::Inline(_, queue) => queue.pop_front(),
        }
    }
}

impl Work {
    fn new(repo: &Repo, spec: &ScopeSpec, context: u32) -> Work {
        Work {
            repo: repo.clone(),
            spec: spec.clone(),
            context,
            cache: HighlightCache::default(),
        }
    }
}
