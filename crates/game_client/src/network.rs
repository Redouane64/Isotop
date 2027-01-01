// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Shows how good the connection to the server is. `docs/network-view.md` describes it.

use crate::health::{SHOWN, Second};
use crate::panel::{
    COLORS, GRAPH_HEIGHT, LABELS, PADDING, PALE, Panel, ROW, WHITE, fitting, level, style,
};
use crate::session::Session;
use crate::views::REFRESH;
use game_shared::health::{Health, kilobytes};
use glam::vec2;
use net_api::slow::Faults;
use std::time::Duration;
use ui::{Align, Color, Rect, Ui};

/// The share of lost packets from which people are told. Single ones are normal.
const LOSSY: f32 = 0.01;
/// A delay that players feel.
const SLOW: Duration = Duration::from_millis(150);
/// So many corrections in a second are no accident.
const OFTEN: f32 = 2.0;

/// What is clear without numbers. Without simulated faults, a local game has no connection
/// that could be bad, only slow frames.
const LOCAL: &str = "No connection: this game runs on this computer";
const SILENT: &str = "Nothing arrives from the server";
const UNHEARD: &str = "The server doesn't hear this player, who has to wait";

const DELAY_COLOR: Color = COLORS[0];
const LOSS_COLOR: Color = COLORS[1];
const CORRECTION_COLOR: Color = COLORS[2];
/// The height of a mark above the graph, and of its line with the space below.
const MARK: f32 = 5.0;
const MARK_LINE: f32 = 8.0;
/// A map can give its types of entities names of any length.
const MAX_NAME: usize = 40;

#[derive(Default)]
pub struct NetworkView {
    refreshed: Duration,
    shown: Option<Shown>,
}

struct Shown {
    health: Health,
    /// Oldest first.
    seconds: Vec<Second>,
    verdict: &'static str,
}

impl NetworkView {
    /// Draws below `top`, on the left. `is_local` says that the server is in this program.
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        screen: Rect,
        top: f32,
        now: Duration,
        session: &Session,
        is_local: bool,
    ) {
        let _time = measurements::time("network view");
        if self.shown.is_none() || now.saturating_sub(self.refreshed) >= REFRESH {
            self.refreshed = now;
            self.shown = session.health().map(|health| {
                let seconds: Vec<_> = session.seconds().collect();
                let is_silent = seconds.last().is_some_and(|second| second.is_silent);
                let trouble = if is_local && session.faults() == Faults::default() {
                    Some(LOCAL)
                } else if is_silent {
                    Some(SILENT)
                } else if session.was_waiting() {
                    Some(UNHEARD)
                } else {
                    None
                };
                Shown {
                    verdict: trouble.unwrap_or_else(|| verdict(&health)),
                    health,
                    seconds,
                }
            });
        }
        let Some(Shown {
            health,
            seconds,
            verdict,
        }) = &self.shown
        else {
            return;
        };

        let words = style(WHITE, Align::Start);
        let words_height = ui.measure(verdict, &words, Panel::width(screen)).y;
        let lines = health.lines();
        let fixed = words_height + GRAPH_HEIGHT + 4.0 * PADDING;
        let room = screen.max.y - 8.0 - top - fixed;
        // An empty one and the heading stand above the kinds.
        let above = lines.len() + 2;
        let rows = ((room / ROW) as usize).saturating_sub(above);
        let (kinds, more) = fitting(&health.kinds, rows);
        let rows = above + kinds.len() + usize::from(more > 0);

        let mut panel = Panel::new(ui, screen, top, fixed + rows as f32 * ROW);
        let place = panel.area.cut_top(words_height);
        panel.ui.text(place, verdict, &words);
        panel.area.cut_top(PADDING);
        let place = panel.area.cut_top(GRAPH_HEIGHT);
        graph(panel.ui, place, seconds);
        panel.area.cut_top(PADDING);
        for (i, (name, value)) in lines.iter().enumerate() {
            panel.row(color_of(i), name, ["", value], WHITE);
        }
        panel.row(None, "", [""; 2], PALE);
        panel.row(None, "Traffic to the player is for", [""; 2], PALE);
        for (kind, bytes) in kinds {
            let name = ui::untrusted(&kind.to_string(), MAX_NAME);
            panel.row(None, &name, ["", &kilobytes(*bytes)], WHITE);
        }
        panel.more(more);
    }
}

/// What the graph shows of a line of [`Health::lines`], by its position.
fn color_of(line: usize) -> Option<Color> {
    match line {
        0 => Some(DELAY_COLOR),
        1 => Some(LOSS_COLOR),
        5 => Some(CORRECTION_COLOR),
        _ => None,
    }
}

/// What the numbers say about the connection, in plain words. The worst comes first.
fn verdict(health: &Health) -> &'static str {
    let is_lossy = |lost: Option<f32>| lost.is_some_and(|lost| lost >= LOSSY);
    if is_lossy(health.lost_to_player) || is_lossy(health.lost_from_player) {
        "The connection loses packets"
    } else if health.delay.is_some_and(|delay| delay >= SLOW) {
        "The connection is slow"
    } else if health.delay.is_none() || health.lost_to_player.is_none() {
        "Not enough is known about the connection yet"
    } else if health.corrections >= OFTEN {
        "The connection is good, but the server often corrects where the player is"
    } else {
        "The connection is good. If the game stutters, look at the performance view (F3)"
    }
}

/// A bar for the delay of each second, the newest on the right, with marks above it.
fn graph(ui: &mut Ui, area: Rect, seconds: &[Second]) {
    let mut bars = area;
    bars.min.x += LABELS;
    let marks = bars.cut_top(2.0 * MARK_LINE);
    let width = bars.size().x / SHOWN as f32;
    let whole = height_for(seconds.iter().filter_map(|second| second.delay).max());
    let y = |delay: Duration| bars.max.y - delay.div_duration_f32(whole) * bars.size().y;
    for (i, second) in seconds.iter().rev().enumerate() {
        let left = bars.max.x - width * (i + 1) as f32;
        let wide = width - 1.0;
        if let Some(delay) = second.delay {
            let bar = Rect {
                min: vec2(left, y(delay)),
                max: vec2(left + wide, bars.max.y),
            };
            ui.fill(bar, DELAY_COLOR);
        }
        let marked = [
            (second.has_losses, LOSS_COLOR),
            (second.has_corrections, CORRECTION_COLOR),
        ];
        for (line, (is_marked, color)) in marked.into_iter().enumerate() {
            if is_marked {
                let at = vec2(left, marks.min.y + MARK_LINE * line as f32);
                ui.fill(Rect::new(at, vec2(wide, MARK)), color);
            }
        }
    }
    for delay in [SLOW, whole] {
        let label = format!("{} ms", delay.as_millis());
        level(ui, area, y(delay), &label, delay == SLOW);
    }
}

/// The delay that is as high as the graph. It changes in large steps, so that bars can be
/// compared.
fn height_for(slowest: Option<Duration>) -> Duration {
    let mut whole = 2 * SLOW;
    while slowest.is_some_and(|slowest| slowest > whole) {
        whole *= 2;
    }
    whole
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> Health {
        Health {
            delay: Some(Duration::from_millis(30)),
            lost_to_player: Some(0.0),
            lost_from_player: Some(0.0),
            ..Health::default()
        }
    }

    #[test]
    fn one_sentence_says_what_is_wrong() {
        let says = |health: &Health, words: &str| {
            let verdict = verdict(health);
            assert!(verdict.contains(words), "{verdict}");
        };
        says(&good(), "is good. If");
        says(&Health::default(), "Not enough");
        let slow = Health {
            delay: Some(SLOW),
            ..good()
        };
        says(&slow, "is slow");
        for (to, from) in [(LOSSY, 0.0), (0.0, LOSSY)] {
            let lossy = Health {
                lost_to_player: Some(to),
                lost_from_player: Some(from),
                ..slow.clone()
            };
            says(&lossy, "loses packets");
        }
        let corrected = Health {
            corrections: OFTEN,
            ..good()
        };
        says(&corrected, "often corrects");
    }

    #[test]
    fn the_table_names_the_colors_of_the_graph() {
        let lines = good().lines();
        let colored = (0..lines.len()).filter(|i| color_of(*i).is_some());
        let names: Vec<_> = colored.map(|i| lines[i].0).collect();
        let expected = [
            "Delay there and back",
            "Lost on the way to the player",
            "Corrections by the server",
        ];
        assert_eq!(names, expected);
    }

    #[test]
    fn the_graph_is_as_high_as_its_longest_delay() {
        assert_eq!(height_for(None), 2 * SLOW);
        assert_eq!(height_for(Some(2 * SLOW)), 2 * SLOW);
        assert_eq!(height_for(Some(5 * SLOW)), 8 * SLOW);
    }
}
