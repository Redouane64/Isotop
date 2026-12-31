// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Commands that build and inspect packages.

use crate::command_line::wrong;
use crate::groups::read_group;
use assets::{Asset, Assets, Importers, Material, Mistake, Model, Name, Texture};
use commands::{Command, Context, Error};
use content::Maps;
use map_api::Format;
use modules::Registry;
use packages::{Description, MAX_FILE_BYTES, Package, ReaderAt};
use project::{GroupPath, NewFile, Version, Warning, Workspace};
use schemars::JsonSchema;
use script_api::Languages;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub fn commands() -> [Command; 2] {
    [
        Command::changes_project(
            "build-package",
            "Packs a project into one new file, to share it. Refuses a project that has no \
             author, license or engine version, or files that would not work.",
            build_package,
        ),
        Command::read_only(
            "inspect-package",
            "Says what a package is, what it needs, which files are in it, and what is wrong with \
             them, without unpacking it.",
            inspect_package,
        ),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct BuildPackage {
    /// Name of the project's folder.
    folder: String,
    /// The new file, such as city-props.package. Never replaces one.
    output: String,
}

#[derive(Serialize, JsonSchema)]
struct Built {
    /// The new file.
    output: String,
    /// Its size.
    bytes: usize,
    /// What is in it, sorted by name.
    files: Vec<PackedFile>,
    /// Files in the folders of the project that are not in the package, because
    /// the engine does not read them.
    left_out: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
struct PackedFile {
    /// Its path in the project.
    name: String,
    /// Its size.
    bytes: u64,
}

#[derive(Deserialize, JsonSchema)]
struct InspectPackage {
    /// The file, such as city-props.package.
    package: String,
}

#[derive(Serialize, JsonSchema)]
struct Inspected {
    /// What its author calls it.
    name: String,
    /// Its version.
    version: String,
    /// Who made it.
    author: String,
    /// What others may do with it.
    license: String,
    /// The oldest version of Isotope that can use it.
    engine: String,
    /// The packages that it needs.
    needs: Vec<Needed>,
    /// What is in it, sorted by name.
    files: Vec<PackedFile>,
    /// What would not work in this version of Isotope.
    problems: Vec<Warning>,
}

#[derive(Serialize, JsonSchema)]
struct Needed {
    /// Its name.
    name: String,
    /// The exact version.
    version: String,
}

fn build_package(context: &mut Context, input: BuildPackage) -> Result<Built, Error> {
    let BuildPackage { folder, output } = input;
    if !output.ends_with(".package") {
        let expected = "a file name that ends in .package";
        return Err(wrong("output", expected, "another name"));
    }
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let script_endings = script_endings(&mut registry);
    let workspace = context.get::<Workspace>()?;
    let (_, project) = workspace.open_files(&folder)?;
    let in_folder = |error| in_package(error, &folder);
    let built = packages::build(project.path(), &script_endings).map_err(in_folder)?;
    let bytes: Arc<[u8]> = built.bytes.into();
    let package = Package::from_bytes(bytes.clone(), &script_endings).map_err(in_folder)?;
    let files = files(&package);
    if let Some(problem) = problems(package, registry)?.into_iter().next() {
        return Err(in_folder(problem).into());
    }
    workspace.write_new(&[NewFile {
        input: "output".into(),
        path: output.clone(),
        bytes: bytes.to_vec(),
    }])?;
    Ok(Built {
        output,
        bytes: bytes.len(),
        files,
        left_out: built.left_out,
    })
}

fn inspect_package(context: &Context, input: InspectPackage) -> Result<Inspected, Error> {
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let script_endings = script_endings(&mut registry);
    let workspace = context.get::<Workspace>()?;
    let file = workspace.open_file("package", &input.package)?;
    let package = Package::open(file, &script_endings);
    let package = package.map_err(|error| in_package(error, &input.package))?;
    let about = package.description.clone();
    let needs = about.packages.iter().map(|(name, version)| Needed {
        name: name.to_string(),
        version: version.to_string(),
    });
    let files = files(&package);
    let problems = problems(package, registry)?.into_iter().map(Warning::from);
    Ok(Inspected {
        name: about.name.to_string(),
        version: about.version.to_string(),
        author: about.author.to_string(),
        license: about.license.to_string(),
        engine: about.engine.to_string(),
        needs: needs.collect(),
        files,
        problems: problems.collect(),
    })
}

fn script_endings(registry: &mut Registry) -> Vec<&'static str> {
    registry.slot::<Languages>().file_endings().collect()
}

/// Names the file from the workspace. `place` is the package or the project.
fn in_package(error: project::Error, place: &str) -> project::Error {
    match error.file == packages::PACKAGE {
        true => project::Error {
            file: place.into(),
            ..error
        },
        false => error.inside(place),
    }
}

fn files<R: ReaderAt>(package: &Package<R>) -> Vec<PackedFile> {
    let files = package.files().map(|(name, bytes)| PackedFile {
        name: name.to_string(),
        bytes,
    });
    files.collect()
}

/// What a game would refuse, replace or leave out.
fn problems<R: ReaderAt + Send + Sync + 'static>(
    package: Package<R>,
    mut registry: Registry,
) -> Result<Vec<project::Error>, Error> {
    let mut problems = Vec::from_iter(too_new(&package.description));
    let names: Vec<_> = package.files().map(|(name, _)| name.clone()).collect();
    let modules = modules::names(crate::MODULES);
    let project = match project::open_from(vec![Box::new(package)], &modules) {
        Ok(project) => project,
        Err(error) => {
            problems.push(error);
            return Ok(problems);
        }
    };
    let format = registry.take().map_err(Error::failed)?;
    let physics = registry.take().map_err(Error::failed)?;
    let importers: Importers = registry.take().unwrap_or_default();
    // Without a cache, because nobody has decided to use this package yet.
    let assets = Assets::new(vec![Box::new(project.files().clone())], importers, None);
    let maps = Maps {
        project: Some(project),
    };
    for name in &names {
        let file = name.as_str();
        let (folder, _) = file.split_once('/').unwrap_or_default();
        let result = match folder {
            "maps" => maps.load(format, physics, file).map(drop),
            "groups" => group(&maps, file, format),
            "materials" => import::<Material>(&assets, name),
            "textures" => import::<Texture>(&assets, name),
            "models" if name.ending().eq_ignore_ascii_case("glb") => import::<Model>(&assets, name),
            // Checked below.
            "scripts" | "view-scripts" | "weapons" => Ok(()),
            // Only whether it is damaged.
            _ => assets
                .read(file, MAX_FILE_BYTES)
                .map(drop)
                .map_err(|error| mistake_in(file, error)),
        };
        problems.extend(result.err());
    }
    // This also runs the scripts, in their sandbox. The others need the languages
    // too, and take them.
    problems.extend(view_scripts::load(&maps, &mut registry).1);
    problems.extend(maps.entity_types(&mut registry).1);
    problems.extend(maps.weapons().1);
    Ok(problems)
}

fn group(maps: &Maps, file: &str, format: Format) -> Result<(), project::Error> {
    // Others are never read.
    let (Some(project), Some(name)) = (&maps.project, GroupPath::new(file)) else {
        return Ok(());
    };
    read_group(project, &name, format).map(drop)
}

fn import<T: Asset>(assets: &Assets, name: &Name) -> Result<(), project::Error> {
    let made = assets.engine_file::<T>(name.as_str());
    made.map(drop)
        .map_err(|error| mistake_in(name.as_str(), error))
}

pub fn mistake_in(name: &str, error: assets::Error) -> project::Error {
    let mistake = match error {
        assets::Error::Other(mistake) => mistake,
        other => Mistake::from(other.to_string()),
    };
    project::Error {
        file: name.into(),
        line: mistake.line,
        message: mistake.message,
        fix: mistake.fix,
    }
}

fn too_new(package: &Description) -> Option<project::Error> {
    let numbers = |version: &str| -> Vec<u32> {
        let parts = version.split('.');
        parts.filter_map(|part| part.parse().ok()).collect()
    };
    let (needed, this): (&Version, _) = (&package.engine, env!("CARGO_PKG_VERSION"));
    (numbers(needed) > numbers(this)).then(|| project::Error {
        file: "isotope.toml".into(),
        line: None,
        message: format!("needs Isotope {}, and this is {this}", &**needed),
        fix: Some("use a newer version of Isotope".into()),
    })
}
