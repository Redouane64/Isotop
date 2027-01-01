// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Shows where the time of the last frames went. `docs/performance-view.md` describes it.

use crate::Client;
use crate::network::NetworkView;
use crate::panel::{
    COLORS, GRAPH_HEIGHT, LABELS, PADDING, PALE, Panel, ROW, WHITE, fitting, level,
};
use crate::views::{REFRESH, Shows};
use glam::vec2;
use measurements::{Frame, Recorder, Report, Unit, WAITING};
use project::Play;
use std::io;
use std::path::PathBuf;
use std::time::Duration;
use ui::{Color, Rect, Ui};

/// Stores a report, as JSON, and says where.
pub type SaveReport = Box<dyn Fn(&str) -> io::Result<PathBuf>>;

/// How many frames the graph shows, and the numbers are about.
const FRAMES: usize = 120;
/// The time of a frame when there are 60 in a second.
const TARGET: Duration = Duration::from_micros(16_667);
const OTHER_COLOR: Color = [165, 165, 170, 255];
const WAITING_COLOR: Color = [62, 64, 70, 255];
const BAR: f32 = 3.0;

#[derive(Default)]
pub struct PerformanceView {
    refreshed: Duration,
    report: Option<Report>,
    /// Which modules have the [`COLORS`]. Each keeps its own while it is among the largest.
    colored: [Option<&'static str>; COLORS.len()],
}

impl PerformanceView {
    /// Draws below `top`, on the left. What this takes shows up in it as well.
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        screen: Rect,
        top: f32,
        now: Duration,
        recorder: &Recorder,
    ) {
        let _time = measurements::time("performance view");
        if self.report.is_none() || now.saturating_sub(self.refreshed) >= REFRESH {
            self.refreshed = now;
            self.report = recorder.report_last(FRAMES);
            let times = self.report.iter().flat_map(|report| &report.times);
            let names: Vec<_> = times.map(|time| time.name).collect();
            self.choose_colors(&names);
        }
        let Some(report) = &self.report else {
            return;
        };

        let room = screen.max.y - 8.0 - top - GRAPH_HEIGHT - 3.0 * PADDING;
        // One is for the heading, and one keeps the two lists apart.
        let rows = ((room / ROW) as usize).saturating_sub(2);
        let (counts, more_counts) = fitting(&report.counts, rows / 3);
        let counts_rows = counts.len() + usize::from(more_counts > 0);
        let (times, more_times) = fitting(&report.times, rows.saturating_sub(counts_rows));
        let rows = 2 + times.len() + usize::from(more_times > 0) + counts_rows;
        let height = GRAPH_HEIGHT + rows as f32 * ROW + 3.0 * PADDING;

        let mut panel = Panel::new(ui, screen, top, height);
        let graph = panel.area.cut_top(GRAPH_HEIGHT);
        self.graph(panel.ui, graph, recorder);
        panel.area.cut_top(PADDING);
        panel.row(None, "Milliseconds", ["average", "slowest"], PALE);
        for time in times {
            let [average, slowest] =
                [time.time.average, time.time.slowest].map(|time| format!("{time:.2}"));
            let color = color_of(self.part(time.name));
            panel.row(Some(color), time.name, [&average, &slowest], WHITE);
        }
        panel.more(more_times);
        panel.row(None, "", [""; 2], PALE);
        for count in counts {
            let value = amount(count.unit, count.last);
            panel.row(None, count.name, ["", &value], WHITE);
        }
        panel.more(more_counts);
    }

    /// `names` has the module that takes the most time first.
    fn choose_colors(&mut self, names: &[&'static str]) {
        let names = names.iter().copied().filter(|name| *name != WAITING);
        let largest: Vec<_> = names.take(COLORS.len()).collect();
        for place in &mut self.colored {
            place.take_if(|name| !largest.contains(name));
        }
        for name in largest {
            if !self.colored.contains(&Some(name))
                && let Some(free) = self.colored.iter_mut().find(|place| place.is_none())
            {
                *free = Some(name);
            }
        }
    }

    /// Which part of a bar belongs to a module, from the bottom up: one for each color, the
    /// others, and waiting.
    fn part(&self, name: &str) -> usize {
        match self.colored.iter().position(|known| *known == Some(name)) {
            Some(part) => part,
            None if name == WAITING => COLORS.len() + 1,
            None => COLORS.len(),
        }
    }

    fn bar(&self, frame: &Frame) -> [Duration; COLORS.len() + 2] {
        let mut bar = [Duration::ZERO; COLORS.len() + 2];
        for (name, time) in &frame.times {
            bar[self.part(name)] += *time;
        }
        bar
    }

    fn graph(&self, ui: &mut Ui, area: Rect, recorder: &Recorder) {
        let mut bars = area;
        bars.min.x += LABELS;
        let shown = FRAMES.min((bars.size().x / BAR) as usize);
        let frames = || recorder.frames().iter().rev().take(shown);
        let whole = height_for(frames().map(|frame| frame.took).max());
        let y = |time: Duration| bars.max.y - time.div_duration_f32(whole) * bars.size().y;
        for (i, frame) in frames().enumerate() {
            let right = bars.max.x - BAR * i as f32;
            let mut below = Duration::ZERO;
            for (part, time) in self.bar(frame).into_iter().enumerate() {
                let above = below + time;
                let part_area = Rect {
                    min: vec2(right - BAR, y(above)),
                    max: vec2(right, y(below)),
                };
                ui.fill(part_area, color_of(part));
                below = above;
            }
        }
        for time in [TARGET, whole] {
            // On one line, however slow the frames are.
            let digits = usize::from(time == TARGET);
            let label = format!("{:.digits$} ms", time.as_secs_f64() * 1000.0);
            level(ui, area, y(time), &label, time == TARGET);
        }
    }
}

fn color_of(part: usize) -> Color {
    match part.checked_sub(COLORS.len()) {
        None => COLORS[part],
        Some(0) => OTHER_COLOR,
        Some(_) => WAITING_COLOR,
    }
}

/// How long a frame as high as the graph takes. It changes in large steps, so that bars can
/// be compared.
fn height_for(slowest: Option<Duration>) -> Duration {
    let mut whole = 2 * TARGET;
    while slowest.is_some_and(|slowest| slowest > whole) {
        whole *= 2;
    }
    whole
}

fn amount(unit: Unit, value: u64) -> String {
    match unit {
        Unit::Bytes => format!("{:.1} MB", value as f64 / f64::from(1 << 20)),
        Unit::Number => {
            let digits = value.to_string();
            let mut text = String::new();
            for (i, digit) in digits.chars().enumerate() {
                if i > 0 && (digits.len() - i).is_multiple_of(3) {
                    text.push(',');
                }
                text.push(digit);
            }
            text
        }
    }
}

impl Client {
    /// For F3. A game can keep players from opening the view with it, but not from closing it.
    pub(crate) fn step_debug_view(&mut self) {
        let play = self.game.as_ref().map(|game| &game.play);
        let is_allowed = play.and_then(|play: &Play| play.debug_view) != Some(false);
        self.show(match self.debug_view.shows {
            Shows::Nothing if is_allowed => Shows::Numbers,
            Shows::Numbers if is_allowed => Shows::Performance,
            Shows::Performance if is_allowed => Shows::Network,
            _ => Shows::Nothing,
        });
    }

    /// For the request `show performance`.
    pub(crate) fn toggle_performance(&mut self) {
        self.show(match self.debug_view.shows {
            Shows::Performance => Shows::Nothing,
            _ => Shows::Performance,
        });
    }

    /// For the request `show network`. Without a game there is no connection to show.
    pub(crate) fn toggle_network(&mut self) {
        match self.debug_view.shows {
            Shows::Network => self.show(Shows::Nothing),
            _ if self.game.is_some() => self.show(Shows::Network),
            _ => {}
        }
    }

    fn show(&mut self, shows: Shows) {
        self.save_measurements();
        let before = std::mem::replace(&mut self.debug_view.shows, shows);
        self.debug_view.network = NetworkView::default();
        if [before, shows].contains(&Shows::Performance) {
            self.debug_view.performance = PerformanceView::default();
            self.measure(shows == Shows::Performance);
        }
    }

    /// Stores what the open view has measured, and starts anew.
    pub(crate) fn save_measurements(&mut self) {
        if self.debug_view.shows != Shows::Performance {
            return;
        }
        self.recorder.pause();
        let report = self.recorder.report();
        self.recorder.clear();
        let (Some(save), Some(report)) = (&self.save_report, report) else {
            return;
        };
        let text = serde_json::to_string_pretty(&report).map_err(io::Error::from);
        match text.and_then(|text| save(&text)) {
            Ok(path) => tracing::info!(path = %path.display(), "performance report saved"),
            Err(error) => tracing::warn!(%error, "the performance report was not saved"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [&str; 8] = ["a", "b", "c", "d", "e", "f", "g", "h"];

    #[test]
    fn a_bar_has_a_part_for_each_large_module_and_one_for_the_others() {
        let mut view = PerformanceView::default();
        view.choose_colors(&[&[WAITING], &NAMES[..]].concat());
        let ms = Duration::from_millis;
        let mut times: Vec<_> = NAMES.iter().copied().zip((1..).map(ms)).collect();
        times.push((WAITING, ms(50)));
        times.push(("new", ms(20)));
        let frame = Frame {
            times,
            ..Default::default()
        };
        let expected = [1, 2, 3, 4, 5, 6, 7 + 8 + 20, 50];
        assert_eq!(view.bar(&frame), expected.map(ms));
    }

    #[test]
    fn a_module_keeps_its_color_while_it_is_among_the_largest() {
        let mut view = PerformanceView::default();
        view.choose_colors(&NAMES);
        view.choose_colors(&["h", "f", "e", "d", "c", "a", "b"]);
        let parts = NAMES.map(|name| view.part(name));
        // `h` takes the place of `b`.
        assert_eq!(parts, [0, 6, 2, 3, 4, 5, 6, 1]);
    }

    #[test]
    fn the_graph_is_as_high_as_its_slowest_frame() {
        assert_eq!(height_for(None), 2 * TARGET);
        assert_eq!(height_for(Some(2 * TARGET)), 2 * TARGET);
        assert_eq!(height_for(Some(5 * TARGET)), 8 * TARGET);
    }

    #[test]
    fn numbers_are_easy_to_read() {
        let number = |value| amount(Unit::Number, value);
        assert_eq!(number(0), "0");
        assert_eq!(number(999), "999");
        assert_eq!(number(1_000), "1,000");
        assert_eq!(number(12_345_678), "12,345,678");
        assert_eq!(amount(Unit::Bytes, 3 << 19), "1.5 MB");
    }
}
