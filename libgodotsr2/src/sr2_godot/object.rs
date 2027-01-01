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

use crate::editor::RenderLayer;

use super::aabb::build_bbox_mesh;
use super::{selectable_visibility, sr2_aabb_to_godot, Sr2MeshInstance};

const OBJECT_RECORD_SIZE: usize = 0x50;

#[derive(Debug, Clone)]
pub struct ChunkObject {
    pub cull_box_min: Vector,
    pub cull_box_max: Vector,
    pub idx_mesh_inst: u32,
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
        let mesh = self.mesh_inst.clone();
        if !mesh.is_visible_in_tree() {
            return false;
        }
        let mesh = mesh.bind();
        [mesh.submeshinst_a.clone(), mesh.submeshinst_b.clone()]
            .into_iter()
            .flatten()
            .any(|instance| {
                selectable_visibility(
                    instance.is_visible_in_tree(),
                    instance.get_layer_mask(),
                    camera_mask,
                )
            })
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
