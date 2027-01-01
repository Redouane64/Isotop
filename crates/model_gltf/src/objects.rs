// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Objects that animations move without an armature. They become bones too.

use std::collections::HashSet;

use assets::Mistake;

use crate::VISIBILITY;
use crate::file::{File, Node, get, name_or};

/// What matters about the objects of the scene before their places are known.
pub struct Objects {
    /// The bones of armatures.
    pub joints: HashSet<usize>,
    /// The others that become bones.
    pub moved: HashSet<usize>,
    /// For each object of the file, whether points follow it or anything inside it.
    pub shows: Vec<bool>,
}

impl Objects {
    /// Also finds out whether each object is in a single place.
    pub fn read(file: &File) -> Result<Self, Mistake> {
        let document = &file.document;
        let joints = document.skins.iter().flat_map(|skin| &skin.joints);
        let joints: HashSet<usize> = joints.copied().collect();
        let mut targets = HashSet::new();
        for channel in document.animations.iter().flat_map(|a| &a.channels) {
            if let ("translation" | "rotation" | "scale", Some(node)) =
                (channel.target.path.as_str(), channel.target.node)
            {
                get(&document.nodes, node, "an object")?;
                targets.insert(node);
            }
        }

        // With the object that each is in, which comes before it.
        let mut order: Vec<(usize, Option<usize>)> = Vec::new();
        let mut seen = vec![false; document.nodes.len()];
        let scene = get(&document.scenes, document.scene, "a scene")?;
        let mut left: Vec<_> = scene.nodes.iter().map(|&node| (node, None)).collect();
        while let Some((index, parent)) = left.pop() {
            let node = get(&document.nodes, index, "an object")?;
            if std::mem::replace(&mut seen[index], true) {
                return Err("has an object that is in two places".into());
            }
            order.push((index, parent));
            left.extend(node.children.iter().map(|&child| (child, Some(index))));
        }

        let mut shows = vec![false; document.nodes.len()];
        // The same for empties, which can become attachment points.
        let mut holds = vec![false; document.nodes.len()];
        for &(index, parent) in order.iter().rev() {
            let node = &document.nodes[index];
            let is_joint = joints.contains(&index);
            // A skin moves the points of its mesh, whatever their object does.
            shows[index] |= is_joint || node.mesh.is_some() && node.skin.is_none();
            holds[index] |= !is_joint && is_empty(node);
            if let Some(parent) = parent {
                shows[parent] |= shows[index];
                holds[parent] |= holds[index];
            }
        }

        let mut on_bone = vec![false; document.nodes.len()];
        let mut moved = HashSet::new();
        for (index, parent) in order {
            let is_held = parent.is_some_and(|parent| on_bone[parent]);
            let is_joint = joints.contains(&index);
            // Nobody sees how a camera moves, or an empty on no bone.
            let matters = shows[index] || is_held && holds[index];
            let is_moved = !is_joint && targets.contains(&index) && matters;
            if is_moved {
                moved.insert(index);
            }
            on_bone[index] = is_held || is_joint || is_moved;
        }
        Ok(Self {
            joints,
            moved,
            shows,
        })
    }

    /// Whether an object becomes an attachment point if it hangs on a bone.
    pub fn is_point(&self, index: usize, node: &Node) -> bool {
        let is_bone = self.joints.contains(&index);
        // The object around the bones of an armature looks like an empty.
        let is_armature = node.children.iter().any(|node| self.joints.contains(node));
        let only_moves_others = self.moved.contains(&index) && self.shows[index];
        is_empty(node) && !is_bone && !is_armature && !only_moves_others
    }

    /// Those of armatures, which no other bone may get.
    pub fn joint_names(&self, file: &File) -> HashSet<String> {
        let nodes = &file.document.nodes;
        let joints = self.joints.iter();
        let joints = joints.filter_map(|&joint| Some(bone_name(joint, nodes.get(joint)?)));
        joints.collect()
    }
}

pub fn bone_name(index: usize, node: &Node) -> String {
    name_or(node.name.as_deref(), "bone", index)
}

fn is_empty(node: &Node) -> bool {
    let mut others = node.extensions.keys().filter(|name| *name != VISIBILITY);
    node.mesh.is_none() && node.camera.is_none() && others.next().is_none()
}
