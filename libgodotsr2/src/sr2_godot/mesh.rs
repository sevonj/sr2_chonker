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
use v_types::{
    ChunkMesh, ChunkMeshBuffer, ChunkPlacement, MeshBufferType, MeshHeader, Surface, Vector,
    VolitionError,
};

use super::RenderLayer;

use super::{selectable_visibility, sr2_vec_to_godot, sr2_xform_to_godot};

pub const OBJECT_PICK_COLLISION_LAYER: u32 = 1 << 20;

/// Resolves the mesh buffer selected by a mesh header's `ptr_08` field.
pub(crate) fn buffer_for_header<'a>(
    buffers: &'a [ChunkMeshBuffer],
    header: Option<&MeshHeader>,
) -> Option<(usize, &'a ChunkMeshBuffer)> {
    let index = usize::try_from(header?.ptr_08).ok()?;
    buffers.get(index).map(|buffer| (index, buffer))
}

#[derive(Debug, GodotClass)]
#[class(no_init, base=Node3D)]
pub struct Sr2MeshInstance {
    data: ChunkPlacement,

    submeshinst_a: Option<Gd<MeshInstance3D>>,
    submeshinst_b: Option<Gd<MeshInstance3D>>,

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
    pub fn from_sr2(data: &ChunkPlacement, meshes: &[Sr2Mesh]) -> Result<Gd<Self>, VolitionError> {
        let mesh_index =
            usize::try_from(data.render_model).map_err(|_| VolitionError::UnexpectedValue {
                desc: "Object render model index is negative",
                got: data.render_model,
            })?;
        let mesh = meshes
            .get(mesh_index)
            .ok_or(VolitionError::UnexpectedValue {
                desc: "Object render model index is out of range",
                got: data.render_model,
            })?;
        let pick_shape = mesh.pick_shape.clone();
        let selected_material = mesh.selected_material.clone();
        let hover_material = mesh.hover_material.clone();

        let submeshinst_a = mesh.submesh_a.as_ref().map(|sub| {
            let mut inst = MeshInstance3D::new_alloc();
            inst.set_mesh(sub);
            if mesh.submesh_b.is_some() {
                inst.set_layer_mask(RenderLayer::Unknown.mask());
            } else {
                inst.set_layer_mask(RenderLayer::Common.mask());
            }
            inst
        });
        let submeshinst_b = mesh.submesh_b.as_ref().map(|sub| {
            let mut inst = MeshInstance3D::new_alloc();
            inst.set_mesh(sub);
            inst.set_layer_mask(RenderLayer::Unknown.mask());
            inst
        });

        Ok(Gd::from_init_fn(|base| Self {
            data: data.clone(),
            submeshinst_a,
            submeshinst_b,
            pick_shape,
            selected_material: Some(selected_material),
            hover_material: Some(hover_material),
            selected: false,
            hovered: false,
            base,
        }))
    }

    pub fn is_selectable_visible(&self, camera_mask: u32) -> bool {
        if !self.base().is_visible_in_tree() {
            return false;
        }
        [self.submeshinst_a.clone(), self.submeshinst_b.clone()]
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
    submesh_a: Option<Gd<ArrayMesh>>,
    submesh_b: Option<Gd<ArrayMesh>>,
    pick_shape: Option<Gd<ConcavePolygonShape3D>>,
    selected_material: Gd<Material>,
    hover_material: Gd<Material>,
}

fn buffer_mapping_error(header: Option<&MeshHeader>, shadow: bool) -> VolitionError {
    VolitionError::UnexpectedValue {
        desc: if shadow {
            "Shadow mesh has no valid vertex/index buffer"
        } else {
            "Mesh has no valid vertex/index buffer"
        },
        got: header.map_or(-1, |header| header.ptr_08),
    }
}

pub(crate) fn validate_mesh(
    mesh: &ChunkMesh,
    buffers: &[ChunkMeshBuffer],
) -> Result<(), VolitionError> {
    for (shadow, surfaces, header) in [
        (false, &mesh.mesh_surfaces, &mesh.mesh_header),
        (true, &mesh.shadow_mesh_surfaces, &mesh.shadow_mesh_header),
    ] {
        let Some(surfaces) = surfaces else {
            continue;
        };
        if surfaces.is_empty() {
            continue;
        }
        let Some((buffer_index, buffer)) = buffer_for_header(buffers, header.as_ref()) else {
            return Err(buffer_mapping_error(header.as_ref(), shadow));
        };
        if buffer.vertex_data.is_empty() || buffer.indices.is_empty() {
            let desc = if buffer.header.mesh_type == MeshBufferType::Gpu as i16 {
                "Mesh buffer has no vertex/index data; provide the matching .g_chunk_pc companion"
            } else {
                "Mesh buffer has no vertex/index data; provide the matching CPU chunk data"
            };
            return Err(VolitionError::UnexpectedValue {
                desc,
                got: i32::try_from(buffer_index).unwrap_or(i32::MAX),
            });
        }
        for surface in surfaces {
            if (!shadow && surface.num_indices < 3) || !surface_is_valid(buffer, surface) {
                return Err(VolitionError::UnexpectedValue {
                    desc: "Mesh surface references invalid vertex/index data",
                    got: i32::try_from(buffer_index).unwrap_or(i32::MAX),
                });
            }
        }
    }
    Ok(())
}

impl Sr2Mesh {
    pub fn from_sr2(mesh: &ChunkMesh, buffers: &[ChunkMeshBuffer]) -> Result<Self, VolitionError> {
        validate_mesh(mesh, buffers)?;

        let ordinary = mesh.mesh_surfaces.as_ref().and_then(|surfaces| {
            buffer_for_header(buffers, mesh.mesh_header.as_ref())
                .map(|(_, buffer)| (surfaces, buffer))
        });
        let shadow = mesh.shadow_mesh_surfaces.as_ref().and_then(|surfaces| {
            buffer_for_header(buffers, mesh.shadow_mesh_header.as_ref())
                .map(|(_, buffer)| (surfaces, buffer))
        });
        if (mesh.mesh_surfaces.is_some() && ordinary.is_none())
            || (mesh.shadow_mesh_surfaces.is_some() && shadow.is_none())
        {
            return Err(VolitionError::UnexpectedValue {
                desc: "Mesh surface buffer mapping is invalid",
                got: -1,
            });
        }

        let mat_b: Gd<Material> = load("res://assets/materials/mat_debug_yellow.tres");
        let mat_selected: Gd<Material> = load("res://assets/materials/mat_selected_overlay.tres");
        let mat_hover: Gd<Material> = load("res://assets/materials/mat_hover_overlay.tres");

        let submesh_a = ordinary.map(|(surfaces, buffer)| {
            if mesh.shadow_mesh_surfaces.is_none() {
                let mat_a: Gd<Material> = load("res://assets/materials/mat_wireframe_opaque.tres");
                build_submesh(surfaces, buffer, &mat_a)
            } else {
                let mat_a_alt: Gd<Material> = load("res://assets/materials/mat_debug_pink.tres");
                build_pointcloud(surfaces, buffer, &mat_a_alt)
            }
        });

        let submesh_b = shadow.map(|(surfaces, buffer)| build_pointcloud(surfaces, buffer, &mat_b));

        let pick_shape = match ordinary {
            Some((surfaces, buffer)) => {
                let faces = build_collision_faces(surfaces, buffer);
                if faces.is_empty() || faces.len() % 3 != 0 {
                    return Err(VolitionError::UnexpectedValue {
                        desc: "Mesh collision geometry is empty or malformed",
                        got: -1,
                    });
                }
                let mut shape = ConcavePolygonShape3D::new_gd();
                shape.set_faces(&faces);
                shape.set_backface_collision_enabled(true);
                Some(shape)
            }
            None => None,
        };

        Ok(Self {
            submesh_a,
            submesh_b,
            pick_shape,
            selected_material: mat_selected,
            hover_material: mat_hover,
        })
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
