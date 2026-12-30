use crate::desktop::{Desk, SearchResult};
use chrono::{Datelike, Local, TimeZone};
use slint::{Model, VecModel};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};
use together::{
    domain::{Body, MAIN, name, preview, search_chats, search_team},
    runtime::Runtime,
    tr,
};

// Leave room for the match even when a long message is elided on screen.
fn excerpt(text: &str, offset: usize) -> String {
    let start = text[..offset]
        .char_indices()
        .rev()
        .nth(11)
        .map_or(0, |(i, _)| i);
    let mut snippet = preview(&text[start..], 120).replace('\t', " ");
    if start > 0 {
        snippet.insert(0, '…');
    }
    snippet
}

const PAGE: usize = 64;
// Reserve half a 60 Hz frame for input and rendering on the desktop thread.
const QUERY_BUDGET: Duration = Duration::from_millis(8);
const EDIT_DELAY: Duration = Duration::from_millis(90);

struct Hit {
    chat: usize,
    message: Option<usize>,
    time: i64,
    offset: usize,
    activity: Option<String>,
}

#[derive(Default)]
pub struct Search {
    hits: Vec<Hit>,
    rows: Rc<VecModel<SearchResult>>,
    deadline: Option<Instant>,
    last_cost: Duration,
}

impl Search {
    pub fn edit(&mut self, r: &Runtime, d: &Desk) {
        if self.last_cost >= QUERY_BUDGET && !d.get_query().trim().is_empty() {
            self.deadline = Some(Instant::now() + EDIT_DELAY);
            d.set_has_query(true);
            d.set_search_pending(true);
            d.set_search_results(Default::default());
        } else {
            self.run(r, d);
        }
    }

    pub fn poll(&mut self, r: &Runtime, d: &Desk) {
        if self
            .deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.run(r, d);
        }
    }

    pub fn run(&mut self, r: &Runtime, d: &Desk) {
        let start = Instant::now();
        self.deadline = None;
        d.set_search_pending(false);
        let query = d.get_query();
        let matches = if d.get_team_search() {
            r.chat(d.get_task() as usize)
                .map(|t| search_team(t, &query))
                .unwrap_or_default()
        } else {
            search_chats(r.chats().values(), &query)
        };
        self.hits = matches
            .into_iter()
            .map(|hit| Hit {
                chat: hit.task.id,
                message: hit.message.map(|m| m.id),
                time: hit.time,
                offset: hit.offset,
                // A running tool can replace its detail before the next results page.
                activity: hit.message.and_then(|e| match &e.body {
                    Body::Work { action, .. } => {
                        let title = action.display_title();
                        if hit.offset > title.len() {
                            Some(excerpt(&action.detail, hit.offset - title.len() - 1))
                        } else {
                            Some(excerpt(title, hit.offset))
                        }
                    }
                    _ => None,
                }),
            })
            .collect();
        self.rows = Rc::default();
        self.more(r);
        d.set_search_results(self.rows.clone().into());
        d.set_has_query(!query.trim().is_empty());
        self.last_cost = start.elapsed();
    }

    // The position may have changed while new records were arriving.
    pub fn resume(&mut self, r: &Runtime, d: &Desk, message: usize) {
        self.run(r, d);
        if let Some(index) = self.hits.iter().position(|h| h.message == Some(message)) {
            while self.rows.row_count() <= index {
                self.more(r);
            }
            d.set_search_selection(index as i32);
        }
    }

    pub fn pinned(&self, id: usize, pinned: bool) {
        for (index, hit) in self.hits.iter().take(self.rows.row_count()).enumerate() {
            if hit.chat == id
                && let Some(mut row) = self.rows.row_data(index)
            {
                row.pinned = pinned;
                self.rows.set_row_data(index, row);
            }
        }
    }

    pub fn more(&self, r: &Runtime) {
        if self.deadline.is_some() {
            return;
        }
        let from = self.rows.row_count();
        if from >= self.hits.len() {
            return;
        }
        let today = Local::now().date_naive();
        let rows = self.hits.iter().skip(from).take(PAGE).map(|hit| {
            // Chat edits and deletions close search. New engine messages only append.
            let t = &r.chats()[&hit.chat];
            let time = Local
                .timestamp_millis_opt(hit.time)
                .single()
                .map(|stamp| {
                    let date = stamp.date_naive();
                    if date == today {
                        stamp.format("%H:%M").to_string()
                    } else if Some(date) == today.pred_opt() {
                        tr!("Yesterday").to_owned()
                    } else if date.year() == today.year() {
                        stamp.format("%m-%d").to_string()
                    } else {
                        stamp.format("%Y-%m-%d").to_string()
                    }
                })
                .unwrap_or_default();
            let agents = &r.profile().agents;
            let (title, snippet) = if let Some(snippet) = &hit.activity
                && let Some(Body::Work { agent, .. }) =
                    hit.message.and_then(|id| t.entry(id)).map(|e| &e.body)
            {
                (
                    tr!("{} · Activity log", name(agents, *agent)).into(),
                    snippet.clone(),
                )
            } else if let Some(m) = hit
                .message
                .and_then(|id| t.entry(id))
                .and_then(|e| e.chat())
            {
                let title = if m.room == MAIN {
                    t.title.clone()
                } else {
                    let room = t.room(m.room).expect("validated team chat");
                    if room.group {
                        tr!("{} · Group: {}", name(agents, m.from), room.label(agents))
                    } else {
                        let other = room
                            .members
                            .iter()
                            .find(|&&id| id != m.from)
                            .copied()
                            .unwrap_or(m.from);
                        tr!(
                            "Direct · {} → {}",
                            name(agents, m.from),
                            name(agents, other)
                        )
                    }
                };
                (title.into(), excerpt(&m.text, hit.offset))
            } else {
                let last = t.last_main_message().map_or_else(
                    || tr!("No messages yet").to_owned(),
                    |(_, m)| excerpt(&m.text, 0),
                );
                (excerpt(&t.title, hit.offset).into(), last)
            };
            SearchResult {
                chat: t.id as i32,
                message: hit.message.unwrap_or(0) as i32,
                pinned: t.pinned,
                title,
                snippet: snippet.into(),
                time: time.into(),
            }
        });
        self.rows.extend(rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::{App, visual_tests::Headless};
    use slint::{ComponentHandle, platform};
    use together::{
        domain::{Agent, Task},
        store::{Profile, Store},
    };

    #[test]
    fn slow_search_coalesces_edits_and_never_opens_a_stale_match() {
        platform::set_platform(Box::new(Headless)).unwrap();
        let ui = App::new().unwrap();
        let d = ui.global::<Desk>();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let profile = Profile {
            agents: vec![Agent {
                id: 1,
                ..Default::default()
            }],
            ..Default::default()
        };
        store.profile(&profile).unwrap();
        let mut chat = Task::new(1, "test");
        chat.send_user("latest".into()).unwrap();
        store.task(&chat).unwrap();
        drop(store);
        let r = Runtime::open(dir.path()).unwrap();
        let mut search = Search::default();
        d.set_query("latest".into());
        search.edit(&r, &d);
        assert!(!d.get_search_pending());
        assert_eq!(d.get_search_results().row_count(), 1);

        // Simulate a slow previous query without relying on machine speed.
        search.last_cost = QUERY_BUDGET;
        d.set_query("old".into());
        search.edit(&r, &d);
        assert!(d.get_search_pending());
        assert_eq!(d.get_search_results().row_count(), 0);
        d.set_query("latest".into());
        search.edit(&r, &d);
        search.deadline = Some(Instant::now());
        search.poll(&r, &d);
        assert!(!d.get_search_pending());
        assert_eq!(
            d.get_search_results().row_data(0).unwrap().snippet,
            "latest"
        );

        search.last_cost = QUERY_BUDGET;
        d.set_query("unrelated".into());
        search.edit(&r, &d);
        d.set_query("".into());
        search.edit(&r, &d);
        assert!(!d.get_search_pending() && !d.get_has_query());
        assert_eq!(d.get_search_results().row_count(), 1);
    }
}
