// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The menu beside Play: how many players try out the map, and on what connection.

use super::look::Look;
use crate::play_map::MAX_PLAYERS;
use serde_json::{Value, json};
use ui_egui::egui::PopupCloseBehavior;
use ui_egui::egui::Ui;
use ui_egui::egui::containers::menu::{MenuButton, MenuConfig};

/// In milliseconds, there and back.
const DELAYS: [u32; 4] = [0, 50, 100, 200];
/// In percent, each way.
const LOSSES: [u32; 3] = [0, 2, 10];

/// The choice, which stays until the editor closes.
pub struct PlayMenu {
    players: u8,
    delay: u32,
    loss: u32,
}

impl Default for PlayMenu {
    fn default() -> Self {
        Self {
            players: 1,
            delay: 0,
            loss: 0,
        }
    }
}

impl PlayMenu {
    /// For the command `play-map`.
    pub fn input(&self, project: &str, map: &str, look: &Look) -> Value {
        json!({
            "folder": project,
            "map": map,
            "start": {
                "position": look.eye.to_array(),
                "facing": look.yaw.to_degrees().rem_euclid(360.0),
                "pitch": look.pitch.to_degrees(),
            },
            "players": self.players,
            "delay": self.delay,
            "loss": self.loss,
            "until_input_ends": true,
        })
    }

    pub fn title(&self) -> String {
        let mut title = match self.players {
            1 => "1 player".into(),
            players => format!("{players} players"),
        };
        if self.delay > 0 {
            title += &format!(", {} ms", self.delay);
        }
        if self.loss > 0 {
            title += &format!(", {}% lost", self.loss);
        }
        title
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let stays = PopupCloseBehavior::CloseOnClickOutside;
        let menu = MenuButton::new(self.title()).config(MenuConfig::new().close_behavior(stays));
        let (button, _) = menu.ui(ui, |ui| {
            ui.weak("Players, each in a window");
            ui.horizontal(|ui| {
                for players in 1..=MAX_PLAYERS {
                    ui.selectable_value(&mut self.players, players, players.to_string());
                }
            });
            ui.weak("Delay, there and back");
            ui.horizontal(|ui| {
                for delay in DELAYS {
                    ui.selectable_value(&mut self.delay, delay, or_none(delay, " ms"));
                }
            });
            ui.weak("Packets lost each way");
            ui.horizontal(|ui| {
                for loss in LOSSES {
                    ui.selectable_value(&mut self.loss, loss, or_none(loss, "%"));
                }
            });
        });
        button.on_hover_text("How the game starts: with several players, or a bad connection");
    }
}

fn or_none(value: u32, unit: &str) -> String {
    match value {
        0 => "None".into(),
        _ => format!("{value}{unit}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play_map::play_map;
    use commands::{Call, Commands, Context, Error};

    /// Whatever people choose, the command understands it.
    #[test]
    fn every_choice_fits_the_command() {
        let mut commands = Commands::default();
        commands.register(play_map()).unwrap();
        let problems = |menu: PlayMenu| {
            let mut input = menu.input("game", "maps/start.map", &Look::default());
            // The only mistake, so that no game starts.
            input["map"] = 1.into();
            let call = Call {
                command: "play-map",
                input,
                confirmed: false,
            };
            match commands.run(&mut Context::default(), call) {
                Err(Error::InvalidInput { problems }) => problems,
                other => panic!("{other:?}"),
            }
        };
        for players in [1, MAX_PLAYERS] {
            for delay in DELAYS {
                for loss in LOSSES {
                    let found = problems(PlayMenu {
                        players,
                        delay,
                        loss,
                    });
                    assert_eq!(found.len(), 1, "{found:?}");
                    assert_eq!(found[0].field, "map");
                }
            }
        }
    }
}
