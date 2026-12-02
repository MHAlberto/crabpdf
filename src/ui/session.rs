//! Desktop session coordination. Reading rules live in crabpdf-application.
use super::*;
use std::sync::mpsc::{Receiver, TryRecvError};

pub(super) struct PendingTabMove {
    id: DocumentId,
    saved: StoredDocument,
    receiver: Receiver<bool>,
    deadline: Instant,
}

impl ReaderApp {
    pub(super) fn move_tab_to_window(&mut self, id: DocumentId, ctx: &egui::Context) {
        if self.pending_tab_move.is_some() {
            return;
        }
        let Some(saved) = self
            .tabs
            .iter()
            .find(|tab| tab.reader.id == id)
            .and_then(Tab::stored)
        else {
            return;
        };
        let repaint = ctx.clone();
        match platform::move_document_window(&saved, &self.app_paths, move || {
            repaint.request_repaint()
        }) {
            Ok(receiver) => {
                let timeout = Duration::from_secs(30);
                self.pending_tab_move = Some(PendingTabMove {
                    id,
                    saved,
                    receiver,
                    deadline: Instant::now() + timeout,
                });
                ctx.request_repaint_after(timeout);
            }
            Err(error) => self.notice = Some(error.to_string()),
        }
    }

    pub(super) fn poll_tab_move(&mut self, ctx: &egui::Context) {
        if self.tab_move_receipt {
            let opened = self
                .tabs
                .first()
                .is_some_and(|tab| tab.reader.state.document.is_some());
            let failed = self.worker.is_none()
                || self.tabs.first().is_none_or(|tab| {
                    tab.reader.state.opening.is_none() && !tab.reader.password_needed
                });
            if opened || failed {
                self.tab_move_receipt = false;
                platform::send_tab_move_receipt(opened);
                if !opened {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        let Some(pending) = &self.pending_tab_move else {
            return;
        };
        let response = match pending.receiver.try_recv() {
            Ok(ready) => ready,
            Err(TryRecvError::Empty) if Instant::now() < pending.deadline => return,
            Err(_) => false,
        };
        let pending = self.pending_tab_move.take().expect("checked above");
        let Some(index) = self.tabs.iter().position(|tab| tab.reader.id == pending.id) else {
            return;
        };
        if !response {
            self.notice =
                Some("La nueva ventana no confirmó la apertura. La pestaña sigue aquí.".into());
        } else if self.tabs[index].stored().as_ref() != Some(&pending.saved) {
            self.notice = Some(
                "La vista cambió durante el traslado. Las dos ventanas siguen abiertas.".into(),
            );
        } else {
            self.close_index(index);
            self.reveal_tab = true;
        }
    }

    pub fn open_path(&mut self, path: PathBuf) {
        self.open_document(path, None);
    }
    pub(super) fn open_document(&mut self, path: PathBuf, restore: Option<StoredDocument>) {
        self.open_document_inner(path, restore, false);
    }
    pub(super) fn open_document_inner(
        &mut self,
        path: PathBuf,
        restore: Option<StoredDocument>,
        duplicate: bool,
    ) {
        self.home = false;
        self.reveal_tab = true;
        let path = path.canonicalize().unwrap_or(path);
        if !duplicate && let Some(index) = self.tabs.iter().position(|tab| tab.reader.path == path)
        {
            self.active = index;
            if let Some(saved) = restore {
                self.tabs[index].go_to(saved.page, true);
            }
            return;
        }
        if self.worker.is_none() {
            return;
        }
        if self.tabs.len() >= 64 {
            self.error(ReaderError::new(
                ErrorKind::File,
                "Cierra una pestaña antes de abrir más documentos.",
            ));
            return;
        }
        self.next_id += 1;
        let id = self.next_id;
        let saved = restore.or_else(|| {
            self.preferences
                .recent
                .iter()
                .find(|entry| entry.path == path)
                .cloned()
        });
        self.tabs.push(Tab::new(id, path, saved));
        self.active = self.tabs.len() - 1;
        self.submit_active_open();
    }

    pub(super) fn restore_tabs(&mut self, session: Vec<StoredDocument>, active_view: Option<&str>) {
        if self.worker.is_none() {
            return;
        }
        for saved in session.into_iter().take(64) {
            self.next_id += 1;
            let mut tab = Tab::new(self.next_id, saved.path.clone(), Some(saved));
            tab.deferred_open = true;
            self.tabs.push(tab);
        }
        if !self.tabs.is_empty() {
            self.home = false;
            self.active = active_view
                .and_then(|view| self.tabs.iter().position(|tab| tab.view_id == view))
                .unwrap_or(self.tabs.len() - 1);
            self.open_deferred_tab();
        }
    }

    pub(super) fn open_deferred_tab(&mut self) {
        if !self.home
            && let Some(tab) = self.tabs.get_mut(self.active)
            && std::mem::take(&mut tab.deferred_open)
        {
            self.submit_active_open();
        }
    }

    fn submit_active_open(&mut self) {
        let tab = &mut self.tabs[self.active];
        if let Some(worker) = &self.worker
            && let Err(error) = worker.open(tab.reader.id, tab.reader.path.clone())
        {
            tab.reader.state.finish_open(tab.reader.id, Err(error));
        }
    }

    pub(super) fn reload_active_tab(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let Some(worker) = &self.worker else {
            return;
        };
        let id = tab.reader.id;
        let path = tab.reader.path.clone();
        let view_id = tab.view_id.clone();
        let saved = tab.stored().or_else(|| tab.reader.restore.clone());
        if let Err(error) = worker.close(id) {
            self.error(error);
            return;
        }
        self.forget_tab_cache(id);
        self.extensions.forget_document(id);
        // A fresh worker identity rejects replies still in transit from the old document.
        self.next_id += 1;
        let id = self.next_id;
        self.tabs[self.active] = Tab::new(id, path, saved);
        self.tabs[self.active].view_id = view_id;
        self.submit_active_open();
    }
    pub(super) fn close_index(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        if let Some(saved) = self.tabs[index].stored() {
            self.closed.push(saved.clone());
            if self.closed.len() > 30 {
                self.closed.remove(0);
            }
            self.preferences.remember(saved);
        }
        let tab = self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.home = true;
        }
        if let Some(worker) = &self.worker
            && let Err(error) = worker.close(tab.reader.id)
        {
            self.empty.error = Some(error);
        }
        self.forget_tab_cache(tab.reader.id);
        self.extensions.forget_document(tab.reader.id);
        if index < self.active {
            self.active -= 1;
        } else {
            self.active = self.active.min(self.tabs.len().saturating_sub(1));
        }
        self.open_deferred_tab();
        self.save_preferences();
    }

    fn forget_tab_cache(&mut self, id: DocumentId) {
        self.pages.retain(|key| key.document_id != id);
        self.content.retain(|(doc, _)| *doc != id);
        self.pending_pages.retain(|key| key.document_id != id);
        self.pending_content.retain(|(doc, _)| *doc != id);
    }
}
