// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lets agents into the open project while the person wants that, and tells their helpers
//! that this window is there.

use super::*;
use crate::agents::announce::{Announced, Announcement, announce};
use crate::agents::remembered::{recall, remember};
use mcp::client::Address;
use mcp::presence::Present;
use std::fmt;
use std::path::Path;

/// Agents choose their names themselves, and there must be room for the menus.
const MAX_NAME: usize = 24;

const SETUP: &str = "connect-claude-code";
const SHOW_SETUP: &str = "show-agent-setup";
const COPIED: &str = "The settings are copied. Paste them into those of your agent.";

/// What the top right of the window says.
#[derive(Clone, Default, PartialEq)]
pub(super) enum Status {
    #[default]
    Off,
    Starting,
    /// With the names of those that are there.
    On(Vec<String>),
}

impl Status {
    /// The agents, if the text says only how many there are.
    pub fn names(&self) -> Option<String> {
        match self {
            Self::On(names) if names.len() > 1 => {
                let names: Vec<_> = names.iter().map(|name| shown_name(name)).collect();
                Some(names.join(", "))
            }
            _ => None,
        }
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Off => f.write_str("Agents can't connect."),
            Self::Starting => f.write_str("Starting"),
            Self::On(names) => match &names[..] {
                [] => f.write_str("Agents can connect."),
                [name] => write!(f, "{} is connected.", shown_name(name)),
                names => write!(f, "{} agents are connected.", names.len()),
            },
        }
    }
}

fn shown_name(name: &str) -> String {
    if name == "claude-code" {
        return "Claude Code".into();
    }
    match name.char_indices().nth(MAX_NAME) {
        Some((end, _)) => format!("{}…", name[..end].trim_end()),
        None => name.into(),
    }
}

/// Lets agents connect, until it is dropped.
pub(super) struct Agents {
    goes_on: Arc<AtomicBool>,
    news: Receiver<Result<Door, Error>>,
    /// Who is there, once they can connect.
    present: Option<Present>,
    questions: Receiver<Question>,
    pub asked: Option<Asked>,
    requests: Receiver<view::Request>,
    /// An agent waits to see the next frame, or to show something there.
    pub wanted: Option<view::Request>,
    /// When one showed something last.
    pub pointed_at: Option<Duration>,
}

/// Of a server that has started.
struct Door {
    address: Address,
    present: Present,
}

impl Drop for Agents {
    fn drop(&mut self) {
        self.goes_on.store(false, Relaxed);
    }
}

impl Editor {
    /// From now on, helpers of agents find this window by what it writes in `folder`, and
    /// it remembers there which projects agents may work in.
    pub fn announce_in(&mut self, folder: PathBuf) {
        self.agents_folder = Some(folder);
        self.welcome_agents();
    }

    /// For a project that was just opened: lets agents in if the person did so before.
    pub(super) fn welcome_agents(&mut self) {
        let place = self.place_of_agents();
        let wanted = place.is_some_and(|(folder, project)| {
            project.is_ok_and(|project| recall(folder, &project) == Some(true))
        });
        self.let_agents_connect(wanted);
    }

    /// The person decided, which also counts the next time.
    pub(super) fn choose_agents(&mut self, wanted: bool) {
        self.let_agents_connect(wanted);
        let Some((folder, project)) = self.place_of_agents() else {
            return;
        };
        if let Err(error) = project.and_then(|project| remember(folder, &project, wanted)) {
            let error = format!("The editor can't remember whether agents may connect: {error}");
            self.shown.refused = Some(error);
        }
    }

    /// Where announcements are, and the open project as they name it. `None` if there is
    /// nothing to announce.
    fn place_of_agents(&self) -> Option<(&Path, io::Result<PathBuf>)> {
        let folder = self.agents_folder.as_deref()?;
        let project = self.shown.workspace.join(self.shown.project.as_ref()?);
        Some((folder, project.canonicalize()))
    }

    fn announce(&mut self, address: Option<Address>) {
        let Some((folder, project)) = self.place_of_agents() else {
            return;
        };
        let name = self.shown.project.clone().unwrap_or_default();
        let announced: io::Result<Announced> = project.and_then(|project| {
            announce(
                folder,
                &Announcement {
                    project,
                    name,
                    address,
                },
            )
        });
        match announced {
            Ok(announced) => self.announced = Some(announced),
            Err(error) => {
                // The old one is no longer true.
                self.announced = None;
                let error = format!("Agents can't find this window: {error}");
                self.shown.refused = Some(error);
            }
        }
    }

    pub(super) fn let_agents_connect(&mut self, wanted: bool) {
        self.send_agents_away();
        if wanted && let Some(project) = self.shown.project.clone() {
            match self.start_agents(project) {
                Ok(agents) => {
                    self.agents = Some(agents);
                    self.shown.agents = Status::Starting;
                }
                Err(error) => {
                    self.shown.refused = Some(format!("Agents can't connect: {error}"));
                }
            }
        }
        self.announce(None);
    }

    pub(super) fn send_agents_away(&mut self) {
        self.agents = None;
        self.shown.agents = Status::Off;
    }

    fn start_agents(&self, project: String) -> io::Result<Agents> {
        let goes_on = Arc::new(AtomicBool::new(true));
        let (sender, news) = channel();
        let (asker, questions) = channel();
        let (eyes, requests) = channel();
        let going_on = goes_on.clone();
        let session = Session {
            project,
            workspace: self.shown.workspace.clone(),
            assemble: self.assemble,
            window: Some(Eyes(eyes)),
            crashes: self.crashes(),
        };
        let work = move || {
            let on_start = |server: &mcp::Server| {
                let address = Address {
                    url: server.url(),
                    secret: server.secret().into(),
                };
                let present = server.present();
                // The person may have changed their mind.
                let _ = sender.send(Ok(Door { address, present }));
                Ok(())
            };
            let ask = |question| drop(asker.send(question));
            let goes_on = || going_on.load(Relaxed);
            if let Err(error) = serve(session, on_start, ask, goes_on) {
                let _ = sender.send(Err(error));
            }
        };
        let thread = std::thread::Builder::new().name("agents".into());
        thread.spawn(work)?;
        Ok(Agents {
            goes_on,
            news,
            present: None,
            questions,
            asked: None,
            requests,
            wanted: None,
            pointed_at: None,
        })
    }

    /// Returns whether there is something new to show.
    pub(super) fn follow_agents(&mut self) -> bool {
        let Some(agents) = &mut self.agents else {
            return false;
        };
        // The server withdraws a question when its agent goes or the time is up.
        let mut is_new = agents.asked.take_if(|asked| !asked.is_open()).is_some();
        if agents.asked.is_none()
            && let Ok(question) = agents.questions.try_recv()
        {
            agents.asked = Some(Asked::new(question));
            is_new = true;
        }
        if agents.wanted.is_none()
            && let Ok(wanted) = agents.requests.try_recv()
        {
            agents.wanted = Some(wanted);
            // The agent may just have changed the map.
            self.checked_at = None;
            is_new = true;
        }
        match agents.news.try_recv() {
            Ok(Ok(Door { address, present })) => {
                agents.present = Some(present);
                self.announce(Some(address));
                is_new = true;
            }
            Ok(Err(error)) => {
                self.let_agents_connect(false);
                self.shown.refused = Some(error.to_string());
                is_new = true;
            }
            Err(_) => {}
        }
        let present = self.agents.as_ref().and_then(|a| a.present.as_ref());
        if let Some(present) = present {
            is_new |= replace(&mut self.shown.agents, Status::On(present.names()));
        }
        is_new
    }

    /// Runs beside the window, because it waits for another program.
    pub(super) fn connect_claude_code(&mut self) {
        if self.agents.is_none() {
            self.choose_agents(true);
        }
        let command = SETUP.into();
        let input = json!({});
        self.run_asked(None, Request { command, input }, false);
    }

    pub(super) fn copy_agent_setup(&mut self, window: &mut dyn Window) {
        let call = Call {
            command: SHOW_SETUP,
            input: json!({}),
            confirmed: false,
        };
        match self.commands.run(&mut self.context, call) {
            Ok(result) => {
                window.set_clipboard(result["settings"].as_str().unwrap_or_default());
                self.shown.done = Some(COPIED);
            }
            Err(error) => self.shown.refused = Some(error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_names_one_agent_and_counts_several() {
        let on = |names: &[&str]| Status::On(names.iter().map(|name| name.to_string()).collect());
        assert_eq!(on(&[]).to_string(), "Agents can connect.");
        let one = on(&["claude-code"]);
        assert_eq!(one.to_string(), "Claude Code is connected.");
        assert_eq!(one.names(), None);
        let two = on(&["claude-code", "other"]);
        assert_eq!(two.to_string(), "2 agents are connected.");
        assert_eq!(two.names().unwrap(), "Claude Code, other");
        // Cut between letters, however many bytes they have.
        let long = on(&[&"é".repeat(500)]).to_string();
        assert_eq!(long, format!("{}… is connected.", "é".repeat(MAX_NAME)));
    }
}
