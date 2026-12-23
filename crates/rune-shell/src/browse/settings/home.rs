//! Home: whether Latest leaves out watched items, and a switch per film or TV library.

use jellyfin::models::{BaseItemDto, CollectionType};
use rune::El;
use tabbyfin_core::runtime::Task;

use super::model::*;
use super::rows;
use super::{Requests, SettingsPage, with_page};
use crate::theme::Look;

/// The film and TV libraries, asked of the server once. A failure is logged and leaves the
/// section without its switches per library.
#[derive(Default)]
pub(super) struct Libraries {
    load: Option<Task<jellyfin::Result<Vec<BaseItemDto>>>>,
    items: Vec<BaseItemDto>,
}

impl Libraries {
    pub(super) fn start(requests: &Requests) -> Self {
        let client = requests.client.clone();
        Self {
            load: Some(requests.spawn(async move { Ok(client.user_views().await?.items) })),
            items: Vec::new(),
        }
    }

    pub(super) fn loading(&self) -> bool {
        self.load.is_some()
    }

    pub(super) fn poll(&mut self) -> bool {
        let Some(result) = self.load.as_mut().and_then(Task::poll) else {
            return false;
        };
        self.load = None;
        match result {
            Ok(views) => {
                self.items = views
                    .into_iter()
                    .filter(|view| {
                        matches!(
                            view.collection_type,
                            Some(CollectionType::Movies | CollectionType::TvShows)
                        )
                    })
                    .collect();
            }
            Err(err) => tracing::warn!("couldn't list the libraries for Home's settings: {err}"),
        }
        true
    }
}

impl SettingsPage {
    pub(super) fn home_rows(&self, look: Look, search: &Search, section: usize, index: &mut usize) -> Vec<El> {
        let mut out = Vec::new();
        let note = home_note_row();
        if search.shows(&note) {
            out.push(rows::note(look, &note));
        }

        let hide = hide_watched_in_latest_row();
        if search.shows(&hide) {
            let at = rows::place(section, index);
            out.push(rows::toggle(
                look,
                &hide,
                at,
                self.config.home.hide_watched_in_latest(),
                Some(true),
                |state, value| {
                    with_page(state, |page, services| {
                        if page.save(|config| config.home.hide_watched_in_latest = value) {
                            services.user_data += 1;
                        }
                    });
                },
            ));
        }

        for library in &self.libraries.items {
            let setting = latest_library_row(library);
            if !search.shows(&setting) {
                continue;
            }
            let at = rows::place(section, index);
            let shown = !self.config.home.latest_hidden.contains(&library.id);
            let id = library.id.clone();
            out.push(rows::toggle(
                look,
                &setting,
                at,
                shown,
                Some(true),
                move |state, value| {
                    let show = value.unwrap_or(true);
                    let id = id.clone();
                    with_page(state, |page, services| {
                        let saved = page.save(|config| {
                            config.home.latest_hidden.retain(|hidden| *hidden != id);
                            if !show {
                                config.home.latest_hidden.push(id.clone());
                            }
                        });
                        if saved {
                            services.user_data += 1;
                        }
                    });
                },
            ));
        }
        out
    }
}
