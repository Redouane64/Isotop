// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Small pictures of materials, for the window and for agents, and of models.

use crate::command_line::wrong;
use crate::screenshot::encode;
use assets::{Asset, Assets, Material, Model, Texture};
use commands::{Context, Error, Pictures};
use content::Found;
use editor_api::ModelDetails;
use game_client::model::{BACKGROUND, camera, draws, still};
use render_api::{Frame, Image, Overlay, RenderError, Renderers, Target};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The largest width and height of a picture for an agent, in pixels.
const SIZE: u32 = 256;
const MAX_SHOWN: usize = 16;
/// Of the squares behind what is see-through, in pixels, and how bright they are.
const SQUARE: u32 = 16;
const SHADES: [u32; 2] = [90, 160];
/// A model is drawn at least twice as large as its picture, so that its edges are smooth.
const DRAWN: u32 = 256;
/// Where the camera looks, in degrees: at the front, from a bit to the side and above.
const FACING: f32 = 125.0;
const PITCH: f32 = -20.0;

pub struct Small {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// The width and height of the file.
    pub full_size: [u32; 2],
    /// What is wrong with the material or its texture.
    pub problem: Option<String>,
}

impl Small {
    /// Halves the picture of a material until it is no larger than `limit`.
    pub fn new(assets: &Assets, found: &Found<Material>, limit: u32) -> Self {
        let texture = content::texture(assets, found.get());
        let problem = found.problem().or_else(|| texture.problem());
        let mut small = Texture::clone(texture.get());
        let (width, height) = small.reduced_from.unwrap_or((small.width, small.height));
        shrink(&mut small, limit);
        Self {
            width: small.width,
            height: small.height,
            rgba: small.rgba,
            full_size: [width, height],
            problem: problem.map(|(file, error)| format!("{file}: {error}")),
        }
    }

    /// Puts squares in two shades behind it, as others do for what is see-through.
    fn on_squares(mut self) -> Image {
        for (i, pixel) in self.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i as u32 % self.width, i as u32 / self.width);
            let shade = SHADES[((x / SQUARE + y / SQUARE) % 2) as usize];
            let alpha = u32::from(pixel[3]);
            for color in &mut pixel[..3] {
                *color = ((u32::from(*color) * alpha + shade * (255 - alpha)) / 255) as u8;
            }
        }
        Image {
            width: self.width,
            height: self.height,
            rgba: self.rgba,
        }
    }
}

/// Halves it until it is no larger than `limit`.
fn shrink(texture: &mut Texture, limit: u32) {
    texture.limit(limit);
    // Even smaller ones follow it.
    let bytes = texture.width as usize * texture.height as usize * 4;
    texture.rgba.truncate(bytes);
}

/// Draws a model at rest, without a graphics card. `limit` is the width and height of the
/// picture. A broken file gets that of the placeholder.
pub fn small_model(
    renderers: &Renderers,
    assets: &Assets,
    file: &str,
    limit: u32,
) -> (Image, ModelDetails) {
    let handle = assets.load::<Model>(file);
    let model = handle.get();
    // With a warning, the model can be used.
    let problem = handle.problem().filter(|_| model.warning().is_none());
    let mut problem = problem.map(|problem| format!("{file} {problem}"));
    let model = match model.skeleton {
        // The others would only copy its pictures.
        Some(_) => Arc::new(model.at_rest()),
        None => model,
    };
    let image = draw(renderers, &model, limit).unwrap_or_else(|error| {
        problem.get_or_insert(format!("{file} can't be drawn: {error}"));
        Image {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        }
    });
    let [min, max] = model.bounds();
    let details = ModelDetails {
        min,
        max,
        triangles: model.triangles(),
        problem,
    };
    (image, details)
}

fn draw(renderers: &Renderers, model: &Model, limit: u32) -> Result<Image, RenderError> {
    let side = DRAWN.max(limit * 2);
    let target = Target::Offscreen {
        width: side,
        height: side,
    };
    // The others need a window or a graphics card, which the thread of the window uses.
    let mut renderer = renderers.open(Some("soft"), target)?;
    let bones = still(model);
    let draws = draws(renderer.as_mut(), model, &bones)?;
    renderer.render(&Frame {
        camera: camera(model, FACING.to_radians(), PITCH.to_radians()),
        area: None,
        clear: BACKGROUND,
        sky: None,
        fog: None,
        draws: &draws,
        sprites: &[],
        overlay: &Overlay::default(),
        lights: &[],
    })?;
    let Image {
        width,
        height,
        rgba,
    } = renderer.capture()?;
    let mut small = Texture::new(width, height, rgba)
        .map_err(|_| RenderError::InvalidData("a picture of the wrong size"))?;
    shrink(&mut small, limit);
    Ok(Image {
        width: small.width,
        height: small.height,
        rgba: small.rgba,
    })
}

/// Adds the pictures of these materials for the agent to look at. `known` are the names
/// that there are.
pub fn show<T>(
    context: &Context,
    assets: &Assets,
    names: &[String],
    known: &BTreeMap<String, T>,
) -> Result<(), Error> {
    if names.is_empty() {
        return Ok(());
    }
    if names.len() > MAX_SHOWN {
        let expected = format!("at most {MAX_SHOWN} names");
        return Err(wrong("pictures", &expected, &names.len().to_string()));
    }
    let unknown = names.iter().position(|name| !known.contains_key(name));
    if let Some(i) = unknown {
        let found: String = names[i].chars().take(60).collect();
        let expected = "a name that list-materials lists";
        let field = format!("pictures[{i}]");
        return Err(wrong(&field, expected, &format!("{found:?}")));
    }
    let Ok(shown) = context.get::<Pictures>() else {
        return Err(Error::Failed {
            message: "only agents that connect can get pictures of materials".into(),
            file: None,
            line: None,
            fix: Some("leave out pictures, and use screenshot to see a material in a map".into()),
        });
    };
    for name in names {
        let small = Small::new(assets, &content::material(assets, name), SIZE);
        let png = encode(&small.on_squares()).map_err(Error::failed)?;
        shown.add(name.clone(), png);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use commands::{Call, Error, Pictures};
    use serde_json::{Value, json};
    use std::fs;

    #[test]
    fn an_agent_gets_the_pictures_that_it_asks_for() {
        let name = format!("isotope-small-pictures-{}", std::process::id());
        let workspace = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&workspace);
        fs::create_dir(&workspace).unwrap();
        let mut registry = modules::assemble(crate::MODULES).unwrap();
        let commands = crate::commands(&mut registry).unwrap();
        let mut context = crate::context(workspace.clone());
        let mut run = |command: &str, input: Value, can_show: bool| {
            if can_show {
                context.insert(Pictures::default());
            }
            let confirmed = false;
            let call = Call {
                command,
                input,
                confirmed,
            };
            let result = commands.run(&mut context, call);
            let pictures = context.insert(Pictures::default()).unwrap_or_default();
            (result, pictures.into_vec())
        };
        let input = json!({ "folder": "game", "author": "Ada" });
        run("create-project", input, true).0.unwrap();
        // The right half is see-through, and it is too large.
        let folder = workspace.join("game/textures");
        fs::create_dir_all(&folder).unwrap();
        let mut file = Vec::new();
        let mut png = png::Encoder::new(&mut file, 512, 512);
        png.set_color(png::ColorType::Rgba);
        let mut png = png.write_header().unwrap();
        let row = [[255, 0, 0, 255].repeat(256), vec![0; 256 * 4]].concat();
        png.write_image_data(&row.repeat(512)).unwrap();
        png.finish().unwrap();
        fs::write(folder.join("half.png"), file).unwrap();

        let ask = |names: &[&str]| json!({ "folder": "game", "pictures": names });
        let (result, pictures) = run("list-materials", ask(&["half", "crate"]), true);
        assert!(result.unwrap()["materials"].is_array());
        let names: Vec<_> = pictures.iter().map(|picture| &*picture.name).collect();
        assert_eq!(names, ["half", "crate"]);
        let mut half = png::Decoder::new(std::io::Cursor::new(&*pictures[0].png))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; half.output_buffer_size().unwrap()];
        let info = half.next_frame(&mut pixels).unwrap();
        assert_eq!((info.width, info.height), (256, 256));
        let at = |x: usize, y: usize| &pixels[(y * 256 + x) * 3..][..3];
        assert_eq!(at(10, 200), [255, 0, 0]);
        // The squares show where it is see-through.
        assert_eq!((at(130, 0), at(146, 0)), (&[90; 3][..], &[160; 3][..]));

        assert_eq!(run("list-materials", ask(&[]), true).1.len(), 0);
        for names in [&["half"; 17][..], &["half", "nothing"]] {
            let (result, pictures) = run("list-materials", ask(names), true);
            assert!(matches!(result, Err(Error::InvalidInput { .. })));
            assert!(pictures.is_empty());
        }
        fs::remove_dir_all(workspace).unwrap();
    }
}
