// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where the panels are around the map, and how people move them.
//!
//! Tabs hold only panels, never a divided part. The map has a place of its own,
//! which can't be closed, moved or shared.

use egui_tiles::{
    Behavior, Container, EditAction, Linear, LinearDir, SimplificationOptions, Tabs, Tile, TileId,
    Tiles, Tree, UiResponse,
};
use project::{SizedPart, WindowLayout, WindowPart};
use ui_egui::egui::{self, Painter, Pos2, Rect, Response, Ui, Visuals, WidgetText};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pane {
    Map,
    Maps,
    Entities,
    Properties,
    /// A panel of a module, by its number.
    Added(usize),
}

/// How much of the window the panels at a side get at first.
const SIDE: f64 = 0.18;
/// The same for Properties, which has a column of its own.
const PROPERTIES: f64 = 0.2;
/// How far the size of a part may be from that in the old default, which is rounded.
const SAME: f64 = 0.001;
/// What is dropped this close to an edge gets the whole side of the window.
const EDGE: f32 = 12.0;
const TAB_BAR: f32 = 24.0;

const RULES: SimplificationOptions = SimplificationOptions {
    all_panes_must_have_tabs: true,
    flatten_tabs_in_tabs: true,
    prune_empty_tabs: true,
    prune_empty_containers: true,
    prune_single_child_tabs: true,
    prune_single_child_containers: true,
    join_nested_linear_containers: true,
};

pub struct Docking {
    tree: Tree<Pane>,
    /// All that there are, also closed ones. No name is there twice.
    panels: Vec<(String, Pane)>,
    pub has_2d_views: bool,
}

/// Where a dragged panel goes.
struct Target {
    onto: TileId,
    /// The side of `onto`, and how much of it. If there is none, into its tabs.
    side: Option<(Side, f32)>,
    /// On the screen.
    place: Rect,
}

#[derive(Clone, Copy)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Docking {
    /// `added` are the names of the panels of modules.
    pub fn new<'a>(kept: Option<&WindowLayout>, added: impl Iterator<Item = &'a str>) -> Self {
        let own = [
            ("Maps", Pane::Maps),
            ("Entities", Pane::Entities),
            ("Properties", Pane::Properties),
        ];
        let mut panels = own.map(|(name, pane)| (name.into(), pane)).to_vec();
        for (i, name) in added.enumerate() {
            let mut name = name.to_owned();
            while panels.iter().any(|(other, _)| *other == name) {
                name += " 2";
            }
            panels.push((name, Pane::Added(i)));
        }
        let mut layout = default_layout(&panels);
        if let Some(kept) = kept {
            let window = match is_old_default(&kept.window) {
                true => layout.window,
                false => kept.window.clone(),
            };
            layout = WindowLayout {
                window,
                ..kept.clone()
            };
        }
        Self {
            tree: tree(&layout, &panels),
            panels,
            has_2d_views: layout.has_2d_views,
        }
    }

    /// One line for each panel, which opens or closes it.
    pub fn panels(&mut self, ui: &mut Ui) {
        for (name, pane) in &self.panels {
            let Some(id) = self.tree.tiles.find_pane(pane) else {
                continue;
            };
            let mut is_open = self.tree.is_visible(id);
            let line = ui.checkbox(&mut is_open, name);
            if line.on_hover_text("Opens or closes this panel").changed() {
                self.tree.set_visible(id, is_open);
                self.tree.make_active(|tile, _| is_open && tile == id);
                ui.close();
            }
        }
    }

    pub fn reset(&mut self) {
        self.tree = tree(&default_layout(&self.panels), &self.panels);
    }

    /// Fills the rest of the window. `draw` draws what is inside of a pane.
    pub fn show(&mut self, ui: &mut Ui, draw: &mut dyn FnMut(&mut Ui, Pane)) {
        let pointer = ui.input(|input| input.pointer.interact_pos());
        let dragged = self.tree.dragged_id(ui).zip(pointer);
        let dragged = dragged.map(|(id, at)| (id, self.target(id, at), self.tree.clone()));
        let map = self.tree.tiles.find_pane(&Pane::Map);
        let mut look = Look {
            panels: &self.panels,
            draw,
            map_tabs: map.and_then(|map| self.tree.tiles.parent_of(map)),
            is_dropped: false,
            closed: None,
        };
        self.tree.ui(&mut look, ui);
        // Only hides it, so that it opens again at the same place.
        if let Some(closed) = look.closed {
            self.tree.set_visible(closed, false);
        }
        let Some((dragged, target, before)) = dragged else {
            return;
        };
        if look.is_dropped {
            // `egui_tiles` would also put panels in front of the map, or a whole
            // side of the window into one tab.
            self.tree = before;
            if let Some(target) = target {
                self.put(dragged, &target);
            }
        } else if let Some(Target { place, .. }) = target {
            let visuals = ui.visuals().selection;
            let fill = visuals.stroke.color.gamma_multiply(0.3);
            let inside = egui::StrokeKind::Inside;
            ui.painter().rect(place, 1.0, fill, visuals.stroke, inside);
        }
    }

    /// Where a panel, or a group of tabs, goes if it is dropped here.
    fn target(&self, dragged: TileId, at: Pos2) -> Option<Target> {
        let tiles = &self.tree.tiles;
        let mut groups = tiles.iter().filter_map(|(id, tile)| match tile {
            Tile::Container(Container::Tabs(tabs)) => Some((*id, tabs, tiles.rect(*id)?)),
            _ => None,
        });
        let (mut onto, tabs, mut all) = groups.find(|(_, _, rect)| rect.contains(at))?;
        let mut children = tabs.children.iter().filter_map(|id| tiles.get_pane(id));
        let is_map = children.any(|pane| *pane == Pane::Map);
        let is_in_bar = !is_map && at.y < all.top() + TAB_BAR;
        let root = self.tree.root()?;
        let window = tiles.rect(root)?;
        let mut share = if is_map { SIDE as f32 } else { 0.5 };
        if !is_in_bar && !window.shrink(EDGE).contains(at) {
            (onto, all, share) = (root, window, SIDE as f32);
        }
        let from = (at - all.min) / all.size();
        let sides = [
            (from.x, Side::Left),
            (1.0 - from.x, Side::Right),
            (from.y, Side::Top),
            (1.0 - from.y, Side::Bottom),
        ];
        let (distance, side) = sides.into_iter().min_by(|a, b| a.0.total_cmp(&b.0))?;
        let is_middle = is_in_bar || (onto != root && !is_map && distance > 0.25);
        let is_alone = |id: &TileId| *id == dragged || !tiles.is_visible(*id);
        if onto == dragged || (onto != root && tabs.children.iter().all(is_alone)) {
            return None;
        }
        let size = all.size() * share;
        let place = match side {
            _ if is_middle => all,
            Side::Left => all.with_max_x(all.left() + size.x),
            Side::Right => all.with_min_x(all.right() - size.x),
            Side::Top => all.with_max_y(all.top() + size.y),
            Side::Bottom => all.with_min_y(all.bottom() - size.y),
        };
        Some(Target {
            onto,
            side: (!is_middle).then_some((side, share)),
            place,
        })
    }

    fn put(&mut self, dragged: TileId, target: &Target) {
        let onto = target.onto;
        let mut index = usize::MAX;
        if let Some((side, share)) = target.side {
            let dir = match side {
                Side::Left | Side::Right => LinearDir::Horizontal,
                Side::Top | Side::Bottom => LinearDir::Vertical,
            };
            if matches!(side, Side::Left | Side::Top) {
                index = 0;
            }
            let Some(old) = self.tree.tiles.remove(onto) else {
                return;
            };
            // The divided part takes its number, so whatever holds it can stay.
            let old = self.tree.tiles.insert_new(old);
            let mut both = Linear::new(dir, vec![old]);
            both.shares.set_share(old, 1.0 - share);
            both.shares.set_share(dragged, share);
            let both = Tile::Container(both.into());
            self.tree.tiles.insert(onto, both);
        }
        let tree = &mut self.tree;
        tree.move_tile_to_container(dragged, onto, index, false);
        tree.simplify(&RULES);
    }

    /// Without what is kept of the marks.
    pub fn layout(&self) -> Option<WindowLayout> {
        let closed = self.panels.iter().filter(|(_, pane)| {
            let id = self.tree.tiles.find_pane(pane);
            id.is_some_and(|id| !self.tree.is_visible(id))
        });
        Some(WindowLayout {
            closed: closed.map(|(name, _)| name.clone()).collect(),
            has_2d_views: self.has_2d_views,
            hides_marks: false,
            hidden_marks: Vec::new(),
            open_files: Vec::new(),
            window: self.part(self.tree.root()?)?,
        })
    }

    fn part(&self, id: TileId) -> Option<WindowPart> {
        let tiles = &self.tree.tiles;
        match tiles.get_container(id)? {
            Container::Tabs(tabs) => {
                let panes = tabs.children.iter().filter_map(|id| tiles.get_pane(id));
                // The map has no name.
                let names: Option<Vec<_>> = panes.map(|pane| name_of(&self.panels, pane)).collect();
                let Some(names) = names else {
                    return Some(WindowPart::Map);
                };
                let open = tabs.active.and_then(|id| tiles.get_pane(&id));
                let open = open.and_then(|pane| name_of(&self.panels, pane));
                Some(WindowPart::Tabs {
                    open: open.unwrap_or_default().into(),
                    panels: names.into_iter().map(String::from).collect(),
                })
            }
            Container::Linear(parts) => {
                let sum: f32 = parts.children.iter().map(|id| parts.shares[*id]).sum();
                let sized = |id: &TileId| {
                    let size = f64::from(parts.shares[*id] / sum);
                    Some(SizedPart {
                        size: ((size * 1e4).round() / 1e4).clamp(1e-4, 1.0),
                        part: self.part(*id)?,
                    })
                };
                let sized = parts.children.iter().filter_map(sized).collect();
                Some(match parts.dir {
                    LinearDir::Horizontal => WindowPart::Row(sized),
                    LinearDir::Vertical => WindowPart::Column(sized),
                })
            }
            // Nothing here makes one.
            Container::Grid(_) => None,
        }
    }
}

fn name_of<'a>(panels: &'a [(String, Pane)], pane: &Pane) -> Option<&'a str> {
    let mut panels = panels.iter();
    let (name, _) = panels.find(|(_, other)| other == pane)?;
    Some(name)
}

/// The panels of modules are closed at first. They are tabs beside Entities, so that
/// opening one takes no room from the map and doesn't hide Properties.
fn default_layout(panels: &[(String, Pane)]) -> WindowLayout {
    let tabs = |names: Vec<String>| WindowPart::Tabs {
        open: names[0].clone(),
        panels: names,
    };
    let added = panels.iter().filter(|(_, p)| matches!(p, Pane::Added(_)));
    let added: Vec<_> = added.map(|(name, _)| name.clone()).collect();
    let sized = |size, part| SizedPart { size, part };
    let entities = [vec!["Entities".into()], added.clone()].concat();
    let lists = WindowPart::Column(vec![
        sized(0.2, tabs(vec!["Maps".into()])),
        sized(0.8, tabs(entities)),
    ]);
    WindowLayout {
        closed: added,
        has_2d_views: false,
        hides_marks: false,
        hidden_marks: Vec::new(),
        open_files: Vec::new(),
        window: WindowPart::Row(vec![
            sized(SIDE, lists),
            sized(1.0 - SIDE - PROPERTIES, WindowPart::Map),
            sized(PROPERTIES, tabs(vec!["Properties".into()])),
        ]),
    }
}

/// Whether nobody moved a panel since Properties was below Entities by default. The
/// panels of modules then have one place at the right, or one more for each time that an
/// update brought new ones. Which panels are open does not matter.
fn is_old_default(window: &WindowPart) -> bool {
    let is_near = |size: f64, wanted: f64| (size - wanted).abs() < SAME;
    let WindowPart::Row(parts) = window else {
        return false;
    };
    let [lists, map, added @ ..] = &parts[..] else {
        return false;
    };
    let WindowPart::Column(lists_of) = &lists.part else {
        return false;
    };
    let own = [("Maps", 0.15), ("Entities", 0.35), ("Properties", 0.5)];
    let is_own = |(part, (name, size)): (&SizedPart, (&str, f64))| {
        let is_it = matches!(&part.part, WindowPart::Tabs { panels, .. } if *panels == [name]);
        is_it && is_near(part.size, size)
    };
    if lists_of.len() != own.len() || !lists_of.iter().zip(own).all(is_own) {
        return false;
    }
    // Each place at the right took its share from everything before it.
    let mut all = lists.size + map.size;
    let mut is_same = map.part == WindowPart::Map && is_near(lists.size / all, SIDE);
    for SizedPart { size, part } in added {
        all += size;
        let is_tabs = matches!(part, WindowPart::Tabs { .. });
        is_same &= is_tabs && is_near(size / all, SIDE);
    }
    is_same
}

/// Leaves out panels that no longer exist. Those that the layout does not know
/// get a place on the right, where the ones of modules are closed.
fn tree(layout: &WindowLayout, panels: &[(String, Pane)]) -> Tree<Pane> {
    let mut tiles = Tiles::default();
    let mut root = insert(&mut tiles, &layout.window, panels);
    for (name, pane) in panels {
        if let Some(id) = tiles.find_pane(pane) {
            tiles.set_visible(id, !layout.closed.contains(name));
        }
    }
    let mut missing = Vec::new();
    for (_, pane) in panels {
        if tiles.find_pane(pane).is_none() {
            let id = tiles.insert_pane(*pane);
            tiles.set_visible(id, !matches!(pane, Pane::Added(_)));
            missing.push(id);
        }
    }
    if !missing.is_empty() {
        let side = tiles.insert_tab_tile(missing);
        let shares = 1.0 - SIDE as f32;
        let both = Linear::new_binary(LinearDir::Horizontal, [root, side], shares);
        root = tiles.insert_container(both);
    }
    let mut tree = Tree::new(egui::Id::unique("docking"), root, tiles);
    tree.simplify(&RULES);
    tree
}

fn insert(tiles: &mut Tiles<Pane>, part: &WindowPart, panels: &[(String, Pane)]) -> TileId {
    let (dir, parts) = match part {
        WindowPart::Map => return tiles.insert_pane(Pane::Map),
        WindowPart::Tabs {
            open,
            panels: names,
        } => {
            let mut tabs = Tabs::default();
            for name in names {
                if let Some((_, pane)) = panels.iter().find(|(other, _)| other == name) {
                    let id = tiles.insert_pane(*pane);
                    tabs.add_child(id);
                    if name == open {
                        tabs.set_active(id);
                    }
                }
            }
            return tiles.insert_container(tabs);
        }
        WindowPart::Row(parts) => (LinearDir::Horizontal, parts),
        WindowPart::Column(parts) => (LinearDir::Vertical, parts),
    };
    let mut both = Linear::new(dir, Vec::new());
    for SizedPart { size, part } in parts {
        let id = insert(tiles, part, panels);
        both.add_child(id);
        both.shares.set_share(id, *size as f32);
    }
    tiles.insert_container(both)
}

struct Look<'a> {
    panels: &'a [(String, Pane)],
    draw: &'a mut dyn FnMut(&mut Ui, Pane),
    map_tabs: Option<TileId>,
    is_dropped: bool,
    closed: Option<TileId>,
}

impl Behavior<Pane> for Look<'_> {
    fn pane_ui(&mut self, ui: &mut Ui, _: TileId, pane: &mut Pane) -> UiResponse {
        let all = ui.max_rect();
        if *pane == Pane::Map {
            (self.draw)(ui, *pane);
        } else {
            // The 3D view is behind it.
            ui.painter().rect_filled(all, 0.0, ui.visuals().panel_fill);
            let inside = egui::UiBuilder::new().max_rect(all.shrink(6.0));
            ui.scope_builder(inside, |ui| {
                ui.shrink_clip_rect(all);
                (self.draw)(ui, *pane);
            });
        }
        UiResponse::None
    }

    fn tab_title_for_pane(&mut self, pane: &Pane) -> WidgetText {
        name_of(self.panels, pane).unwrap_or_default().into()
    }

    fn on_tab_button(&mut self, _: &mut Tiles<Pane>, _: TileId, tab: Response) -> Response {
        tab.on_hover_text(
            "Drag it to move the panel. The cross closes it, and View opens it again.",
        )
    }

    fn is_tab_closable(&self, _: &Tiles<Pane>, _: TileId) -> bool {
        true
    }

    /// Not at once, because the frame still needs its place.
    fn on_tab_close(&mut self, _: &mut Tiles<Pane>, tile: TileId) -> bool {
        self.closed = Some(tile);
        false
    }

    fn is_tab_bar_visible(&self, tabs: TileId, _: &Tabs) -> bool {
        Some(tabs) != self.map_tabs
    }

    fn simplification_options(&self) -> SimplificationOptions {
        RULES
    }

    fn tab_bar_height(&self, _: &egui::Style) -> f32 {
        TAB_BAR
    }

    fn gap_width(&self, _: &egui::Style) -> f32 {
        2.0
    }

    /// Another place is shown instead.
    fn paint_drag_preview(&self, _: &Visuals, _: &Painter, _: Option<Rect>, _: Rect) {}

    fn on_edit(&mut self, action: EditAction) {
        self.is_dropped |= action == EditAction::TileDropped;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use platform_api::{Event, MouseButton};
    use render_api::{Renderer, Renderers, Target};
    use std::time::Duration;
    use ui_egui::Egui;

    const SIZE: [u32; 2] = [1280, 720];

    /// A window with nothing but the panels.
    struct Screen {
        renderer: Box<dyn Renderer>,
        egui: Egui,
        docking: Docking,
        now: Duration,
    }

    impl Screen {
        fn new() -> Self {
            let mut registry = modules::assemble(&[&render_soft::SoftModule]).unwrap();
            let renderers: Renderers = registry.take().unwrap();
            let [width, height] = SIZE;
            let target = Target::Offscreen { width, height };
            let mut screen = Self {
                renderer: renderers.open(None, target).unwrap(),
                egui: Egui::default(),
                docking: Docking::new(None, ["Lamps", "Maps"].into_iter()),
                now: Duration::ZERO,
            };
            screen.frame();
            screen
        }

        fn frame(&mut self) {
            self.now += Duration::from_millis(100);
            let docking = &mut self.docking;
            let show = |ui: &mut Ui| docking.show(ui, &mut |_, _| {});
            let renderer = &mut *self.renderer;
            self.egui.show(renderer, SIZE, 1.0, self.now, show).unwrap();
        }

        fn drag(&mut self, from: [f32; 2], to: [f32; 2]) {
            let button = |pressed| Event::MouseButton {
                button: MouseButton::Left,
                pressed,
            };
            let at = |[x, y]: [f32; 2]| Event::PointerMoved { x, y };
            let middle = [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0];
            let events = [at(from), button(true), at(middle), at(to), button(false)];
            for event in events {
                self.egui.event(&event);
                self.frame();
            }
            self.frame();
        }

        /// The first tab where a panel is.
        fn tab(&self, pane: Pane) -> [f32; 2] {
            let tiles = &self.docking.tree.tiles;
            let id = tiles.find_pane(&pane).unwrap();
            let all = tiles.rect(tiles.parent_of(id).unwrap()).unwrap();
            [all.left() + 20.0, all.top() + 12.0]
        }

        fn window(&self) -> WindowPart {
            self.docking.layout().unwrap().window
        }
    }

    fn tabs(open: &str, panels: &[&str]) -> WindowPart {
        WindowPart::Tabs {
            open: open.into(),
            panels: panels.iter().map(|name| name.to_string()).collect(),
        }
    }

    /// Of a row or a column.
    fn parts(part: &WindowPart) -> Vec<&WindowPart> {
        let (WindowPart::Row(parts) | WindowPart::Column(parts)) = part else {
            panic!("{part:?} is not divided");
        };
        parts.iter().map(|part| &part.part).collect()
    }

    const MAPS: [f32; 2] = [20.0, 12.0];

    #[test]
    fn a_panel_moves_next_to_the_map_or_into_tabs() {
        let mut screen = Screen::new();
        let start = screen.window();
        let own = tabs("Maps", &["Maps"]);
        // It is alone there.
        screen.drag(MAPS, [100.0, 60.0]);
        assert_eq!(screen.window(), start);

        screen.drag(MAPS, [1000.0, 370.0]);
        let window = screen.window();
        let properties = tabs("Properties", &["Properties"]);
        let entities = tabs("Entities", &["Entities", "Lamps", "Maps 2"]);
        assert_eq!(
            parts(&window),
            [&entities, &WindowPart::Map, &own, &properties]
        );

        // Into the tabs of the one at the left, and out of them again, next to the tab
        // that stays.
        let maps = screen.tab(Pane::Maps);
        screen.drag(maps, [200.0, 12.0]);
        let window = screen.window();
        let both = tabs("Maps", &["Entities", "Lamps", "Maps 2", "Maps"]);
        assert_eq!(parts(&window), [&both, &WindowPart::Map, &properties]);
        screen.drag([100.0, 12.0], [115.0, 690.0]);
        let window = screen.window();
        assert_eq!(parts(parts(&window)[0]), [&entities, &own]);
    }

    #[test]
    fn a_side_is_resized() {
        let mut screen = Screen::new();
        screen.drag([230.5, 300.0], [430.0, 300.0]);
        let WindowPart::Row(parts) = screen.window() else {
            panic!("not a row");
        };
        assert!((parts[0].size * 1280.0 - 430.0).abs() < 3.0, "{parts:?}");
    }

    fn sized(size: f64, part: WindowPart) -> SizedPart {
        SizedPart { size, part }
    }

    /// What editors kept while Properties was below Entities, if nobody moved a panel.
    fn old_default() -> WindowLayout {
        let lists = WindowPart::Column(vec![
            sized(0.15, tabs("Maps", &["Maps"])),
            sized(0.35, tabs("Entities", &["Entities"])),
            sized(0.5, tabs("Properties", &["Properties"])),
        ]);
        WindowLayout {
            closed: vec!["Lamps".into(), "Maps 2".into()],
            has_2d_views: true,
            hides_marks: false,
            hidden_marks: Vec::new(),
            open_files: Vec::new(),
            window: WindowPart::Row(vec![
                sized(0.1476, lists),
                sized(0.6724, WindowPart::Map),
                sized(0.18, tabs("Lamps", &["Lamps", "Maps 2"])),
            ]),
        }
    }

    fn opened(kept: Option<&WindowLayout>) -> WindowLayout {
        let docking = Docking::new(kept, ["Lamps", "Maps"].into_iter());
        docking.layout().unwrap()
    }

    #[test]
    fn who_never_moved_a_panel_gets_the_new_places() {
        let new = opened(None);
        let WindowPart::Row(columns) = &new.window else {
            panic!("{new:?}");
        };
        assert_eq!(columns[2].part, tabs("Properties", &["Properties"]));

        let mut old = old_default();
        let kept = opened(Some(&old));
        assert_eq!(kept.window, new.window);
        assert_eq!(kept.closed, new.closed);
        assert!(kept.has_2d_views);

        // Someone opened a panel of a module, and closed one of the editor.
        old.closed = vec!["Maps".into(), "Maps 2".into()];
        let kept = opened(Some(&old));
        assert_eq!(kept.window, new.window);
        assert_eq!(kept.closed, old.closed);

        // Without modules, and with one that came later.
        let WindowPart::Row(parts) = &mut old.window else {
            unreachable!();
        };
        let last = parts.pop().unwrap();
        assert_eq!(opened(Some(&old)).window, new.window);
        let WindowPart::Row(parts) = &mut old.window else {
            unreachable!();
        };
        for part in parts.iter_mut() {
            part.size *= 0.82;
        }
        parts.extend([last.clone(), sized(0.18, tabs("Gone", &["Gone"]))]);
        parts[2].size *= 0.82;
        assert_eq!(opened(Some(&old)).window, new.window);
    }

    #[test]
    fn whatever_someone_moved_stays() {
        fn columns(layout: &mut WindowLayout) -> &mut Vec<SizedPart> {
            let WindowPart::Row(parts) = &mut layout.window else {
                unreachable!();
            };
            parts
        }
        fn lists(layout: &mut WindowLayout) -> &mut Vec<SizedPart> {
            let WindowPart::Column(parts) = &mut columns(layout)[0].part else {
                unreachable!();
            };
            parts
        }
        let changes: [fn(&mut WindowLayout); 6] = [
            // Ten pixels at the side of the map, and between two panels.
            |layout| {
                columns(layout)[0].size += 0.008;
                columns(layout)[1].size -= 0.008;
            },
            |layout| {
                columns(layout)[1].size += 0.008;
                columns(layout)[2].size -= 0.008;
            },
            |layout| {
                lists(layout)[1].size += 0.02;
                lists(layout)[2].size -= 0.02;
            },
            |layout| lists(layout).swap(0, 1),
            |layout| columns(layout).swap(0, 1),
            |layout| {
                lists(layout).pop();
                columns(layout)[2].part = tabs("Lamps", &["Lamps", "Maps 2", "Properties"]);
            },
        ];
        for change in changes {
            let mut layout = old_default();
            change(&mut layout);
            assert!(!is_old_default(&layout.window), "{layout:?}");
            assert_eq!(shape(&opened(Some(&layout))), shape(&layout));
        }
    }

    #[test]
    fn a_panel_of_a_module_opens_without_hiding_properties() {
        let mut screen = Screen::new();
        let map = |screen: &Screen| {
            let tiles = &screen.docking.tree.tiles;
            tiles.rect(tiles.find_pane(&Pane::Map).unwrap())
        };
        let before = map(&screen);
        let tree = &mut screen.docking.tree;
        let lamps = tree.tiles.find_pane(&Pane::Added(0)).unwrap();
        tree.set_visible(lamps, true);
        tree.make_active(|tile, _| tile == lamps);
        screen.frame();
        assert_eq!(map(&screen), before);
        let active = screen.docking.tree.active_tiles();
        let is_shown = |pane| {
            let id = screen.docking.tree.tiles.find_pane(&pane);
            active.contains(&id.unwrap())
        };
        assert!(is_shown(Pane::Added(0)) && is_shown(Pane::Properties) && is_shown(Pane::Maps));
    }

    #[test]
    fn a_layout_from_another_version_shows_every_panel_once() {
        let kept = WindowLayout {
            closed: vec!["Gone".into(), "Maps".into()],
            has_2d_views: true,
            hides_marks: false,
            hidden_marks: Vec::new(),
            open_files: Vec::new(),
            window: WindowPart::Column(vec![
                SizedPart {
                    size: 0.5,
                    part: tabs("Gone", &["Gone", "Maps"]),
                },
                SizedPart {
                    size: 0.5,
                    part: WindowPart::Row(Vec::new()),
                },
                SizedPart {
                    size: 0.5,
                    part: WindowPart::Map,
                },
            ]),
        };
        let docking = Docking::new(Some(&kept), ["Lamps"].into_iter());
        let layout = docking.layout().unwrap();
        assert_eq!(layout.closed, ["Maps", "Lamps"]);
        assert!(layout.has_2d_views);
        let [left, right] = parts(&layout.window)[..] else {
            panic!("{layout:?}");
        };
        let [WindowPart::Tabs { panels, .. }, WindowPart::Map] = parts(left)[..] else {
            panic!("{layout:?}");
        };
        assert_eq!(panels, &["Maps"]);
        let WindowPart::Tabs { panels, .. } = right else {
            panic!("{layout:?}");
        };
        assert_eq!(panels, &["Entities", "Properties", "Lamps"]);
    }

    fn collect<'a>(part: &'a WindowPart, maps: &mut usize, panels: &mut Vec<&'a str>) {
        match part {
            WindowPart::Map => *maps += 1,
            WindowPart::Tabs { panels: names, .. } => {
                assert!(!names.is_empty());
                panels.extend(names.iter().map(|name| &**name));
            }
            WindowPart::Row(_) | WindowPart::Column(_) => {
                for part in parts(part) {
                    collect(part, maps, panels);
                }
            }
        }
    }

    /// Without the sizes, which are rounded.
    fn shape(layout: &WindowLayout) -> String {
        let text = format!("{layout:?}");
        let mut parts = text.split("size: ");
        let first = parts.next().unwrap().to_string();
        parts.fold(first, |all, part| all + part.split_once(',').unwrap().1)
    }

    #[test]
    fn whatever_people_drag_nothing_gets_lost() {
        let mut screen = Screen::new();
        for id in screen.docking.tree.tiles.tile_ids().collect::<Vec<_>>() {
            screen.docking.tree.set_visible(id, true);
        }
        screen.frame();
        let mut state = 7_u32;
        let mut random = |below: f32| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / (1 << 24) as f32 * below
        };
        let mut seen = std::collections::HashSet::new();
        for _ in 0..1500 {
            // Most drags start at a tab.
            let tiles = &screen.docking.tree.tiles;
            let tabs: Vec<_> = tiles.tile_ids().filter_map(|id| tiles.rect(id)).collect();
            let tab = tabs[random(tabs.len() as f32) as usize];
            let from = [tab.left() + random(100.0), tab.top() + random(24.0)];
            screen.drag(from, [random(1280.0), random(720.0)]);

            let layout = screen.docking.layout().unwrap();
            let (mut maps, mut panels) = (0, Vec::new());
            collect(&layout.window, &mut maps, &mut panels);
            panels.sort_unstable();
            assert_eq!(maps, 1, "{layout:?}");
            let all = ["Entities", "Lamps", "Maps", "Maps 2", "Properties"];
            assert_eq!(panels, all);
            let again = Docking::new(Some(&layout), ["Lamps", "Maps"].into_iter());
            assert_eq!(shape(&again.layout().unwrap()), shape(&layout));
            seen.insert(shape(&layout));
        }
        assert!(seen.len() > 200, "only {} arrangements", seen.len());
    }
}
