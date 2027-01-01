// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: 2025 sevonj
/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */

use godot::prelude::*;

use godot::classes::{Material, MeshInstance3D};
use v_types::{util::read_u32_le, Vector, VolitionError};

use super::RenderLayer;

use super::aabb::build_bbox_mesh;
use super::{sr2_aabb_to_godot, Sr2MeshInstance};

const OBJECT_RECORD_SIZE: usize = 0x50;
const WAVE_KILLER_FLAG: u32 = 0x10;

#[derive(Debug, Clone)]
pub struct ChunkObject {
    pub cull_box_min: Vector,
    pub cull_box_max: Vector,
    pub idx_mesh_inst: u32,
    pub flags34: u32,
    pub name: String,
}

fn buffer_too_small(need: usize, avail: usize) -> VolitionError {
    VolitionError::BufferTooSmall {
        for_what: "Chunk object records",
        need,
        avail,
    }
}

pub fn parse_objects(data: &[u8], count: usize) -> Result<Vec<ChunkObject>, VolitionError> {
    let mut objects = Vec::with_capacity(count);
    let mut offset = 0_usize;

    for _ in 0..count {
        let end = offset
            .checked_add(OBJECT_RECORD_SIZE)
            .ok_or_else(|| buffer_too_small(usize::MAX, data.len()))?;
        let record = data
            .get(offset..end)
            .ok_or_else(|| buffer_too_small(end, data.len()))?;
        objects.push(ChunkObject {
            cull_box_min: Vector::from_bytes(record)?,
            cull_box_max: Vector::from_bytes(&record[0x10..])?,
            idx_mesh_inst: read_u32_le(record, 0x40),
            flags34: read_u32_le(record, 0x34),
            name: String::new(),
        });
        offset = end;
    }

    for object in &mut objects {
        let tail = data
            .get(offset..)
            .ok_or_else(|| buffer_too_small(offset, data.len()))?;
        let name_len = tail
            .iter()
            .position(|byte| *byte == 0)
            .ok_or(VolitionError::CStringRanOutOfBytes(tail.len()))?;
        object.name = String::from_utf8_lossy(&tail[..name_len]).into_owned();
        offset += name_len + 1;
    }

    Ok(objects)
}

impl ChunkObject {
    pub fn is_wave_killer(&self) -> bool {
        if self.flags34 & WAVE_KILLER_FLAG != 0 {
            return true;
        }
        let name = self.name.to_ascii_lowercase();
        name.starts_with("wtr_wavekiller") || name.starts_with("wavkiller")
    }
}

#[derive(Debug, GodotClass)]
#[class(no_init, base=Node)]
pub struct Sr2Object {
    data: ChunkObject,

    mesh_inst: Gd<Sr2MeshInstance>,
    cull_bbox: Gd<MeshInstance3D>,
    cull_bbox_mat: Gd<Material>,
    bbox_selected: bool,
    //cull_bbox_mat_selected: Gd<Material>,
    base: Base<Node>,
}

#[godot_api]
impl INode for Sr2Object {
    fn ready(&mut self) {
        self.setup_node();
    }
}

impl Sr2Object {
    pub fn name(&self) -> &str {
        &self.data.name
    }

    pub fn focus_position(&self) -> Vector3 {
        self.mesh_inst.get_global_position()
    }

    pub fn mesh_instance(&self) -> Gd<Sr2MeshInstance> {
        self.mesh_inst.clone()
    }

    pub fn is_selectable_visible(&self, camera_mask: u32) -> bool {
        self.mesh_inst.bind().is_selectable_visible(camera_mask)
    }

    pub fn set_selected(&mut self, selected: bool) {
        self.mesh_inst.bind_mut().set_selected(selected);
    }

    pub fn set_bbox_selected(&mut self, selected: bool) {
        self.bbox_selected = selected;
        let mut cull_bbox = self.cull_bbox.clone();
        cull_bbox.set_layer_mask(if selected {
            RenderLayer::SelectedBBox.mask()
        } else {
            RenderLayer::BBox.mask()
        });
    }

    pub fn set_hovered(&mut self, hovered: bool) {
        self.mesh_inst.bind_mut().set_hovered(hovered);
    }

    pub fn from_sr2(data: ChunkObject, mesh_inst: Gd<Sr2MeshInstance>) -> Gd<Self> {
        Gd::from_init_fn(|base| Sr2Object {
            data,
            mesh_inst,
            cull_bbox: MeshInstance3D::new_alloc(),
            cull_bbox_mat: load("res://assets/materials/mat_gizmo_bbox.tres"),
            bbox_selected: false,
            //cull_bbox_mat_selected: load("res://assets/materials/mat_gizmo_bbox.tres"),
            base,
        })
    }

    fn setup_node(&mut self) {
        let mut cull_bbox = self.cull_bbox.clone();
        let (cullbox_min, cullbox_max) =
            sr2_aabb_to_godot(&self.data.cull_box_min, &self.data.cull_box_max);
        cull_bbox.set_mesh(&build_bbox_mesh(cullbox_min, cullbox_max));
        cull_bbox.set_material_override(&self.cull_bbox_mat);
        cull_bbox.set_layer_mask(if self.bbox_selected {
            RenderLayer::SelectedBBox.mask()
        } else {
            RenderLayer::BBox.mask()
        });
        cull_bbox.set_name("cull_bbox");
        self.base_mut().add_child(&cull_bbox);

        let mut mesh = self.mesh_inst.clone();
        mesh.set_name("mesh");
        self.base_mut().add_child(&mesh);

        let name = self.data.name.clone();
        self.base_mut().set_name(&name);
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_objects, OBJECT_RECORD_SIZE};

    fn object_record(flags34: u32) -> [u8; OBJECT_RECORD_SIZE] {
        let mut record = [0; OBJECT_RECORD_SIZE];
        record[0x34..0x38].copy_from_slice(&flags34.to_le_bytes());
        record
    }

    #[test]
    fn wave_killer_flag_and_name_fallback_are_detected() {
        let entries = [
            (0x10, "ordinary"),
            (0, "Wtr_WaveKiller01"),
            (0, "wAvKiLlEr02"),
            (0x08, "water_plane"),
        ];
        let mut data = Vec::new();
        for &(flags34, _) in &entries {
            data.extend_from_slice(&object_record(flags34));
        }
        for &(_, name) in &entries {
            data.extend_from_slice(name.as_bytes());
            data.push(0);
        }

        let objects = parse_objects(&data, entries.len()).unwrap();
        assert!(objects[0].is_wave_killer());
        assert_eq!(objects[0].flags34, 0x10);
        assert!(objects[1].is_wave_killer());
        assert!(objects[2].is_wave_killer());
        assert!(!objects[3].is_wave_killer());
        assert_eq!(objects[3].flags34, 0x08);
    }
}
