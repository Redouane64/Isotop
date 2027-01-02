// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Allows, Carrier, Choice, EntityId, Error, Light, Meaning, Value, World, parse_vector};
use physics_api::Motion;
use serde::Serialize;
use std::sync::Arc;

type Logic = Arc<dyn Fn(&mut World, EntityId) -> Result<(), Error> + Send + Sync>;
type Check = fn(&World, EntityId) -> Result<(), Error>;
/// What moves together, and how.
pub type Tour = fn(&World, EntityId) -> Result<Vec<(EntityId, Motion)>, Error>;
/// The light that an entity gives, and what carries it.
pub type GivenLight = fn(&World, EntityId) -> Result<Option<(Carrier, Light)>, Error>;

#[derive(Clone, Debug, Serialize)]
pub struct Property {
    pub name: String,
    pub description: String,
    /// Also decides which kind of value the property holds.
    pub default: Value,
    #[serde(skip_serializing_if = "Role::is_setting")]
    pub role: Role,
    /// Players know its value, and scripts for their view can read it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub shared: bool,
    #[serde(skip_serializing_if = "Allows::is_anything")]
    pub allows: Allows,
}

impl Property {
    /// Reads a value as maps write it. A name of an entity can't be read without the
    /// world that has it.
    pub fn value(&self, text: &str) -> Result<Value, Error> {
        let property = || self.name.clone();
        let bad_text = || Error::BadText {
            property: property(),
            text: text.into(),
            expected: self.default.kind(),
        };
        let value = match self.default {
            Value::Bool(_) => match text {
                "true" | "1" => Value::Bool(true),
                "false" | "0" => Value::Bool(false),
                _ => return Err(bad_text()),
            },
            Value::Number(_) => Value::Number(text.trim().parse().map_err(|_| bad_text())?),
            Value::Text(_) => {
                self.allows.check(&self.name, text)?;
                text.into()
            }
            Value::Vector(_) => Value::Vector(parse_vector(text).ok_or_else(bad_text)?),
            Value::Entity(_) if text.is_empty() => Value::Entity(None),
            Value::Entity(_) => {
                return Err(Error::UnknownTarget {
                    property: property(),
                    target: text.into(),
                });
            }
        };
        match value.is_finite() {
            true => Ok(value),
            false => Err(Error::NotFinite {
                property: property(),
            }),
        }
    }
}

/// What a property is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Whoever makes a map chooses it.
    Setting,
    /// Text with the names of entities that this one activates, separated by
    /// spaces. Every entity with one of the names is meant.
    Links,
    /// What the logic has to remember. Maps can't set it.
    State,
}

impl Role {
    fn is_setting(&self) -> bool {
        *self == Self::Setting
    }
}

/// A kind of entity. Besides its properties, every entity has a name.
#[derive(Clone, Serialize)]
pub struct EntityType {
    name: String,
    description: String,
    properties: Vec<Property>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    needs_shapes: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    activatable: bool,
    /// The first property to share that the type doesn't have.
    #[serde(skip)]
    missing: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    script: Option<String>,
    /// See [`EntityType::hears_more`].
    #[serde(skip)]
    pub(crate) hears_more: bool,
    #[serde(skip)]
    pub(crate) logic: Option<Logic>,
    #[serde(skip)]
    pub(crate) checks: Vec<Check>,
    #[serde(skip)]
    pub(crate) tour: Option<Tour>,
    #[serde(skip)]
    pub(crate) lit: Option<GivenLight>,
    /// The module that registered it, which gets the time of the logic.
    #[serde(skip)]
    pub(crate) module: &'static str,
}

impl EntityType {
    pub fn new(name: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            properties: Vec::new(),
            needs_shapes: false,
            activatable: false,
            missing: None,
            icon: None,
            script: None,
            hears_more: false,
            logic: None,
            checks: Vec::new(),
            tour: None,
            lit: None,
            module: "world",
        }
    }

    pub fn property(
        self,
        name: impl Into<String>,
        default: impl Into<Value>,
        description: impl Into<String>,
    ) -> Self {
        self.with(
            name.into(),
            default.into(),
            description.into(),
            Role::Setting,
        )
    }

    /// Names of the entities that this one starts, for
    /// [`World::activate_linked`]. Loading a map reports names that lead nowhere.
    pub fn links(self, name: impl Into<String>, description: impl Into<String>) -> Self {
        self.with(name.into(), "".into(), description.into(), Role::Links)
    }

    /// Something that the logic remembers and a map can't set.
    pub fn state(
        self,
        name: impl Into<String>,
        default: impl Into<Value>,
        description: impl Into<String>,
    ) -> Self {
        self.with(name.into(), default.into(), description.into(), Role::State)
    }

    fn with(mut self, name: String, default: Value, description: String, role: Role) -> Self {
        self.properties.push(Property {
            name,
            description,
            default,
            role,
            shared: false,
            allows: Allows::default(),
        });
        self
    }

    /// Lets players know the value of a property added before, for the entities that have
    /// a name. Without this, nothing of an entity but its shapes is sent.
    pub fn shares(mut self, name: &str) -> Self {
        match self.properties.iter_mut().find(|p| p.name == name) {
            Some(property) => property.shared = true,
            None => self.missing = self.missing.or(Some(name.into())),
        }
        self
    }

    /// Changes what the property allows that was added last.
    pub fn allow(mut self, change: impl FnOnce(&mut Allows)) -> Self {
        if let Some(last) = self.properties.last_mut() {
            change(&mut last.allows);
        }
        self
    }

    /// The only texts that the last property can have, each with what it means.
    pub fn choices(self, choices: &[(&str, &str)]) -> Self {
        self.allow(|allows| {
            let choices = choices.iter().map(|(name, description)| Choice {
                name: name.to_string(),
                description: description.to_string(),
            });
            allows.choices = choices.collect();
        })
    }

    /// The smallest and the largest number that makes sense for the last property, or for
    /// each part of a vector.
    pub fn range(self, min: impl Into<Option<f64>>, max: impl Into<Option<f64>>) -> Self {
        self.allow(|allows| (allows.min, allows.max) = (min.into(), max.into()))
    }

    /// The unit of the last property, and by how much it usually changes.
    pub fn unit(self, unit: &str, step: f64) -> Self {
        self.allow(|allows| (allows.unit, allows.step) = (Some(unit.into()), Some(step)))
    }

    /// What the last property stands for.
    pub fn means(self, meaning: Meaning) -> Self {
        self.allow(|allows| allows.meaning = Some(meaning))
    }

    /// The type of the entities that the last property can refer to.
    pub fn refers_to(self, type_name: &str) -> Self {
        self.allow(|allows| allows.type_name = Some(type_name.into()))
    }

    /// Changes what the property with this name allows, unless its default would not fit
    /// or a map can't set it. The error says why.
    pub fn allow_for(
        &mut self,
        name: &str,
        change: impl FnOnce(&mut Allows),
    ) -> Result<(), String> {
        let mut properties = self.properties.iter_mut();
        let property = (properties.find(|p| p.name == name))
            .ok_or_else(|| format!("there is no property `{name}` yet"))?;
        match property.role {
            Role::Setting => {}
            Role::Links => return Err(format!("`{name}` has names of entities")),
            Role::State => return Err(format!("maps can't set `{name}`")),
        }
        let mut allows = property.allows.clone();
        change(&mut allows);
        if let Some(problem) = allows.problem(&property.default) {
            return Err(format!("`{name}` can't be so: {problem}"));
        }
        property.allows = allows;
        Ok(())
    }

    /// The name of the icon that editors show for it. One that they don't know changes
    /// nothing.
    pub fn with_icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// The file of the script that defines it, from the folder of the project. That of a
    /// package is inside of the file of the package.
    pub fn with_script(mut self, file: impl Into<String>) -> Self {
        self.script = Some(file.into());
        self
    }

    /// The module that gets the time of the logic, for types that are not made while a
    /// module registers itself.
    pub fn of_module(mut self, module: &'static str) -> Self {
        self.module = module;
        self
    }

    /// Without shapes in the map it does nothing, so loading a map reports that.
    pub fn needs_shapes(mut self) -> Self {
        self.needs_shapes = true;
        self
    }

    /// Others can link to it. Its logic asks [`World::take_activation`].
    pub fn activatable(mut self) -> Self {
        self.activatable = true;
        self
    }

    /// Its logic asks for something that the logic before never took, so
    /// [`World::change_type`] drops what has piled up for its entities, such as blows.
    pub fn hears_more(mut self) -> Self {
        self.hears_more = true;
        self
    }

    /// Runs on every step for each entity of this type. Keep state in
    /// properties, not in the closure, or it is lost when a game is saved.
    pub fn logic(
        mut self,
        logic: impl Fn(&mut World, EntityId) -> Result<(), Error> + Send + Sync + 'static,
    ) -> Self {
        self.logic = Some(Arc::new(logic));
        self
    }

    /// Finds out what is wrong with an entity that a map has just made, among all the
    /// others. Loading the map reports it. Each check finds one mistake.
    pub fn also_check(mut self, check: fn(&World, EntityId) -> Result<(), Error>) -> Self {
        self.checks.push(check);
        self
    }

    /// Says where its shapes can go, from one end to the other, for an editor that shows it
    /// without running the game. All motions in the list belong together, such as those of a
    /// train and its wagons, and are always at the same share of their ways. The logic has to
    /// use the same numbers. The list is empty for one that goes nowhere.
    pub fn tours(mut self, tour: Tour) -> Self {
        self.tour = Some(tour);
        self
    }

    /// Whether [`tours`](Self::tours) was called.
    pub fn can_tour(&self) -> bool {
        self.tour.is_some()
    }

    /// Says which light it gives in the map as it was made, for an editor that shows it
    /// without running the game. The logic has to give the same one with
    /// [`World::set_light`]. None for one that is dark at first.
    pub fn gives_light(mut self, lit: GivenLight) -> Self {
        self.lit = Some(lit);
        self
    }

    /// Whether [`gives_light`](Self::gives_light) was called.
    pub fn can_light(&self) -> bool {
        self.lit.is_some()
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn properties(&self) -> &[Property] {
        &self.properties
    }

    pub fn does_need_shapes(&self) -> bool {
        self.needs_shapes
    }

    pub fn is_activatable(&self) -> bool {
        self.activatable
    }

    pub fn icon(&self) -> Option<&str> {
        self.icon.as_deref()
    }

    /// None if a module of the program defines it.
    pub fn script(&self) -> Option<&str> {
        self.script.as_deref()
    }

    pub(crate) fn index_of(&self, property: &str) -> Result<usize, Error> {
        self.properties
            .iter()
            .position(|p| p.name == property)
            .ok_or_else(|| Error::UnknownProperty {
                type_name: self.name.clone(),
                property: property.into(),
            })
    }

    pub(crate) fn check(&self) -> Result<(), Error> {
        self.problem().map_or(Ok(()), |reason| {
            Err(Error::InvalidType {
                type_name: self.name.clone(),
                reason,
            })
        })
    }

    fn problem(&self) -> Option<String> {
        if self.name.is_empty() {
            return Some("it has no name".into());
        }
        if let Some(name) = &self.missing {
            return Some(format!("it shares {name:?}, but has no such property"));
        }
        for (i, property) in self.properties.iter().enumerate() {
            let Property { name, default, .. } = property;
            if name.is_empty() {
                return Some("a property has no name".into());
            }
            if name == "name" {
                return Some("every entity already has a \"name\"".into());
            }
            if self.properties[..i].iter().any(|p| p.name == *name) {
                return Some(format!("it has two properties called {name:?}"));
            }
            if !default.is_finite() {
                return Some(format!("the default of {name:?} is not finite"));
            }
            if property.shared && matches!(default, Value::Entity(_)) {
                return Some(format!(
                    "it shares {name:?}, but a reference to an entity means nothing to players"
                ));
            }
            if let Some(problem) = property.allows.problem(default) {
                return Some(format!("the property {name:?} can't be so: {problem}"));
            }
        }
        None
    }
}

/// The entity types of a program, filled in by its modules. Serializes to a
/// list for editors, scripts and coding agents.
#[derive(Clone, Default, Serialize)]
#[serde(transparent)]
pub struct EntityTypes {
    /// Sorted by name, so the order modules register in changes nothing.
    pub(crate) list: Vec<EntityType>,
}

impl EntityTypes {
    pub fn register(&mut self, mut entity_type: EntityType) -> Result<(), Error> {
        entity_type.check()?;
        match self.position(&entity_type.name) {
            Ok(_) => Err(Error::InvalidType {
                reason: "the name is already taken".into(),
                type_name: entity_type.name,
            }),
            Err(place) => {
                if let Some(module) = measurements::module() {
                    entity_type.module = module;
                }
                self.list.insert(place, entity_type);
                Ok(())
            }
        }
    }

    pub fn get(&self, name: &str) -> Option<&EntityType> {
        self.position(name).ok().map(|i| &self.list[i])
    }

    pub fn iter(&self) -> impl Iterator<Item = &EntityType> {
        self.list.iter()
    }

    pub(crate) fn position(&self, name: &str) -> Result<usize, usize> {
        self.list.binary_search_by(|t| t.name.as_str().cmp(name))
    }
}
