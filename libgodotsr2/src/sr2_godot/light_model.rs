// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: 2025 sevonj
/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */

use godot::prelude::*;
use v_types::{LightBlock, VolitionError};

use super::transform::godot_vec_to_sr2;

/// Document-local identity. IDs are never serialized and are not reused within
/// a document, even when lights are removed or reordered.
pub type LightId = u64;

#[derive(Debug, Clone)]
pub struct Sr2LightData {
    pub data: v_types::Light,
    pub name: String,
    pub brightness_keyframes: Vec<f32>,
    pub unkshorts: Vec<u16>,
    pub num_unkshorts_neg: bool,
    pub included_in_unknown_array: bool,
}

impl Sr2LightData {
    pub fn new(position: Vector3) -> Self {
        let direction = godot_vec_to_sr2(&Vector3::DOWN);
        Self {
            data: v_types::Light {
                flags: v_types::Light::FLAG_LIGHT_WORLD
                    | v_types::Light::FLAG_LIGHT_CHARACTERS
                    | v_types::Light::FLAG_CAST_WORLD_SHADOWS
                    | v_types::Light::FLAG_CAST_CHARACTER_SHADOWS
                    | v_types::Light::FLAG_0X80,
                color: v_types::Vector::ONE,
                ptr_0x24: -1,
                ptr_0x2c: -1,
                unk_0x30: direction.x,
                unk_0x34: direction.y,
                unk_0x38: direction.z,
                position: godot_vec_to_sr2(&position),
                rotation: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
                inner_radius: 1.0,
                outer_radius: 5.0,
                ptr_0x80: -1,
                parent_object_idx: -1,
                ..Default::default()
            },
            name: "New light".to_string(),
            brightness_keyframes: Vec::new(),
            unkshorts: Vec::new(),
            num_unkshorts_neg: false,
            included_in_unknown_array: false,
        }
    }
}

/// Canonical light entry owned by the document. Scene nodes and browsers are
/// derived views and resolve this ID to the current serialized index when needed.
#[derive(Debug, Clone)]
pub struct LightEntry {
    pub(crate) id: LightId,
    pub(crate) data: Sr2LightData,
}

impl LightEntry {
    pub fn id(&self) -> LightId {
        self.id
    }

    pub fn data(&self) -> &Sr2LightData {
        &self.data
    }
}

/// A copied parameter set plus the source parent's world basis. The basis is
/// required to preserve parent-relative rotation and spotlight direction.
#[derive(Debug, Clone)]
pub struct LightParamsClipboard {
    pub data: Sr2LightData,
    pub parent_basis: Basis,
}

pub fn light_editors_from_block(block: &LightBlock) -> Option<Vec<Sr2LightData>> {
    (0..block.lights.len())
        .map(|index| light_editor_data_from_block(block, index))
        .collect()
}

pub fn light_editor_data_from_block(block: &LightBlock, index: usize) -> Option<Sr2LightData> {
    let light = block.lights.get(index)?.clone();
    let num_unkshorts_neg = light.num_unkshorts < 0;
    let name = block.names.get(index)?.clone();

    let keyframe_start = block
        .lights
        .iter()
        .take(index)
        .try_fold(0_usize, |start, light| {
            start.checked_add(light.num_brightness_keyframes as usize)
        })?;
    let keyframe_end = keyframe_start.checked_add(light.num_brightness_keyframes as usize)?;
    let brightness_keyframes = block
        .brightness_keyframes
        .get(keyframe_start..keyframe_end)?
        .to_vec();

    let unkshorts_start = block
        .lights
        .iter()
        .take(index)
        .try_fold(0_usize, |start, light| {
            start.checked_add(light.num_unkshorts.unsigned_abs() as usize)
        })?;
    let unkshorts_end = unkshorts_start.checked_add(light.num_unkshorts.unsigned_abs() as usize)?;
    let unkshorts = block
        .unkshorts
        .get(unkshorts_start..unkshorts_end)?
        .to_vec();

    let included_in_unknown_array = u16::try_from(index)
        .ok()
        .is_some_and(|index| block.unknowns.contains(&index));

    Some(Sr2LightData {
        data: light,
        name,
        brightness_keyframes,
        unkshorts,
        num_unkshorts_neg,
        included_in_unknown_array,
    })
}

pub fn light_entries_from_block(
    block: &LightBlock,
    next_id: &mut LightId,
) -> Option<Vec<LightEntry>> {
    (0..block.lights.len())
        .map(|index| {
            let id = *next_id;
            *next_id = next_id.checked_add(1)?;
            Some(LightEntry {
                id,
                data: light_editor_data_from_block(block, index)?,
            })
        })
        .collect()
}

pub fn light_block_from_editor_data(editors: &mut [Sr2LightData]) -> Option<LightBlock> {
    if editors.len() > u16::MAX as usize + 1 {
        return None;
    }

    let mut lights = Vec::with_capacity(editors.len());
    let mut names = Vec::with_capacity(editors.len());
    let mut brightness_keyframes = Vec::new();
    let mut unkshorts = Vec::new();
    let mut unknowns = Vec::new();

    for (index, editor) in editors.iter_mut().enumerate() {
        editor.data.num_brightness_keyframes =
            u32::try_from(editor.brightness_keyframes.len()).ok()?;
        let unkshort_count = i32::try_from(editor.unkshorts.len()).ok()?;
        editor.data.num_unkshorts = if editor.num_unkshorts_neg {
            -unkshort_count
        } else {
            unkshort_count
        };

        names.push(editor.name.clone());
        brightness_keyframes.extend_from_slice(&editor.brightness_keyframes);
        unkshorts.extend_from_slice(&editor.unkshorts);
        if editor.included_in_unknown_array {
            unknowns.push(u16::try_from(index).ok()?);
        }
        lights.push(editor.data.clone());
    }

    let cull_tree = v_types::LightCullTree::generate(&lights);
    Some(LightBlock {
        lights,
        names,
        brightness_keyframes,
        unkshorts,
        cull_tree,
        unknowns,
    })
}

pub fn light_block_from_entries(entries: &mut [LightEntry]) -> Option<LightBlock> {
    let mut editors: Vec<Sr2LightData> = entries.iter().map(|entry| entry.data.clone()).collect();
    let block = light_block_from_editor_data(&mut editors)?;
    for (entry, editor) in entries.iter_mut().zip(editors) {
        entry.data = editor;
    }
    Some(block)
}

/// Validates values supplied by an edit without imposing new load-time policy
/// on legacy chunks. Structural list/count checks are performed when the block
/// is rebuilt.
pub fn validate_light_data(data: &Sr2LightData) -> Result<(), VolitionError> {
    let light = &data.data;
    let mut values = Vec::new();
    values.extend_from_slice(&light.rotation);
    values.extend_from_slice(&data.brightness_keyframes);
    values.extend([
        light.color.x,
        light.color.y,
        light.color.z,
        light.unk_0x14,
        light.unk_0x30,
        light.unk_0x34,
        light.unk_0x38,
        light.position.x,
        light.position.y,
        light.position.z,
        light.inner_cone_half_angle,
        light.outer_cone_half_angle,
        light.inner_radius,
        light.outer_radius,
        light.fade_distance,
        light.unk_0x88,
    ]);
    if values.iter().any(|value| !value.is_finite()) {
        return Err(VolitionError::UnexpectedValue {
            desc: "Light edit contains non-finite numeric data",
            got: 0,
        });
    }
    if [light.inner_radius, light.outer_radius, light.fade_distance]
        .into_iter()
        .any(|value| value < 0.0)
    {
        return Err(VolitionError::UnexpectedValue {
            desc: "Light radii and fade distance must be nonnegative",
            got: 0,
        });
    }
    Ok(())
}
