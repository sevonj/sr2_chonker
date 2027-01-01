// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: 2025 sevonj
/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */

use godot::{
    classes::{
        mesh::PrimitiveType, ArrayMesh, CollisionShape3D, ConcavePolygonShape3D, Material,
        MeshInstance3D, StaticBody3D, SurfaceTool,
    },
    prelude::*,
};
use v_types::{ChunkMesh, ChunkMeshBuffer, ChunkPlacement, Surface, Vector};

use crate::editor::RenderLayer;

use super::{sr2_vec_to_godot, sr2_xform_to_godot};

pub const OBJECT_PICK_COLLISION_LAYER: u32 = 1 << 20;

#[derive(Debug, GodotClass)]
#[class(no_init, base=Node3D)]
pub struct Sr2MeshInstance {
    pub data: ChunkPlacement,

    pub submeshinst_a: Option<Gd<MeshInstance3D>>,
    pub submeshinst_b: Option<Gd<MeshInstance3D>>,

    pick_shape: Option<Gd<ConcavePolygonShape3D>>,
    selected_material: Option<Gd<Material>>,
    hover_material: Option<Gd<Material>>,
    selected: bool,
    hovered: bool,

    base: Base<Node3D>,
}

#[godot_api]
impl INode3D for Sr2MeshInstance {
    fn ready(&mut self) {
        self.setup_node();
    }
}

impl Sr2MeshInstance {
    pub fn from_sr2(data: &ChunkPlacement, meshes: &[Sr2Mesh]) -> Gd<Self> {
        let mesh = usize::try_from(data.render_model)
            .ok()
            .and_then(|index| meshes.get(index));
        let pick_shape = mesh.and_then(|mesh| mesh.pick_shape.clone());
        let selected_material = mesh.map(|mesh| mesh.selected_material.clone());
        let hover_material = mesh.map(|mesh| mesh.hover_material.clone());

        let (submeshinst_a, submeshinst_b) = match mesh {
            Some(mesh) => (
                mesh.submesh_a.as_ref().map(|sub| {
                    let mut inst = MeshInstance3D::new_alloc();
                    inst.set_mesh(sub);
                    if mesh.submesh_b.is_some() {
                        inst.set_layer_mask(RenderLayer::Unknown.mask());
                    } else {
                        inst.set_layer_mask(RenderLayer::Common.mask());
                    }
                    inst
                }),
                mesh.submesh_b.as_ref().map(|sub| {
                    let mut inst = MeshInstance3D::new_alloc();
                    inst.set_mesh(sub);
                    inst.set_layer_mask(RenderLayer::Unknown.mask());
                    inst
                }),
            ),
            None => (None, None),
        };

        Gd::from_init_fn(|base| Self {
            data: data.clone(),
            submeshinst_a,
            submeshinst_b,
            pick_shape,
            selected_material,
            hover_material,
            selected: false,
            hovered: false,
            base,
        })
    }

    pub fn set_selected(&mut self, selected: bool) {
        self.selected = selected;
        self.update_overlay();
    }

    pub fn set_hovered(&mut self, hovered: bool) {
        self.hovered = hovered;
        self.update_overlay();
    }

    fn update_overlay(&mut self) {
        let overlay = if self.selected {
            self.selected_material.clone()
        } else if self.hovered {
            self.hover_material.clone()
        } else {
            None
        };
        for inst in self
            .submeshinst_a
            .iter_mut()
            .chain(self.submeshinst_b.iter_mut())
        {
            inst.set_material_overlay(overlay.as_ref());
        }
    }

    fn setup_node(&mut self) {
        if let Some(mut inst) = self.submeshinst_a.clone() {
            inst.set_name("submeshinst_a");
            self.base_mut().add_child(&inst);
        }
        if let Some(mut inst) = self.submeshinst_b.clone() {
            inst.set_name("submeshinst_b");
            self.base_mut().add_child(&inst);
        }

        let position = sr2_vec_to_godot(&self.data.position);
        let basis = sr2_xform_to_godot(&self.data);

        self.base_mut().set_position(position);
        self.base_mut().set_basis(basis);

        if let Some(shape) = self.pick_shape.clone() {
            let mut collision = CollisionShape3D::new_alloc();
            collision.set_name("collision");
            collision.set_shape(&shape);

            let mut body = StaticBody3D::new_alloc();
            body.set_name("object_picker");
            body.set_collision_layer(OBJECT_PICK_COLLISION_LAYER);
            body.set_collision_mask(0);
            body.add_child(&collision);
            self.base_mut().add_child(&body);
        }
    }
}

#[derive(Debug)]
pub struct Sr2Mesh {
    pub submesh_a: Option<Gd<ArrayMesh>>,
    pub submesh_b: Option<Gd<ArrayMesh>>,
    pub pick_shape: Option<Gd<ConcavePolygonShape3D>>,
    selected_material: Gd<Material>,
    hover_material: Gd<Material>,
}

impl Sr2Mesh {
    pub fn from_sr2(mesh: &ChunkMesh, buffer: &ChunkMeshBuffer) -> Self {
        let mat_b: Gd<Material> = load("res://assets/materials/mat_debug_yellow.tres");
        let mat_selected: Gd<Material> = load("res://assets/materials/mat_selected_overlay.tres");
        let mat_hover: Gd<Material> = load("res://assets/materials/mat_hover_overlay.tres");

        let submesh_a = mesh.mesh_surfaces.as_ref().map(|surfaces| {
            if mesh.shadow_mesh_surfaces.is_none() {
                let mat_a: Gd<Material> = load("res://assets/materials/mat_wireframe_opaque.tres");
                build_submesh(surfaces, buffer, &mat_a)
            } else {
                let mat_a_alt: Gd<Material> = load("res://assets/materials/mat_debug_pink.tres");
                build_pointcloud(surfaces, buffer, &mat_a_alt)
            }
        });

        let submesh_b = mesh
            .shadow_mesh_surfaces
            .as_ref()
            .map(|surfaces| build_pointcloud(surfaces, buffer, &mat_b));

        let pick_shape = mesh.mesh_surfaces.as_ref().and_then(|surfaces| {
            let faces = build_collision_faces(surfaces, buffer);
            if faces.is_empty() || faces.len() % 3 != 0 {
                return None;
            }
            let mut shape = ConcavePolygonShape3D::new_gd();
            shape.set_faces(&faces);
            shape.set_backface_collision_enabled(true);
            Some(shape)
        });

        Self {
            submesh_a,
            submesh_b,
            pick_shape,
            selected_material: mat_selected,
            hover_material: mat_hover,
        }
    }
}

fn vertex_buffer_data(buffer: &ChunkMeshBuffer, index: usize) -> Option<(&[u8], usize)> {
    let header = buffer.vertex_headers.get(index)?;
    let stride = usize::from(header.stride);
    let len = usize::try_from(header.num_vertices)
        .ok()?
        .checked_mul(stride)?;
    let start = buffer
        .vertex_headers
        .iter()
        .take(index)
        .try_fold(0_usize, |offset, header| {
            let len = usize::try_from(header.num_vertices)
                .ok()?
                .checked_mul(usize::from(header.stride))?;
            offset.checked_add(len)
        })?;
    let end = start.checked_add(len)?;
    Some((buffer.vertex_data.get(start..end)?, stride))
}

fn vertex_position(buffer: &ChunkMeshBuffer, vbuf: usize, vertex: usize) -> Option<Vector> {
    let (data, stride) = vertex_buffer_data(buffer, vbuf)?;
    let offset = vertex.checked_mul(stride)?;
    Vector::from_bytes(data.get(offset..)?).ok()
}

fn indexed_vertex_position(
    buffer: &ChunkMeshBuffer,
    surface: &Surface,
    index: usize,
) -> Option<Vector> {
    let index = buffer.indices.get(index).copied()?;
    let vertex = usize::try_from(surface.start_vertex)
        .ok()?
        .checked_add(index as usize)?;
    vertex_position(buffer, surface.vbuf as usize, vertex)
}

/// Returns whether every index in a surface resolves to a readable vertex.
pub(crate) fn surface_is_valid(buffer: &ChunkMeshBuffer, surface: &Surface) -> bool {
    let start = surface.start_index as usize;
    let count = surface.num_indices as usize;
    if count == 0 {
        return false;
    }
    let Some(end) = start.checked_add(count) else {
        return false;
    };
    (start..end).all(|index| indexed_vertex_position(buffer, surface, index).is_some())
}

fn add_indexed_vertex(
    st: &mut Gd<SurfaceTool>,
    buffer: &ChunkMeshBuffer,
    surface: &Surface,
    index: usize,
) -> bool {
    let Some(position) = indexed_vertex_position(buffer, surface, index) else {
        return false;
    };
    st.add_vertex(sr2_vec_to_godot(&position));
    true
}

fn build_collision_faces(surfaces: &[Surface], buffer: &ChunkMeshBuffer) -> PackedVector3Array {
    let mut faces = PackedVector3Array::new();

    for surface in surfaces {
        let start = surface.start_index as usize;
        let count = surface.num_indices as usize;
        let Some(end) = start.checked_add(count) else {
            continue;
        };
        if count < 3 {
            continue;
        }

        // Expand tristrip
        for index in start..end - 2 {
            let (Some(a), Some(b), Some(c)) = (
                indexed_vertex_position(buffer, surface, index),
                indexed_vertex_position(buffer, surface, index + 1),
                indexed_vertex_position(buffer, surface, index + 2),
            ) else {
                continue;
            };
            faces.push(sr2_vec_to_godot(&a));
            faces.push(sr2_vec_to_godot(&b));
            faces.push(sr2_vec_to_godot(&c));
        }
    }

    faces
}

fn build_submesh(
    surfaces: &[Surface],
    buffer: &ChunkMeshBuffer,
    mat: &Gd<Material>,
) -> Gd<ArrayMesh> {
    let mut st = SurfaceTool::new_gd();
    st.begin(PrimitiveType::TRIANGLES);

    let mut mesh = ArrayMesh::new_gd();

    for surface in surfaces {
        let start = surface.start_index as usize;
        let count = surface.num_indices as usize;
        let Some(end) = start.checked_add(count) else {
            continue;
        };
        if count < 2 {
            continue;
        }

        let mut added = false;
        for index in start..end - 2 {
            for offset in 0..3 {
                added |= add_indexed_vertex(&mut st, buffer, surface, index + offset);
            }
        }

        if added {
            st.set_material(mat);
            mesh = st.commit_ex().existing(&mesh).done().unwrap();
        }
    }

    mesh
}

fn build_pointcloud(
    surfaces: &[Surface],
    buffer: &ChunkMeshBuffer,
    mat: &Gd<Material>,
) -> Gd<ArrayMesh> {
    let mut st = SurfaceTool::new_gd();
    st.begin(PrimitiveType::POINTS);

    let mut mesh = ArrayMesh::new_gd();

    for surface in surfaces {
        let start = surface.start_index as usize;
        let count = surface.num_indices as usize;
        let Some(end) = start.checked_add(count) else {
            continue;
        };

        let mut added = false;
        for index in start..end {
            added |= add_indexed_vertex(&mut st, buffer, surface, index);
        }

        if added {
            st.set_material(mat);
            mesh = st.commit_ex().existing(&mesh).done().unwrap();
        }
    }

    mesh
}
