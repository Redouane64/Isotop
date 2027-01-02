// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the player sees: the map, and the other players.

use crate::air::{self, Lit};
use crate::burst::Sparks;
use crate::carried_lights::HeardLight;
use crate::changing_light::ChangingLight;
use crate::flights::Shown;
use crate::hands::Hands;
use crate::item_file::ItemPlace;
use crate::loading::{Contents, Surface};
use crate::marks::{self, Marks};
use crate::moving_lights::MovingLights;
use crate::pictures::{Pictures, Room, Wish};
use crate::pieces::{Kind, Paint, Pieces};
use crate::props::ShownProps;
use crate::shapes::Shapes;
use crate::sky::Backdrop;
use crate::view::View;
use crate::water::{self, Waters};
use animations::{AnimationSet, Ground, Look};
use assets::{Assets, Live, Model, Texture};
use camera_api::Placement;
pub use game_shared::Figure;
use game_shared::protocol::ShownMark;
use glam::{Mat4, Vec2, Vec3};
use hitboxes::Player;
use map_api::{Brush, Map};
use map_build::{Air, PAGE_SIZE, Part, Quality, Reach, Rows, Settings};
use map_visibility::{Areas, Visibility};
use physics_api::{Bounds, DUCKED_HEIGHT, Pose, STANDING_HEIGHT};
use render_api::*;
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::f32::consts::FRAC_PI_2;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;
use world::Item;

pub struct Scene {
    /// With what each shows, which is in `pictures`.
    surfaces: Vec<(Surface, TextureId)>,
    pictures: Pictures,
    /// For `pictures`, `props` and `backdrop`.
    room: Room,
    parts: Vec<ShownPart>,
    /// The lightmaps.
    pages: Vec<TextureId>,
    /// What changes them. `None` if all light of the map is always there.
    changing: Option<ChangingLight>,
    /// The light on all that moves.
    air: Air,
    /// Lights that move themselves.
    moving: MovingLights,
    /// What broken pieces look like.
    shapes: Shapes,
    /// What bursts look like.
    sparks: Sparks,
    /// What every other player looks like.
    figure: Vec<Draw<'static>>,
    /// Moves `figure`, which is a simple one of boxes without a model.
    look: Look,
    /// Where `look` comes from, and which version of it that is.
    player: (Live<Player>, u64),
    /// What players have held and what has flown so far. Nothing is drawn for one without a model.
    items: HashMap<String, ShownItem>,
    /// The models that the map places.
    props: ShownProps,
    /// Clamped textures used by sprites and surface marks.
    extra_pictures: HashMap<String, ExtraPicture>,
    /// Camera-facing sprites placed in the map.
    sprites: Vec<map_api::Sprite>,
    /// Fixed map marks and capped, fading dynamic marks.
    marks: Marks,
    /// What is behind everything else.
    pub sky: Option<Sky>,
    backdrop: Option<Backdrop>,
    /// `None` once a surface has become transparent that was not when the map was
    /// opened, because everything behind it may be visible then.
    visibility: Option<Visibility>,
    /// The shapes that hide something. An eye inside one would look out through
    /// the back of it.
    solid: Vec<Brush>,
    waters: Waters,
}

struct ShownItem {
    /// Which version of it is shown.
    file: (Live<ItemLook>, u64),
    draws: Vec<Draw<'static>>,
    /// The corners of the box around it.
    bounds: [Vec3; 2],
    /// In first person.
    place: ItemPlace,
}

/// What something to hold or to throw looks like.
struct ItemLook {
    model: Option<Arc<Model>>,
    place: ItemPlace,
}

impl ItemLook {
    /// What is wrong with a file is in the log.
    fn load(item: &str, assets: &Assets) -> Self {
        let name = format!("models/{item}.glb");
        let model = animations::usable(&name, assets);
        // Nothing plays their animations here yet.
        let model = model.map(|model| match &model.skeleton {
            Some(_) => Arc::new(model.at_rest()),
            None => model,
        });
        Self {
            model,
            place: ItemPlace::load(item, assets),
        }
    }
}

struct ShownPart {
    /// Kept because a material that changes can need other meshes.
    part: Part,
    /// The smallest box around it.
    bounds: (Vec3, Vec3),
    /// What the light in the air means for it. `None` if it never moves.
    lit: Option<Lit>,
    lightmap: TextureId,
    mesh: MeshId,
}

impl ShownItem {
    fn new(renderer: &mut dyn Renderer, file: Live<ItemLook>) -> Result<Self, RenderError> {
        let mut shown = Self {
            file: (file, 0),
            draws: Vec::new(),
            bounds: [Vec3::ZERO; 2],
            place: ItemPlace::default(),
        };
        shown.refresh(renderer)?;
        Ok(shown)
    }

    fn refresh(&mut self, renderer: &mut dyn Renderer) -> Result<(), RenderError> {
        let (file, seen) = &mut self.file;
        let Some(new) = file.changed(seen) else {
            return Ok(());
        };
        let (mut draws, mut bounds) = (Vec::new(), [Vec3::ZERO; 2]);
        if let Some(model) = &new.model {
            draws = crate::model::draws(renderer, model, &STILL[..1])?;
            bounds = model.bounds().map(Vec3::from);
        }
        destroy_draws(renderer, &std::mem::replace(&mut self.draws, draws));
        self.bounds = bounds;
        self.place = new.place;
        Ok(())
    }

    /// `lights` is as for `Draw::lights`.
    fn draws<'a>(
        &self,
        place: Mat4,
        light: ModelLight,
        lights: u8,
    ) -> impl Iterator<Item = Draw<'a>> {
        let draws = crate::model::placed(&self.draws, place, light);
        draws.map(move |draw| Draw { lights, ..draw })
    }
}

/// A clamped texture loaded for a sprite or surface mark.
struct ExtraPicture {
    surface: Surface,
    texture: TextureId,
}

/// The attachment point of the player's model that holds things.
const GRIP: &str = "grip.R";
/// Different ones in one game. The server names them, but the player's project has to
/// have them.
const MAX_ITEMS: usize = 256;
/// Different clamped textures for dynamic sprites and marks in one scene.
const MAX_EXTRA_PICTURES: usize = 256;
/// As many bones as a model can have, none of which moves.
pub(crate) const STILL: &[Mat4] = &[Mat4::IDENTITY; MAX_BONES];

/// How much of a map is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Statistics {
    /// The parts that the map was split into, along its walls.
    pub areas: usize,
    /// Those that may be visible from where the camera is, in any direction.
    pub visible_areas: usize,
    /// Triangles of the map and of the models that it places, each as often as it is
    /// placed and in full detail. Without other players.
    pub triangles: usize,
    /// Those that are drawn, because they may be visible and in the picture. Models far
    /// away have fewer.
    pub drawn_triangles: usize,
}

/// A figure with everything that a renderer needs to know, from `Scene::pose`.
pub struct Posed {
    figure: Figure,
    bones: Vec<Mat4>,
    /// How much of each shape of the model shows.
    shapes: Vec<f32>,
    /// What its materials show.
    looks: Vec<assets::Look>,
    /// From `model::shaped`, once it is known that the figure is in view.
    vertices: OnceCell<Vec<Vec<ModelVertex>>>,
    light: ModelLight,
    /// Where the origin of what the figure holds is in the world.
    grip: Option<Mat4>,
}

/// The camera at someone's eyes.
pub fn camera(eye: Vec3, yaw: f32, pitch: f32) -> Camera {
    Camera {
        position: eye,
        yaw,
        pitch,
        fov_y: 1.2,
        near: 0.05,
        far: 2000.0,
    }
}

impl Scene {
    /// Takes as long as the map needs, and stops everything else meanwhile.
    pub fn load(
        renderer: &mut dyn Renderer,
        map: &Map,
        assets: &Assets,
    ) -> Result<Self, Box<dyn Error>> {
        let settings = Settings::new(Quality::Full);
        let contents = Contents::load(map, assets, settings, |_| true)?;
        Ok(Self::new(renderer, contents)?)
    }

    /// Hands everything to the renderer.
    pub fn new(renderer: &mut dyn Renderer, contents: Contents) -> Result<Self, RenderError> {
        let Contents {
            surfaces,
            extra_surfaces,
            sprites,
            marks: map_marks,
            level,
            props,
            sky,
            solid,
            shadows,
            lamps,
            volumes,
            player,
            mut room,
        } = contents;
        let wanted = surfaces.iter().map(|surface| surface.texture.get());
        let (pictures, ids) = Pictures::new(renderer, wanted)?;
        let shown: Vec<_> = surfaces.into_iter().zip(ids).collect();
        let mut air = level.air;
        let mut changing = ChangingLight::new(&level.pages, &level.layers, shadows, lamps);
        if let Some(changing) = &mut changing {
            changing.set(&mut air, &[], &[]);
        }
        let lightmaps = match &changing {
            Some(changing) => changing.lightmaps(),
            None => &level.pages,
        };
        let mut pages = Vec::new();
        for rgba in lightmaps {
            pages.push(renderer.create_texture(&TextureData {
                width: PAGE_SIZE,
                height: PAGE_SIZE,
                rgba,
                wrap: Wrap::Clamp,
                has_smaller: false,
            })?);
        }
        let mut seen = 0;
        let newest = player.changed(&mut seen).unwrap_or_else(|| player.get());
        let look = newest.look.clone();
        let figure = figure_of(renderer, &look)?;
        let waters = Waters::new(volumes, &level.parts.iter().collect::<Vec<_>>(), lightmaps);
        let mut cuts = water::MAX_CUTS;
        let reach = changing
            .as_ref()
            .map(|_| Reach::new(&level.pages, &level.layers, &air));
        let mut parts = Vec::new();
        for part in level.parts {
            let lit = part
                .mover
                .map(|_| Lit::new(&part, &lightmaps[part.page], &air, reach.as_ref()));
            let (surface, _) = &shown[part.texture];
            parts.push(ShownPart {
                mesh: create_mesh(
                    renderer,
                    &part,
                    transparency(surface.material.get().transparency),
                    &waters,
                    &mut cuts,
                )?,
                lightmap: pages[part.page],
                bounds: bounds(&part),
                lit,
                part,
            });
        }
        let mut extra_pictures = HashMap::new();
        for (name, surface) in extra_surfaces {
            let texture = create_clamped_texture(renderer, surface.texture.get())?;
            extra_pictures.insert(name, ExtraPicture { surface, texture });
        }
        let mut marks = Marks::default();
        for mark in &map_marks {
            let Some(extra) = extra_pictures.get(&mark.texture) else {
                continue;
            };
            let clipped = marks::clip_mark(
                mark.position,
                mark.normal,
                mark.size,
                mark.turn.to_radians(),
                mark.mover,
                parts
                    .iter()
                    .enumerate()
                    .map(|(i, shown)| (i, &shown.part, shown.bounds)),
            );
            let glow = extra.surface.material.get().glow;
            if let Some(placed) =
                marks::upload_clipped(renderer, clipped.pieces, extra.texture, glow, mark.mover)?
            {
                marks.add_fixed(placed);
            }
        }
        let shown_sky = sky.as_ref().map(|sky| sky.show(renderer)).transpose()?;
        tracing::info!(
            meshes = parts.len(),
            lightmaps = pages.len(),
            "map ready to draw"
        );
        Ok(Self {
            surfaces: shown,
            pictures,
            parts,
            pages,
            changing,
            props: ShownProps::new(renderer, &mut room, props)?,
            extra_pictures,
            sprites,
            marks,
            room,
            air,
            moving: MovingLights::default(),
            shapes: Shapes::new(renderer)?,
            sparks: Sparks::new(renderer)?,
            figure,
            look,
            player: (player, seen),
            items: HashMap::new(),
            sky: shown_sky,
            backdrop: sky,
            visibility: Some(level.visibility),
            solid,
            waters,
        })
    }

    /// Frees everything that the renderer keeps for it.
    pub fn destroy(self, renderer: &mut dyn Renderer) {
        self.pictures.destroy(renderer);
        let mut textures = HashSet::from([self.shapes.shard]);
        let mut meshes = self.shapes.meshes();
        self.sparks.destroy(renderer);
        textures.extend(self.pages);
        for part in &self.parts {
            meshes.push(part.mesh);
        }
        destroy_draws(renderer, &self.figure);
        for item in self.items.values() {
            destroy_draws(renderer, &item.draws);
        }
        self.props.destroy(renderer);
        self.marks.destroy(renderer);
        textures.extend(self.extra_pictures.values().map(|picture| picture.texture));
        let panorama = self.sky.and_then(|sky| sky.panorama);
        textures.extend(panorama.map(|panorama| panorama.texture));
        for mesh in meshes.into_iter().collect::<HashSet<_>>() {
            renderer.destroy_mesh(mesh);
        }
        for texture in textures {
            renderer.destroy_texture(texture);
        }
    }

    /// Shows the newest version of every material, texture and model. The light of the
    /// map stays as it was when the map was opened. What needs more memory than
    /// `loading::MAX_TEXTURE_BYTES` stays as it was, too. Afterwards, [`Self::animations`] can be new.
    pub fn refresh(
        &mut self,
        renderer: &mut dyn Renderer,
        assets: &Assets,
    ) -> Result<(), RenderError> {
        let _time = measurements::time("scene");
        let mut cuts = water::MAX_CUTS;
        let mut has_new_textures = false;
        for (index, (surface, _)) in self.surfaces.iter_mut().enumerate() {
            let old = surface.material.get().clone();
            if surface.material.refresh() {
                let new = surface.material.get();
                if new.texture != old.texture {
                    // This frame waits for a picture that nothing else uses.
                    surface.texture = content::texture(assets, new);
                    has_new_textures = true;
                }
                if new.is_see_through() && !old.is_see_through() {
                    self.visibility = None;
                }
                if new.transparency != old.transparency {
                    for shown in self.parts.iter_mut().filter(|s| s.part.texture == index) {
                        let new = create_mesh(
                            renderer,
                            &shown.part,
                            transparency(surface.material.get().transparency),
                            &self.waters,
                            &mut cuts,
                        )?;
                        renderer.destroy_mesh(std::mem::replace(&mut shown.mesh, new));
                    }
                }
            }
            has_new_textures |= surface.texture.refresh();
        }
        if has_new_textures || self.pictures.may_fit_now(&self.room) {
            let wishes = self.surfaces.iter_mut().map(|(surface, shown)| Wish {
                picture: surface.texture.get(),
                file: surface.texture.name(),
                shown,
            });
            let wishes = wishes.collect();
            self.pictures.refresh(renderer, &mut self.room, wishes)?;
        }
        if let Some(backdrop) = &mut self.backdrop
            && backdrop.refresh(assets, &mut self.room)
        {
            let new = backdrop.show(renderer)?;
            let old = self.sky.replace(new).and_then(|sky| sky.panorama);
            if let Some(old) = old {
                renderer.destroy_texture(old.texture);
            }
        }
        let (player, seen) = &mut self.player;
        if let Some(new) = player.changed(seen) {
            let figure = figure_of(renderer, &new.look)?;
            destroy_draws(renderer, &std::mem::replace(&mut self.figure, figure));
            self.look = new.look.clone();
        }
        for item in self.items.values_mut() {
            item.refresh(renderer)?;
        }
        for picture in self.extra_pictures.values_mut() {
            let old_name = picture.surface.material.get().texture.clone();
            let mut changed = false;
            if picture.surface.material.refresh() {
                let new_mat = picture.surface.material.get();
                if new_mat.texture != old_name {
                    picture.surface.texture = content::texture(assets, new_mat);
                    changed = true;
                }
            }
            changed |= picture.surface.texture.refresh();
            if changed {
                let new_tex = create_clamped_texture(renderer, picture.surface.texture.get())?;
                renderer.destroy_texture(std::mem::replace(&mut picture.texture, new_tex));
            }
        }
        self.props.refresh(renderer, &mut self.room)
    }

    /// Mixes the light as it is now, once for each frame, before `draws`. `lamps` is the share
    /// of the light that each of `Map::switched` gives, from 0 to 1, and `movers` as for
    /// `draws`. Lamps are fully on if the list ends early.
    pub fn set_light(
        &mut self,
        renderer: &mut dyn Renderer,
        lamps: &[f32],
        movers: &[Pose],
    ) -> Result<(), RenderError> {
        let Some(changing) = &mut self.changing else {
            return Ok(());
        };
        let _time = measurements::time("scene");
        let Some(changed) = changing.set(&mut self.air, lamps, movers) else {
            return Ok(());
        };
        let lightmaps = changing.lightmaps();
        for Rows { page, rows } in changed {
            let row = PAGE_SIZE as usize * 4;
            let rgba = &lightmaps[page][rows.start as usize * row..rows.end as usize * row];
            renderer.update_texture_rows(self.pages[page], rows.start, rgba)?;
        }
        // What was found out from the light before.
        for ShownPart { part, lit, .. } in &mut self.parts {
            if let Some(lit) = lit {
                let is_closed = part.mover.is_none_or(|mover| changing.is_closed(mover));
                if lit.is_old(changing, is_closed) {
                    lit.relight(part, &lightmaps[part.page], &self.air, is_closed);
                }
            }
        }
        self.props.relight();
        self.waters.relight(lightmaps);
        Ok(())
    }

    /// Chooses which of the lights that move shine in the next picture of a view, before the
    /// functions that return what to draw.
    pub fn set_moving_lights(&mut self, heard: &[HeardLight], view: &View) {
        let visible = self.visible(view.eye);
        let may_show = |bounds| self.may_show(view, visible, bounds);
        self.moving = MovingLights::new(heard, view.eye, may_show);
    }

    /// Those, for `Frame::lights`.
    pub fn moving_lights(&self) -> &[Light] {
        self.moving.list()
    }

    /// Which of them shine on something in a box.
    fn lights_on(&self, bounds: (Vec3, Vec3)) -> u8 {
        self.moving.on(bounds, None, self.visibility.as_ref())
    }

    /// Those of the players. Figures have to use the same, or the numbers of their
    /// actions mean others here.
    pub fn animations(&self) -> Arc<AnimationSet> {
        Arc::clone(&self.look.animations)
    }

    /// The parts of their model. A session has to know the same.
    pub fn body(&self) -> Arc<hitboxes::Body> {
        Arc::clone(&self.player.0.get().body)
    }

    /// What a surface of the map is made of, such as `metal`, for sounds and
    /// effects. `texture` is its position in `Map::textures`, as in
    /// `physics_api::Touched`.
    pub fn made_of(&self, texture: usize) -> Option<&str> {
        let (surface, _) = self.surfaces.get(texture)?;
        surface.material.get().surface.as_deref()
    }

    /// The areas that may be visible from a point, or `None` for everything.
    fn visible(&self, eye: Vec3) -> Option<&Areas> {
        let visible = self.visibility.as_ref()?.seen(eye)?;
        let is_free = !self.solid.iter().any(|brush| brush.contains(eye));
        is_free.then_some(visible)
    }

    /// What an eye sees everything through while it is under water.
    pub fn fog(&self, eye: Vec3) -> Option<Fog> {
        let look = |texture: usize| {
            let (surface, shown) = &self.surfaces[texture];
            (&**surface.material.get(), &**self.pictures.get(*shown))
        };
        self.waters.fog(eye, look)
    }

    /// The parts of the map that have to be drawn, and where their movers are.
    fn parts<'a>(
        &'a self,
        view: Option<&'a View>,
        movers: &'a [Pose],
    ) -> impl Iterator<Item = (&'a ShownPart, Pose)> {
        let visible = view.and_then(|view| self.visible(view.eye));
        let parts = self.parts.iter().map(|shown| {
            let pose = shown.part.mover.and_then(|mover| movers.get(mover));
            (shown, pose.copied().unwrap_or_default())
        });
        parts.filter(move |(shown, pose)| {
            let bounds = moved_bounds(*pose, shown.bounds);
            view.is_none_or(|view| match shown.part.mover {
                Some(_) => self.may_show(view, visible, bounds),
                None => {
                    visible.is_none_or(|visible| visible.overlaps(&shown.part.areas))
                        && view.shows(bounds)
                }
            })
        })
    }

    /// Whether something in a box may be in the picture. `visible` is what
    /// `visible` returns for the eye.
    fn may_show(&self, view: &View, visible: Option<&Areas>, bounds: (Vec3, Vec3)) -> bool {
        let sees = |v: &Visibility| v.sees_box(view.eye, bounds.0, bounds.1);
        view.shows(bounds) && (visible.is_none() || self.visibility.as_ref().is_none_or(sees))
    }

    /// How much of the map `draws` returns for a view.
    pub fn statistics(&self, view: &View, movers: &[Pose]) -> Statistics {
        let areas = self.visibility.as_ref().map_or(1, Visibility::areas);
        let count = |shown: &ShownPart| shown.part.indices.len() / 3;
        let parts: usize = self.parts.iter().map(count).sum();
        let drawn: usize = self.parts(Some(view), movers).map(|p| count(p.0)).sum();
        let visible = self.visible(view.eye);
        let may_show = |bounds| self.may_show(view, visible, bounds);
        Statistics {
            areas,
            visible_areas: visible.map_or(areas, Areas::count),
            triangles: parts + self.props.triangles(None, movers, |_| true),
            drawn_triangles: drawn + self.props.triangles(Some(view), movers, may_show),
        }
    }

    /// Loads the models of what the figures hold, before `draws`. Each is loaded once,
    /// and the log says what is wrong with it.
    pub fn load_items(
        &mut self,
        renderer: &mut dyn Renderer,
        assets: &Assets,
        figures: &[Figure],
    ) -> Result<(), RenderError> {
        let items = figures.iter().filter_map(|figure| figure.item.as_ref());
        self.load_models(renderer, assets, items)
    }

    /// The same for things that fly and bursts, before `flight_draws`.
    pub fn load_flights(
        &mut self,
        renderer: &mut dyn Renderer,
        assets: &Assets,
        shown: &Shown,
    ) -> Result<(), RenderError> {
        self.sparks.load(renderer, &shown.bursts)?;
        let shown = shown.projectiles.iter();
        let models = shown.map(|(projectile, _)| &projectile.model);
        self.load_models(renderer, assets, models)
    }

    /// Loads or reuses a clamped texture for a sprite or surface mark.
    fn load_extra_picture(
        &mut self,
        renderer: &mut dyn Renderer,
        assets: &Assets,
        name: &str,
    ) -> Result<Option<(TextureId, f32)>, RenderError> {
        if let Some(existing) = self.extra_pictures.get(name) {
            return Ok(Some((
                existing.texture,
                existing.surface.material.get().glow,
            )));
        }
        if self.extra_pictures.len() >= MAX_EXTRA_PICTURES {
            return Ok(None);
        }
        let material = content::material(assets, name);
        let texture = content::texture(assets, material.get());
        let bytes = texture.get().rgba.len();
        if self.room.take(bytes).is_err() {
            return Ok(None);
        }
        let id = create_clamped_texture(renderer, texture.get())?;
        let glow = material.get().glow;
        self.extra_pictures.insert(
            name.into(),
            ExtraPicture {
                surface: Surface { material, texture },
                texture: id,
            },
        );
        Ok(Some((id, glow)))
    }

    /// Resolves a dynamic mark picture: if the surface has a material surface name such as
    /// `metal` and `<picture>_<surface>` exists in `assets`, uses that; otherwise uses `<picture>`.
    fn resolve_mark_picture(
        &mut self,
        renderer: &mut dyn Renderer,
        assets: &Assets,
        picture: &str,
        surface_kind: Option<&str>,
    ) -> Result<Option<(TextureId, f32)>, RenderError> {
        if let Some(kind) = surface_kind {
            let variant = format!("{picture}_{kind}");
            if let Some(existing) = self.extra_pictures.get(&variant) {
                return Ok(Some((
                    existing.texture,
                    existing.surface.material.get().glow,
                )));
            }
            let material = content::material(assets, &variant);
            let texture = content::texture(assets, material.get());
            let surface = Surface { material, texture };
            if marks::has_picture(assets, &variant, &surface)
                && self.extra_pictures.len() < MAX_EXTRA_PICTURES
                && self.room.take(surface.texture.get().rgba.len()).is_ok()
            {
                let id = create_clamped_texture(renderer, surface.texture.get())?;
                let glow = surface.material.get().glow;
                self.extra_pictures.insert(
                    variant,
                    ExtraPicture {
                        surface,
                        texture: id,
                    },
                );
                return Ok(Some((id, glow)));
            }
        }
        self.load_extra_picture(renderer, assets, picture)
    }

    /// Places a single dynamic mark clipped onto static or mover geometry, subject to the global cap.
    pub fn place_mark(
        &mut self,
        renderer: &mut dyn Renderer,
        assets: &Assets,
        mark: &world::Mark,
        now: Duration,
    ) -> Result<(), RenderError> {
        let clipped = marks::clip_mark(
            mark.place(),
            mark.normal(),
            mark.size(),
            mark.turn(),
            mark.mover(),
            self.parts
                .iter()
                .enumerate()
                .map(|(i, shown)| (i, &shown.part, shown.bounds)),
        );
        if clipped.pieces.is_empty() {
            return Ok(());
        }
        let surface_kind = clipped
            .primary_texture
            .and_then(|texture| self.made_of(texture))
            .map(String::from);
        let Some((texture, glow)) =
            self.resolve_mark_picture(renderer, assets, mark.picture(), surface_kind.as_deref())?
        else {
            return Ok(());
        };
        if let Some(placed) =
            marks::upload_clipped(renderer, clipped.pieces, texture, glow, mark.mover())?
        {
            self.marks.add_dynamic(renderer, placed, now);
        }
        Ok(())
    }

    /// Ingests newly received network marks (deduplicating repeats) and advances oldest mark fading.
    pub fn load_marks(
        &mut self,
        renderer: &mut dyn Renderer,
        assets: &Assets,
        incoming: &[ShownMark],
        now: Duration,
    ) -> Result<(), RenderError> {
        for shown in incoming {
            if self.marks.record_key((shown.tick, shown.number)) {
                self.place_mark(renderer, assets, &shown.mark, now)?;
            }
        }
        self.marks.step(renderer, now);
        Ok(())
    }

    /// Advances fading on the oldest dynamic marks.
    pub fn step_marks(&mut self, renderer: &mut dyn Renderer, now: Duration) {
        self.marks.step(renderer, now);
    }

    /// Sets the global cap on dynamic marks, immediately evicting excess oldest marks.
    pub fn set_mark_limit(&mut self, renderer: &mut dyn Renderer, limit: usize) {
        self.marks.set_limit(renderer, limit);
    }

    /// Current global cap on dynamic marks.
    pub fn mark_limit(&self) -> usize {
        self.marks.limit()
    }

    /// Counts of `(fixed, dynamic)` marks currently in the scene.
    pub fn mark_counts(&self) -> (usize, usize) {
        (self.marks.fixed_count(), self.marks.dynamic_count())
    }

    /// Alpha of the oldest dynamic mark, if any.
    pub fn oldest_mark_alpha(&self) -> Option<f32> {
        self.marks.oldest_dynamic_alpha()
    }

    /// Loads clamped textures for camera-facing sprites placed by view scripts.
    pub fn load_view_sprites<'a>(
        &mut self,
        renderer: &mut dyn Renderer,
        assets: &Assets,
        sprites: impl IntoIterator<Item = &'a view_scripts::WorldSprite>,
    ) -> Result<(), RenderError> {
        for sprite in sprites {
            self.load_extra_picture(renderer, assets, &sprite.picture)?;
        }
        Ok(())
    }

    /// Camera-facing sprites from the map and from view scripts, ready for `Frame::sprites`.
    pub fn sprites<'a>(
        &self,
        view: Option<&View>,
        extra: impl IntoIterator<Item = &'a view_scripts::WorldSprite>,
    ) -> Vec<render_api::Sprite> {
        let visible = view.and_then(|view| self.visible(view.eye));
        let may_show = |position: Vec3, size: [f32; 2]| {
            let reach = Vec3::splat(size[0].max(size[1]) * 0.5);
            view.is_none_or(|view| {
                self.may_show(view, visible, (position - reach, position + reach))
            })
        };
        let mut out = Vec::new();
        for sprite in &self.sprites {
            if !may_show(sprite.position, [sprite.width, sprite.height]) {
                continue;
            }
            let Some(extra) = self.extra_pictures.get(&sprite.texture) else {
                continue;
            };
            let [r, g, b] = sprite.color.map(|c| f32::from(c) / 255.0);
            let blend = match sprite.blend {
                map_api::SpriteBlend::Alpha => Blend::Alpha,
                map_api::SpriteBlend::Add => Blend::Add,
                map_api::SpriteBlend::Multiply => Blend::Multiply,
            };
            out.push(render_api::Sprite {
                position: sprite.position,
                size: [sprite.width, sprite.height],
                texture: extra.texture,
                color: [r, g, b, sprite.alpha],
                brightness: sprite.brightness,
                blend,
            });
        }
        for sprite in extra {
            if !may_show(sprite.position, sprite.size) {
                continue;
            }
            let Some(picture) = self.extra_pictures.get(&sprite.picture) else {
                continue;
            };
            let blend = match sprite.blend {
                view_scripts::SpriteBlend::Alpha => Blend::Alpha,
                view_scripts::SpriteBlend::Add => Blend::Add,
                view_scripts::SpriteBlend::Multiply => Blend::Multiply,
            };
            out.push(render_api::Sprite {
                position: sprite.position,
                size: sprite.size,
                texture: picture.texture,
                color: sprite.color,
                brightness: sprite.brightness,
                blend,
            });
        }
        out
    }

    fn load_models<'a>(
        &mut self,
        renderer: &mut dyn Renderer,
        assets: &Assets,
        items: impl Iterator<Item = &'a Item>,
    ) -> Result<(), RenderError> {
        for item in items {
            if self.items.contains_key(item.name()) || self.items.len() == MAX_ITEMS {
                continue;
            }
            let _time = measurements::time("loading");
            let name = item.name().to_string();
            let file = assets.follow(&name, {
                let name = name.clone();
                move |assets| ItemLook::load(&name, assets)
            });
            self.items.insert(name, ShownItem::new(renderer, file)?);
        }
        Ok(())
    }

    /// Moves every figure as its animations say, and finds the light on it. `ground` is what
    /// is below them, as for `Figure::pose`.
    pub fn pose(&self, figures: &[Figure], ground: Option<&dyn Ground>) -> Vec<Posed> {
        let _time = measurements::time("scene");
        let pose = |figure: &Figure| {
            let (mut grip, mut shapes, mut looks) = (None, Vec::new(), Vec::new());
            Posed {
                figure: figure.clone(),
                bones: self.look.model.as_ref().map_or_else(Vec::new, |model| {
                    let Some(skeleton) = &model.skeleton else {
                        return crate::model::still(model);
                    };
                    let animations = &self.look.animations;
                    let pose = figure.pose(animations, skeleton, ground);
                    if figure.item.is_some() {
                        let place = pose.attachment(skeleton, GRIP);
                        grip = place.map(|place| figure.place() * place);
                    }
                    shapes = pose.shapes().to_vec();
                    looks = pose.looks().to_vec();
                    pose.matrices(skeleton)
                }),
                shapes,
                looks,
                vertices: OnceCell::new(),
                light: self.light_on(figure),
                grip,
            }
        };
        figures.iter().map(pose).collect()
    }

    /// Whether something in view moves by itself: a texture, water or a model. `movers`
    /// is as for `draws`.
    pub fn is_moving(&self, view: &View, movers: &[Pose]) -> bool {
        let visible = self.visible(view.eye);
        self.parts(Some(view), movers).any(|(shown, _)| {
            let (surface, _) = &self.surfaces[shown.part.texture];
            shown.part.water.is_some() || surface.material.get().scroll != [0.0; 2]
        }) || (self.props).is_moving(movers, |bounds| self.may_show(view, visible, bounds))
    }

    /// Moves the models of the map that play an animation to where they are at a time,
    /// before `draws` for the same time. Each pose is calculated only as `draws` needs it,
    /// and once for all models that share it.
    pub fn set_time(&mut self, time: Duration) {
        self.props.set_time(time);
    }

    /// How many poses `draws` has needed since [`Self::set_time`].
    pub fn model_poses(&self) -> usize {
        self.props.poses()
    }

    /// Without a view, this returns everything, whether it is hidden or not.
    /// `movers` says where they are. They are where the map puts them if the list
    /// ends early. `time` is how long textures have been scrolling, from any
    /// start. Something else has to give it to [`Self::set_time`] first, unless it is 0.
    pub fn draws<'a>(
        &'a self,
        view: Option<&View>,
        figures: &'a [Posed],
        movers: &[Pose],
        time: Duration,
    ) -> Vec<Draw<'a>> {
        let _time = measurements::time("scene");
        let mut draws = Vec::new();
        for (shown, pose) in self.parts(view, movers) {
            let (surface, albedo) = &self.surfaces[shown.part.texture];
            let look = surface.material.get();
            // The rest of whole pictures is enough, and stays exact for days.
            let offset = |speed: f32| -(time.as_secs_f64() * f64::from(speed)).fract() as f32;
            let (albedo, lightmap) = (*albedo, shown.lightmap);
            let changing = self.changing.as_ref().zip(shown.part.mover);
            let share = changing.map_or(1.0, |(changing, mover)| changing.glow(mover));
            let glow = look.glow * share;
            let lit = shown.lit.as_ref().filter(|_| pose != Pose::HOME);
            let (tint, added) = lit.map_or((Vec3::ONE, Vec3::ZERO), |lit| lit.at(pose, &self.air));
            let (uv_scale, uv_offset) = (1.0 / look.scale, look.scroll.map(offset));
            let material = match shown.part.water {
                Some(_) => Material::Water {
                    albedo,
                    lightmap,
                    glow,
                    uv_scale,
                    uv_offset,
                    wave: water::wave(time),
                },
                None => Material::Lightmapped {
                    albedo,
                    lightmap,
                    transparency: transparency(look.transparency),
                    tint,
                    glow: added + glow,
                    uv_scale,
                    uv_offset,
                },
            };
            let transform = pose.matrix();
            let areas = shown.part.mover.is_none().then_some(&shown.part.areas);
            let bounds = moved_bounds(pose, shown.bounds);
            let lights = self.moving.on(bounds, areas, self.visibility.as_ref());
            draws.push(Draw {
                mesh: shown.mesh,
                material,
                transform,
                bones: &[],
                vertices: &[],
                lights,
            });
        }
        let visible = view.and_then(|view| self.visible(view.eye));
        let may_show = |bounds| view.is_none_or(|view| self.may_show(view, visible, bounds));
        let lights_on = |bounds| self.lights_on(bounds);
        let props = (self.props).draws(view, movers, &self.air, time, may_show, lights_on);
        draws.extend(props);
        self.marks.draws(
            movers,
            |part_index, pose| {
                let shown = &self.parts[part_index];
                let (tint, added) = marks::part_lighting(shown.lit.as_ref(), pose, &self.air);
                let areas = shown.part.mover.is_none().then_some(&shown.part.areas);
                let bounds = moved_bounds(pose, shown.bounds);
                let lights = self.moving.on(bounds, areas, self.visibility.as_ref());
                (shown.lightmap, tint, added, lights)
            },
            |mover, bounds| {
                view.is_none_or(|view| match mover {
                    Some(_) => self.may_show(view, visible, bounds),
                    None => self.may_show(view, visible, bounds),
                })
            },
            &mut draws,
        );
        for posed in figures {
            let f = &posed.figure;
            // What someone holds can reach further than they do.
            let more = Vec3::splat(if posed.grip.is_some() {
                Figure::ITEM_REACH
            } else {
                0.0
            });
            let (min, max) = f.around();
            let box_around = (min - more, max + more);
            if !may_show(box_around) {
                continue;
            }
            let lights = self.lights_on(box_around);
            if let Some(model) = &self.look.model {
                let place = f.place();
                let shaped = || crate::model::shaped(model, &posed.shapes);
                let vertices = posed.vertices.get_or_init(shaped);
                let parts = self.figure.iter().zip(&model.meshes).zip(vertices);
                draws.extend(parts.map(|((part, mesh), vertices)| {
                    let mut material = part.material;
                    crate::model::show_look(&mut material, mesh, &posed.looks);
                    if let Material::Model { light, .. } = &mut material {
                        *light = posed.light;
                    }
                    Draw {
                        material,
                        transform: place,
                        bones: &posed.bones,
                        vertices,
                        lights,
                        ..*part
                    }
                }));
                let item = f.item.as_ref().and_then(|item| self.items.get(item.name()));
                if let (Some(item), Some(grip)) = (item, posed.grip) {
                    draws.extend(item.draws(grip, posed.light, lights));
                }
                continue;
            }
            let squash = if f.ducked && f.limp.is_none() {
                DUCKED_HEIGHT / STANDING_HEIGHT
            } else {
                1.0
            };
            // The front of these boxes is +X, and that of models -Y.
            let place = f.place()
                * Mat4::from_rotation_z(-FRAC_PI_2)
                * Mat4::from_scale(Vec3::new(1.0, 1.0, squash));
            draws.extend(self.figure.iter().map(|part| Draw {
                transform: place * part.transform,
                ..*part
            }));
        }
        draws
    }

    /// What a player holds, in first person, to draw together with `draws`. Nothing if
    /// the camera is not at their eyes. `figure` is the player as others see them.
    pub fn held_draws(
        &self,
        hands: &Hands,
        figure: &Figure,
        eye: Vec3,
        placement: &Placement,
        camera: &Camera,
    ) -> Vec<Draw<'static>> {
        let is_first_person = placement.position == eye && !placement.shows_player;
        let item = hands.item().filter(|_| is_first_person);
        let Some(item) = item.and_then(|item| self.items.get(item.name())) else {
            return Vec::new();
        };
        let (playing, set) = (&figure.animations, &self.look.animations);
        let place = hands.place(camera, &item.place, item.bounds, playing, set);
        let lights = self.lights_on((eye - Figure::ITEM_REACH, eye + Figure::ITEM_REACH));
        item.draws(place, self.light_on(figure), lights).collect()
    }

    fn light_on(&self, figure: &Figure) -> ModelLight {
        if let Some(limp) = &figure.limp {
            return self.light(limp.position);
        }
        let height = if figure.ducked {
            DUCKED_HEIGHT
        } else {
            STANDING_HEIGHT
        };
        self.light(figure.position + Vec3::Z * height / 2.0)
    }

    /// The light on a model whose middle is at a place.
    fn light(&self, at: Vec3) -> ModelLight {
        air::model_light(self.air.light(at))
    }

    /// Things that fly and bursts, to draw together with `draws`, which describes
    /// `view`.
    pub fn flight_draws(&self, view: Option<&View>, shown: &Shown) -> Vec<Draw<'static>> {
        let visible = view.and_then(|view| self.visible(view.eye));
        let may_show = |at: Vec3, reach: f32| {
            view.is_none_or(|view| self.may_show(view, visible, (at - reach, at + reach)))
        };
        let mut draws = Vec::new();
        for (projectile, turned) in &shown.projectiles {
            let at = projectile.position;
            if let Some(model) = self.items.get(projectile.model.name())
                && may_show(at, Figure::ITEM_REACH)
            {
                let place = Mat4::from_rotation_translation(*turned, at);
                let bounds = (at - Figure::ITEM_REACH, at + Figure::ITEM_REACH);
                draws.extend(model.draws(place, self.light(at), self.lights_on(bounds)));
            }
        }
        for seen in &shown.bursts {
            if may_show(seen.burst.place(), seen.reach()) {
                draws.extend(self.sparks.draws(seen));
            }
        }
        draws
    }

    /// What broken pieces show in this light, with the picture of a surface of the map.
    fn piece_paint(&self, paint: Paint, lit: ModelLight) -> Option<(Material, Option<&Texture>)> {
        match paint {
            Paint::Texture(texture) => {
                let (surface, albedo) = self.surfaces.get(texture)?;
                let material = Material::Model {
                    albedo: *albedo,
                    color: [1.0; 4],
                    glow: Vec3::ZERO,
                    glow_map: None,
                    both_sides: false,
                    transparency: transparency(surface.material.get().transparency),
                    light: lit,
                };
                Some((material, Some(self.pictures.get(*albedo))))
            }
            Paint::Model(model) => {
                let mut material = self.props.paint(model)?;
                if let Material::Model { light, .. } = &mut material {
                    *light = lit;
                }
                Some((material, None))
            }
        }
    }

    /// The broken pieces, to draw together with `draws`, which describes `view`.
    pub fn piece_draws(&self, view: Option<&View>, pieces: &Pieces) -> Vec<Draw<'static>> {
        let visible = view.and_then(|view| self.visible(view.eye));
        let mut draws = Vec::new();
        for piece in pieces.iter() {
            let at = piece.position();
            let bounds = (at - piece.reach(), at + piece.reach());
            if view.is_some_and(|view| !self.may_show(view, visible, bounds)) {
                continue;
            }
            let paint = self.piece_paint(piece.paint(), self.light(at));
            let Some((mut material, picture)) = paint else {
                continue;
            };
            // Nobody looks into a piece.
            if let Material::Model { both_sides, .. } = &mut material {
                *both_sides = false;
            }
            if let (
                Kind::Glass,
                Material::Model {
                    albedo,
                    color,
                    transparency,
                    light,
                    ..
                },
            ) = (piece.kind(), &mut material)
            {
                let tint = picture.map_or(Vec3::ONE, tint);
                light.shadow *= tint;
                light.direct *= tint;
                // A shard is as clear as its own picture.
                color[3] = 1.0;
                (*albedo, *transparency) = (self.shapes.shard, Transparency::Blended);
            }
            draws.push(Draw {
                mesh: self.shapes.mesh(piece),
                material,
                transform: piece.transform(),
                bones: &[Mat4::IDENTITY],
                vertices: &[],
                lights: self.lights_on(bounds),
            });
        }
        draws
    }
}

/// What color a texture has on the whole, as bright as possible.
fn tint(texture: &Texture) -> Vec3 {
    // Its smallest version is a single pixel.
    let last = texture.rgba.last_chunk::<4>().copied().unwrap_or([255; 4]);
    let color = Vec3::new(last[0].into(), last[1].into(), last[2].into());
    color / color.max_element().max(1.0)
}

/// The light at a place of a lightmap, as renderers blend it from four pixels.
pub(crate) fn lightmap_at(page: &[u8], uv: Vec2) -> Vec3 {
    let size = PAGE_SIZE as usize;
    let at = (uv * PAGE_SIZE as f32 - 0.5).clamp(Vec2::ZERO, Vec2::splat(size as f32 - 1.0));
    let (x, y) = (at.x as usize, at.y as usize);
    let pixel = |x: usize, y: usize| {
        let start = (y.min(size - 1) * size + x.min(size - 1)) * 4;
        let [r, g, b] = [0, 1, 2].map(|i| f32::from(page[start + i]));
        Vec3::new(r, g, b)
    };
    let row = |y| pixel(x, y).lerp(pixel(x + 1, y), at.x.fract());
    row(y).lerp(row(y + 1), at.y.fract()) / 255.0 * MAX_LIGHT
}

pub(crate) fn bounds(part: &Part) -> (Vec3, Vec3) {
    let corners = part.vertices.iter().map(|v| Vec3::from(v.position));
    corners.fold((Vec3::MAX, Vec3::MIN), |(min, max), p| {
        (min.min(p), max.max(p))
    })
}

/// The upright box around a part of a mover, from the one where the map puts it.
pub(crate) fn moved_bounds(pose: Pose, (min, max): (Vec3, Vec3)) -> (Vec3, Vec3) {
    let Bounds { min, max } = pose.bounds(Bounds { min, max });
    (min, max)
}

pub(crate) fn transparency(transparency: assets::Transparency) -> Transparency {
    match transparency {
        assets::Transparency::None => Transparency::None,
        assets::Transparency::CutOut => Transparency::CutOut,
        assets::Transparency::Blended => Transparency::Blended,
    }
}

/// With a piece for each face if it is blended, because renderers sort those by
/// distance. Water cuts them, because each side of its surface has another place in
/// that order.
fn create_mesh(
    renderer: &mut dyn Renderer,
    part: &Part,
    transparency: Transparency,
    waters: &Waters,
    cuts: &mut usize,
) -> Result<MeshId, RenderError> {
    let mut create = |vertices: &[Vertex], indices: &[u32], pieces: &[Range<u32>]| {
        renderer.create_mesh(&MeshData {
            vertices,
            indices,
            pieces,
        })
    };
    if part.water.is_some() {
        let indices = water::both_sides(&part.indices);
        return create(&part.vertices, &indices, &[]);
    }
    if transparency != Transparency::Blended {
        return create(&part.vertices, &part.indices, &[]);
    }
    // All triangles of a face start at the same corner.
    let faces = part
        .indices
        .as_chunks::<3>()
        .0
        .chunk_by(|a, b| a[0] == b[0]);
    let faces = faces.flat_map(|triangles| {
        let corners = triangles.as_flattened().iter();
        let vertices: Vec<_> = corners.map(|&i| part.vertices[i as usize]).collect();
        match part.mover {
            Some(_) => vec![vertices],
            None => waters.cut(vertices, cuts),
        }
    });
    let (mut vertices, mut pieces) = (Vec::new(), Vec::new());
    for face in faces.filter(|face| !face.is_empty()) {
        let start = vertices.len() as u32;
        vertices.extend(face);
        pieces.push(start..vertices.len() as u32);
    }
    let indices: Vec<_> = (0..vertices.len() as u32).collect();
    create(&vertices, &indices, &pieces)
}

pub(crate) fn create_texture(
    renderer: &mut dyn Renderer,
    texture: &Texture,
) -> Result<TextureId, RenderError> {
    renderer.create_texture(&TextureData {
        width: texture.width,
        height: texture.height,
        rgba: &texture.rgba,
        wrap: Wrap::Repeat,
        has_smaller: true,
    })
}

fn create_clamped_texture(
    renderer: &mut dyn Renderer,
    texture: &Texture,
) -> Result<TextureId, RenderError> {
    renderer.create_texture(&TextureData {
        width: texture.width,
        height: texture.height,
        rgba: &texture.rgba,
        wrap: Wrap::Clamp,
        has_smaller: true,
    })
}

/// Every other player.
fn figure_of(renderer: &mut dyn Renderer, look: &Look) -> Result<Vec<Draw<'static>>, RenderError> {
    match &look.model {
        Some(model) => crate::model::draws(renderer, model, &[]),
        None => figure(renderer),
    }
}

/// Frees the meshes of a model or a figure, and their textures.
pub(crate) fn destroy_draws(renderer: &mut dyn Renderer, draws: &[Draw]) {
    let meshes: HashSet<_> = draws.iter().map(|draw| draw.mesh).collect();
    let textures = draws.iter().flat_map(|draw| match draw.material {
        Material::Unlit { albedo } => [Some(albedo), None],
        Material::Model {
            albedo, glow_map, ..
        } => [Some(albedo), glow_map],
        _ => [None; 2],
    });
    let textures: HashSet<_> = textures.flatten().collect();
    meshes
        .into_iter()
        .for_each(|mesh| renderer.destroy_mesh(mesh));
    for texture in textures {
        renderer.destroy_texture(texture);
    }
}

/// Legs, a body, a head and a visor that shows which way it looks.
fn figure(renderer: &mut dyn Renderer) -> Result<Vec<Draw<'static>>, RenderError> {
    let mesh = create_cube(renderer)?;
    let mut parts = Vec::new();
    for (color, middle, size) in [
        ([58, 62, 74], [0.0, 0.0, 0.42], [0.3, 0.46, 0.84]),
        ([208, 112, 40], [0.0, 0.0, 1.14], [0.36, 0.62, 0.6]),
        ([196, 160, 128], [0.0, 0.0, 1.62], [0.3, 0.28, 0.32]),
        ([24, 40, 56], [0.14, 0.0, 1.66], [0.08, 0.24, 0.1]),
    ] {
        parts.push(Draw {
            mesh,
            material: Material::Unlit {
                albedo: shaded(renderer, color)?,
            },
            transform: Mat4::from_translation(middle.into()) * Mat4::from_scale(size.into()),
            bones: &[],
            vertices: &[],
            lights: 0,
        });
    }
    Ok(parts)
}

/// Three shades of a color, for the sides that face different ways.
fn shaded(renderer: &mut dyn Renderer, color: [u32; 3]) -> Result<TextureId, RenderError> {
    let rgba: Vec<u8> = [55, 70, 85]
        .into_iter()
        .flat_map(|percent| {
            let [r, g, b] = color.map(|c| (c * percent / 100) as u8);
            [r, g, b, 255]
        })
        .collect();
    renderer.create_texture(&TextureData {
        width: 3,
        height: 1,
        rgba: &rgba,
        wrap: Wrap::Clamp,
        has_smaller: false,
    })
}

pub(crate) fn single_color(
    renderer: &mut dyn Renderer,
    [r, g, b]: [u8; 3],
) -> Result<TextureId, RenderError> {
    renderer.create_texture(&TextureData {
        width: 1,
        height: 1,
        rgba: &[r, g, b, 255],
        wrap: Wrap::Clamp,
        has_smaller: false,
    })
}

/// One metre wide around the origin, each side in the shade for its axis.
pub(crate) fn create_cube(renderer: &mut dyn Renderer) -> Result<MeshId, RenderError> {
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    let half = Vec3::splat(0.5);
    add_box(&mut vertices, &mut indices, -half, half);
    renderer.create_mesh(&MeshData {
        vertices: &vertices,
        indices: &indices,
        pieces: &[],
    })
}

/// Each side shows the part of the texture for its axis.
pub(crate) fn add_box(vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>, min: Vec3, max: Vec3) {
    for axis in 0..3 {
        let (next, last) = ((axis + 1) % 3, (axis + 2) % 3);
        for is_max in [false, true] {
            let first = vertices.len() as u32;
            for (a, b) in [(min, min), (max, min), (max, max), (min, max)] {
                let mut position = [0.0; 3];
                position[axis] = if is_max { max[axis] } else { min[axis] };
                position[next] = a[next];
                position[last] = b[last];
                let mut normal = [0.0; 3];
                normal[axis] = if is_max { 1.0 } else { -1.0 };
                vertices.push(Vertex {
                    position,
                    normal,
                    uv: [(axis as f32 + 0.5) / 3.0, 0.5],
                    light_uv: [0.0; 2],
                });
            }
            let order = match is_max {
                true => [0, 1, 2, 0, 2, 3],
                false => [0, 2, 1, 0, 3, 2],
            };
            indices.extend(order.map(|i| first + i));
        }
    }
}
