// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: 2025 sevonj
/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */

use godot::prelude::*;

use godot::classes::{
    mesh::PrimitiveType, ArrayMesh, IMeshInstance3D, Material, MeshInstance3D, SurfaceTool,
};
use v_types::{util::read_u32_le, Vector, VolitionError};

use crate::editor::RenderLayer;

use super::sr2_vec_to_godot;

#[derive(Debug, GodotClass)]
#[class(no_init, base=MeshInstance3D)]
pub struct WorldCollision {
    base: Base<MeshInstance3D>,
}

#[godot_api]
impl IMeshInstance3D for WorldCollision {
    fn ready(&mut self) {
        self.base_mut()
            .set_layer_mask(RenderLayer::Collisions.mask());
    }
}

impl WorldCollision {
    pub fn from_bytes(data: &[u8]) -> Result<Gd<Self>, VolitionError> {
        if data.len() < 4 {
            return Err(VolitionError::BufferTooSmall {
                for_what: "Collision::num_vertices",
                need: 4,
                avail: data.len(),
            });
        }

        let count = read_u32_le(data, 0) as usize;
        let needed = count
            .checked_mul(Vector::SIZE)
            .and_then(|size| size.checked_add(4))
            .ok_or(VolitionError::BufferTooSmall {
                for_what: "Collision::vertices",
                need: usize::MAX,
                avail: data.len(),
            })?;
        if needed > data.len() {
            return Err(VolitionError::BufferTooSmall {
                for_what: "Collision::vertices",
                need: needed,
                avail: data.len(),
            });
        }

        let mut vertices = Vec::with_capacity(count);
        for index in 0..count {
            let offset = 4 + index * Vector::SIZE;
            vertices.push(Vector::from_bytes(&data[offset..offset + Vector::SIZE])?);
        }
        Ok(Self::from_sr2(&vertices))
    }

    pub fn from_sr2(vertex_buffer: &[Vector]) -> Gd<Self> {
        let vertex_buffer: Vec<Vector3> = vertex_buffer.iter().map(sr2_vec_to_godot).collect();

        let mut this = Gd::from_init_fn(|base| Self { base });

        if !vertex_buffer.is_empty() {
            let mesh = this.bind().build_mesh(&vertex_buffer);
            this.set_mesh(&mesh);
        }

        this
    }

    fn build_mesh(&self, vertex_buffer: &[Vector3]) -> Gd<ArrayMesh> {
        let mut st = SurfaceTool::new_gd();
        st.begin(PrimitiveType::POINTS);

        for vertex in vertex_buffer {
            st.add_vertex(*vertex);
        }

        let material: Gd<Material> = load("res://assets/materials/mat_wireframe_vcol.tres");
        st.set_material(&material);

        st.commit().unwrap()
    }
}
