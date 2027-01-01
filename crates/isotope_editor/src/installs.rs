// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Commands that put packages into a project and take them out.

use crate::command_line::wrong;
use crate::names::{MAX_FILES, Word, find_uses, find_words};
use crate::offers::{self, Offer};
use crate::packs::{Needed, needs, problems, script_endings};
use assets::{Folder, Name, Source};
use commands::{Command, Context, Error};
use content::Maps;
use packages::{Change, Package, in_package};
use project::{
    FolderName, Project, ProjectSettings, SettingsFile, Use, UsedPackage, Version, Warning,
    Workspace, is_from_package, package_file,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Users of a package that a question to the person names. The result has all.
const MAX_SHOWN: usize = 20;
/// What a file uses that can't be read.
const UNKNOWN: &str = "something unknown, because of a mistake there";

pub fn commands() -> [Command; 4] {
    [
        Command::may_need_confirmation(
            "install-package",
            "Copies a package into a project, which can then use its files as its own. It comes \
             from a file or from a Git repository. Another version replaces the old one. \
             Refuses packages that would not work there. The user must confirm it if the \
             package needs others that are not there, which are then installed too.",
            install_package,
        ),
        Command::read_only(
            "find-package-versions",
            "Asks a Git repository which versions of a package it has.",
            find_versions,
        ),
        Command::may_need_confirmation(
            "remove-package",
            "Takes a package out of a project. The user must confirm it if maps, groups, \
             materials, models, scripts or other packages still use it.",
            remove_package,
        ),
        Command::read_only(
            "list-packages",
            "Lists the packages of a project, and what is wrong with them.",
            list_packages,
        ),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct InstallPackage {
    /// Name of the project's folder.
    folder: String,
    /// The file, such as city-props.package, or the address of a Git repository, such as
    /// https://github.com/ada/city-props. If the project is not at the top there, add its
    /// folder: #examples/props.
    package: String,
    /// The exact version, such as 1.2.0. Only for an address, which needs it.
    #[serde(default)]
    version: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct Installed {
    /// Its name, for other commands.
    name: String,
    /// Its version.
    version: String,
    /// The version that was there before.
    replaced: Option<String>,
    /// Who made it.
    author: String,
    /// What others may do with it.
    license: String,
    /// The address that it came from, if it was no file.
    from: Option<String>,
    /// Where it is now.
    file: String,
    /// The packages that it needs and that were not there before, or in another version.
    also_installed: Vec<AlsoInstalled>,
}

#[derive(Serialize, JsonSchema)]
struct AlsoInstalled {
    /// Its name.
    name: String,
    /// Its version.
    version: String,
    /// The version that was there before.
    replaced: Option<String>,
}

fn install_package(
    context: &mut Context,
    input: InstallPackage,
    confirmed: bool,
) -> Result<Installed, Error> {
    let InstallPackage {
        folder,
        package,
        version,
    } = input;
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let endings = script_endings(&mut registry);
    let workspace = context.get::<Workspace>()?;
    let files = workspace.find_files(&folder)?;
    let in_folder = |error: project::Error| error.inside(&folder);

    let present = packages::installed(&files, &endings).map_err(in_folder)?;
    let has = |name: &FolderName, version: &Version| {
        let mut present = present.iter();
        // One that is broken or only half installed comes again.
        present.any(|there| there.name == *name && there.version == *version && there.found.is_ok())
    };
    // Before the project is locked, because it can take minutes.
    let offers = offers::find(workspace, &package, version.as_deref(), &endings, &has)?;
    let Some((wanted, needed)) = offers.split_last() else {
        return Err(Error::failed("there is no package"));
    };

    let mut change = Change::new(&files).map_err(in_folder)?;
    let (mut replaced, mut all) = (Vec::new(), Vec::new());
    for offer in &offers {
        let (old, now) = check(&mut change, &files, &folder, offer, &endings)?;
        replaced.push(old.filter(|old| *old != offer.about.version));
        all = now;
    }
    let project = project::open_from(
        Box::new(files.clone()),
        all,
        &modules::names(crate::MODULES),
    );
    if let Some(problem) = misfit(project.map_err(in_folder)?)? {
        return Err(in_folder(problem).into());
    }
    if !needed.is_empty() && !confirmed {
        let needed = needed.iter().zip(&replaced).map(|(offer, replaced)| {
            let about = &offer.about;
            let (name, version) = (&*about.name, &*about.version);
            let (author, license) = (&*about.author, &*about.license);
            let instead = replaced
                .as_ref()
                .map(|old| format!(" in place of {}", &**old));
            let instead = instead.unwrap_or_default();
            format!("{name} {version}{instead} by {author}, license {license}")
        });
        return Err(Error::NeedsConfirmation {
            command: "install-package".into(),
            reason: Some(format!(
                "{} {} needs other packages, which would be installed too: {}",
                &*wanted.about.name,
                &*wanted.about.version,
                needed.collect::<Vec<_>>().join("; "),
            )),
        });
    }
    change.install().map_err(in_folder)?;
    let mut replaced = replaced
        .into_iter()
        .map(|old| old.map(|old| old.to_string()));
    let also_installed = needed.iter().zip(&mut replaced);
    let also_installed = also_installed.map(|(offer, replaced)| AlsoInstalled {
        name: offer.about.name.to_string(),
        version: offer.about.version.to_string(),
        replaced,
    });
    let also_installed = also_installed.collect();
    let about = &wanted.about;
    tracing::info!(
        name = &*about.name,
        version = &*about.version,
        "package installed"
    );
    Ok(Installed {
        name: about.name.to_string(),
        version: about.version.to_string(),
        replaced: replaced.next().flatten(),
        author: about.author.to_string(),
        license: about.license.to_string(),
        from: wanted.from.as_ref().map(|from| from.to_string()),
        file: format!("{folder}/{}", package_file(&about.name)),
        also_installed,
    })
}

/// Whether this package works alone and in the project, which has those that it needs.
/// Returns what `Change::check` does.
fn check(
    change: &mut Change,
    files: &Folder,
    folder: &str,
    offer: &Offer,
    endings: &[&str],
) -> Result<(Option<Version>, Vec<UsedPackage>), Error> {
    let in_source = |error| in_package(error, &offer.place);
    let in_folder = |error: project::Error| error.inside(folder);
    let open = || Package::from_bytes(offer.bytes.clone(), endings).map_err(in_source);
    let about = &offer.about;
    let found = change.check(open()?, &offer.bytes, offer.from.clone(), endings);
    let found = found.map_err(in_folder)?;
    if let Some(problem) = hidden_texture(files, &open()?) {
        return Err(in_source(problem).into());
    }
    let (others, _) = change.without(&about.name, endings).map_err(in_folder)?;
    let is_needed = |other: &UsedPackage| about.packages.contains_key(&other.name);
    let needed = others.into_iter().filter(is_needed).collect();
    let registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    match problems(open()?, needed, registry)?.into_iter().next() {
        Some(problem) => Err(in_source(problem).into()),
        None => Ok(found),
    }
}

#[derive(Deserialize, JsonSchema)]
struct FindVersions {
    /// The address of a Git repository, as install-package takes it.
    package: String,
}

#[derive(Serialize, JsonSchema)]
struct Versions {
    /// The newest first.
    versions: Vec<String>,
}

fn find_versions(_: &Context, input: FindVersions) -> Result<Versions, Error> {
    let versions = offers::versions(&input.package)?;
    let versions = versions.iter().map(|version| version.to_string());
    Ok(Versions {
        versions: versions.collect(),
    })
}

/// A material goes before a texture with its name. So one in a package would silently
/// replace a texture of the project that has no material.
fn hidden_texture(project: &Folder, package: &Package<Arc<[u8]>>) -> Option<project::Error> {
    // Unlike `stamp`, this tells upper from lower case on every system.
    let is_there = |name| project.read(&name, 0) != Err(assets::Error::Missing);
    let has = |name: &str| Name::new(name).is_ok_and(is_there);
    let names: BTreeSet<&str> = package.files().map(|(name, _)| name.as_str()).collect();
    names.iter().find_map(|material| {
        let name = material.strip_prefix("materials/")?.strip_suffix(".toml")?;
        let texture = format!("textures/{name}.png");
        // With a texture too, the project replaces only the picture of that material.
        if names.contains(&*texture) || !has(&texture) || has(material) {
            return None;
        }
        let message = format!("would be shown instead of the project's own {texture}");
        Some(project::Error {
            file: material.to_string(),
            line: None,
            message,
            fix: Some(format!(
                "give the project a {material}, or rename its texture"
            )),
        })
    })
}

/// The first thing in a package of this project that works alone, but not together
/// with the rest.
fn misfit(project: Project) -> Result<Option<project::Error>, Error> {
    let mut problems = Vec::from_iter(project.map_names().err());
    problems.extend(project.group_names().err());
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let maps = Maps {
        project: Some(project),
    };
    problems.extend(maps.item_scripts(registry.slot(), &[]).1);
    problems.extend(view_scripts::load(&maps, None, registry.slot()).1);
    problems.extend(maps.entity_types(&mut registry).1);
    let mut problems = problems.into_iter();
    Ok(problems.find(|problem| is_from_package(&problem.file)))
}

#[derive(Deserialize, JsonSchema)]
struct RemovePackage {
    /// Name of the project's folder.
    folder: String,
    /// The name of the package, as list-packages shows it.
    package: String,
}

#[derive(Serialize, JsonSchema)]
struct Removed {
    /// What still names something that was in the package.
    used_by: Vec<User>,
}

#[derive(Serialize, JsonSchema, PartialEq, Eq, PartialOrd, Ord)]
struct User {
    /// The map, the script or another file.
    file: String,
    /// Line in the file, if it is known.
    line: Option<usize>,
    /// What it uses.
    uses: String,
}

fn remove_package(
    context: &mut Context,
    input: RemovePackage,
    confirmed: bool,
) -> Result<Removed, Error> {
    let RemovePackage { folder, package } = input;
    let name = FolderName::new(&package).ok_or_else(|| {
        let found = format!("{:?}", package.chars().take(60).collect::<String>());
        wrong("package", FolderName::EXPECTED, &found)
    })?;
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let endings = script_endings(&mut registry);
    let workspace = context.get::<Workspace>()?;
    let files = workspace.find_files(&folder)?;
    let in_folder = |error: project::Error| error.inside(&folder);
    let change = Change::new(&files).map_err(in_folder)?;
    let (others, needing) = change.without(&name, &endings).map_err(in_folder)?;

    let needing = needing.iter().map(|other| User {
        file: package_file(other),
        line: None,
        uses: format!("the package {:?}", &*name),
    });
    let mut used_by: BTreeSet<User> = needing.collect();
    let unknown = match workspace.open(&folder) {
        Ok(project) => {
            let modules = modules::names(crate::MODULES);
            let rest = project::open_from(Box::new(files.clone()), others, &modules);
            used_by.extend(users(project, rest.ok(), &name)?);
            None
        }
        Err(error) => Some(format!(
            "the project does not open, so what uses it is not known ({error})"
        )),
    };
    let used_by = Vec::from_iter(used_by);
    let reason = unknown.or_else(|| (!used_by.is_empty()).then(|| in_words(&used_by)));
    if let Some(reason) = reason.filter(|_| !confirmed) {
        return Err(Error::NeedsConfirmation {
            command: "remove-package".into(),
            reason: Some(reason),
        });
    }
    change.remove(&name).map_err(in_folder)?;
    Ok(Removed { used_by })
}

fn in_words(users: &[User]) -> String {
    let shown = users.iter().take(MAX_SHOWN).map(|user| {
        let line = user.line.map(|line| format!(", line {line}"));
        let line = line.unwrap_or_default();
        format!("{}{line}: {}", user.file.escape_debug(), user.uses)
    });
    let mut words = format!("it is still used. {}", shown.collect::<Vec<_>>().join("; "));
    if users.len() > MAX_SHOWN {
        words += &format!("; and {} more", users.len() - MAX_SHOWN);
    }
    words
}

/// What names something in a package. `rest` is the project without it, or `None` if
/// that would not open. Scripts can put names together, so not all can be found.
fn users(project: Project, rest: Option<Project>, name: &FolderName) -> Result<Vec<User>, Error> {
    let entity_types = |project| -> Result<BTreeSet<String>, Error> {
        let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
        let (types, _) = Maps { project }.entity_types(&mut registry);
        Ok(types.iter().map(|found| found.name().into()).collect())
    };
    let mut types = BTreeSet::new();
    if rest.is_some() {
        let left = entity_types(rest)?;
        types = entity_types(Some(project.clone()))?;
        types.retain(|name| !left.contains(name));
    }
    // An error here is among the mistakes below.
    let files = project.files_in("item-scripts", MAX_FILES);
    let own = Own {
        project: &project,
        name,
        types,
        item_scripts: files.unwrap_or_default().into_keys().collect(),
    };
    let mut users = Vec::new();
    let mut add = |file: &str, line, uses| {
        users.push(User {
            file: file.into(),
            line,
            uses,
        });
    };

    let start = project.settings.start_map.get_ref();
    if own.has(start) {
        add(ProjectSettings::FILE, None, start.to_string());
    }
    let found = find_uses(project.clone())?;
    for mistake in found.mistakes {
        // Nobody can repair those in a package, and `install-package` checks them.
        if !is_from_package(&mistake.file) && project.package_of(&mistake.file).is_none() {
            add(&mistake.file, mistake.line, UNKNOWN.into());
        }
    }
    for Use { file, line, name } in found.uses {
        if let Some(file) = own.place_outside(&file).filter(|_| own.has(&name)) {
            add(&file, line, name);
        }
    }
    let inside = format!("{}/", package_file(name));
    let unknown = find_words(&project, &mut |file, line, word| {
        let uses = match word {
            Word::Type(name) if own.types.contains(name) => vec![format!("the entity type {name}")],
            Word::Type(_) => Vec::new(),
            Word::Any(word) => own.meant_by(word),
        };
        if uses.is_empty() || file.starts_with(&inside) {
            return;
        }
        if let Some(file) = own.place_outside(file) {
            uses.into_iter().for_each(|uses| add(&file, line, uses));
        }
    })?;
    for folder in unknown {
        add(&folder, None, UNKNOWN.into());
    }
    Ok(users)
}

/// What a project has only because of one package.
struct Own<'a> {
    project: &'a Project,
    name: &'a FolderName,
    types: BTreeSet<String>,
    /// Those of the whole project.
    item_scripts: Vec<String>,
}

impl Own<'_> {
    fn has(&self, file: &str) -> bool {
        self.project.package_of(file) == Some(self.name)
    }

    /// What people call this file, or `None` if it is in the package itself.
    fn place_outside(&self, file: &str) -> Option<String> {
        match self.project.package_of(file) {
            Some(package) if package == self.name => None,
            Some(package) => Some(format!("{}/{file}", package_file(package))),
            None => Some(file.into()),
        }
    }

    /// What scripts and entities can mean by this word.
    fn meant_by(&self, word: &str) -> Vec<String> {
        let mut found = Vec::new();
        if self.types.contains(word) {
            found.push(format!("the entity type {word}"));
        }
        let files = [
            ("materials", "toml"),
            ("models", "glb"),
            ("music", "ogg"),
            ("sounds", "wav"),
            ("textures", "png"),
        ];
        let files = files.map(|(folder, ending)| format!("{folder}/{word}.{ending}"));
        found.extend(files.into_iter().filter(|file| self.has(file)));
        // Their endings depend on the language.
        let scripts = self.item_scripts.iter().filter(|file| {
            let name = file.split('/').next_back().unwrap_or_default();
            name.rsplit_once('.').is_some_and(|(item, _)| item == word) && self.has(file)
        });
        found.extend(scripts.cloned());
        found
    }
}

#[derive(Deserialize, JsonSchema)]
struct ListPackages {
    /// Name of the project's folder.
    folder: String,
}

#[derive(Serialize, JsonSchema)]
struct PackageList {
    /// Sorted by name.
    packages: Vec<Listed>,
    /// Package files beside the projects, which install-package can take.
    files: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
struct Listed {
    /// Its name.
    name: String,
    /// The version that the project needs.
    version: String,
    /// Who made it, if it can be read.
    author: Option<String>,
    /// What others may do with it, if it can be read.
    license: Option<String>,
    /// The address that it came from, if it was no file.
    from: Option<String>,
    /// The packages that it needs.
    needs: Vec<Needed>,
    /// Why it stops the project from opening.
    problem: Option<Warning>,
}

fn list_packages(context: &Context, input: ListPackages) -> Result<PackageList, Error> {
    let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
    let workspace = context.get::<Workspace>()?;
    let files = workspace.find_files(&input.folder)?;
    let packages = packages::installed(&files, &script_endings(&mut registry));
    let packages = packages.map_err(|error| error.inside(&input.folder))?;
    let packages = packages.into_iter().map(|package| {
        let (about, problem) = match package.found {
            Ok(about) => (Some(about), None),
            Err(error) => (None, Some(error.inside(&input.folder).into())),
        };
        let about = about.as_ref();
        Listed {
            name: package.name.to_string(),
            version: package.version.to_string(),
            author: about.map(|about| about.author.to_string()),
            license: about.map(|about| about.license.to_string()),
            from: package.from.map(|from| from.to_string()),
            needs: about.map(needs).unwrap_or_default(),
            problem,
        }
    });
    Ok(PackageList {
        packages: packages.collect(),
        files: workspace.files_beside_projects(".package"),
    })
}
