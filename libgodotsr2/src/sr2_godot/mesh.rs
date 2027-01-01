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

fn object_render_layers(wave_killer: bool, has_primary: bool) -> (RenderLayer, RenderLayer) {
    if wave_killer {
        (RenderLayer::WaveKiller, RenderLayer::WaveKiller)
    } else if has_primary {
        (RenderLayer::Common, RenderLayer::Unknown)
    } else {
        (RenderLayer::Common, RenderLayer::Common)
    }
}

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
    pub fn from_sr2(
        data: &ChunkPlacement,
        meshes: &[Sr2Mesh],
        wave_killer: bool,
    ) -> Result<Gd<Self>, VolitionError> {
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

        let (primary_layer, shadow_layer) =
            object_render_layers(wave_killer, mesh.submesh_a.is_some());
        let submeshinst_a = mesh.submesh_a.as_ref().map(|sub| {
            let mut inst = MeshInstance3D::new_alloc();
            inst.set_mesh(sub);
            inst.set_layer_mask(primary_layer.mask());
            inst
        });
        let submeshinst_b = mesh.submesh_b.as_ref().map(|sub| {
            let mut inst = MeshInstance3D::new_alloc();
            inst.set_mesh(sub);
            inst.set_layer_mask(shadow_layer.mask());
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

        let mat_a: Gd<Material> = load("res://assets/materials/mat_wireframe_opaque.tres");
        let mat_selected: Gd<Material> = load("res://assets/materials/mat_selected_overlay.tres");
        let mat_hover: Gd<Material> = load("res://assets/materials/mat_hover_overlay.tres");

        let submesh_a = ordinary.map(|(surfaces, buffer)| build_submesh(surfaces, buffer, &mat_a));
        let submesh_b = shadow.map(|(surfaces, buffer)| build_submesh(surfaces, buffer, &mat_a));

        let pick_shape = match ordinary.or(shadow) {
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

fn is_restart_index(buffer: &ChunkMeshBuffer, index: usize) -> bool {
    buffer.indices.get(index) == Some(&u16::MAX)
}

fn indexed_vertex_position(
    buffer: &ChunkMeshBuffer,
    surface: &Surface,
    index: usize,
) -> Option<Vector> {
    let index = buffer.indices.get(index).copied()?;
    if index == u16::MAX {
        return None;
    }
    let vertex = usize::try_from(surface.start_vertex)
        .ok()?
        .checked_add(index as usize)?;
    vertex_position(buffer, surface.vbuf as usize, vertex)
}

/// Returns whether every index in a surface resolves to a readable vertex or
/// is a triangle-strip restart marker.
pub(crate) fn surface_is_valid(buffer: &ChunkMeshBuffer, surface: &Surface) -> bool {
    let start = surface.start_index as usize;
    let count = surface.num_indices as usize;
    if count == 0 {
        return false;
    }
    let Some(end) = start.checked_add(count) else {
        return false;
    };
    (start..end).all(|index| {
        is_restart_index(buffer, index) || indexed_vertex_position(buffer, surface, index).is_some()
    })
}

fn strip_triangle_indices(start: usize, count: usize, triangle: usize) -> Option<[usize; 3]> {
    let end = start.checked_add(count)?;
    let a = start.checked_add(triangle)?;
    let b = a.checked_add(1)?;
    let c = a.checked_add(2)?;
    if c >= end {
        return None;
    }
    // The SR2-to-Godot position conversion mirrors an axis, so reverse the
    // strip winding when emitting Godot triangles.
    Some(if triangle % 2 == 0 {
        [a, c, b]
    } else {
        [a, b, c]
    })
}

fn for_each_strip_triangle(
    buffer: &ChunkMeshBuffer,
    surface: &Surface,
    start: usize,
    count: usize,
    callback: &mut impl FnMut([Vector; 3]),
) {
    for triangle in 0..count.saturating_sub(2) {
        let Some([ia, ib, ic]) = strip_triangle_indices(start, count, triangle) else {
            continue;
        };
        let (Some(a), Some(b), Some(c)) = (
            indexed_vertex_position(buffer, surface, ia),
            indexed_vertex_position(buffer, surface, ib),
            indexed_vertex_position(buffer, surface, ic),
        ) else {
            continue;
        };
        if a == b || b == c || a == c {
            continue;
        }
        callback([a, b, c]);
    }
}

fn for_each_triangle(
    surfaces: &[Surface],
    buffer: &ChunkMeshBuffer,
    mut callback: impl FnMut([Vector; 3]),
) {
    for surface in surfaces {
        let start = surface.start_index as usize;
        let count = surface.num_indices as usize;
        let Some(end) = start.checked_add(count) else {
            continue;
        };
        let mut strip_start = start;
        for index in start..end {
            if is_restart_index(buffer, index) {
                for_each_strip_triangle(
                    buffer,
                    surface,
                    strip_start,
                    index - strip_start,
                    &mut callback,
                );
                strip_start = index + 1;
            }
        }
        for_each_strip_triangle(
            buffer,
            surface,
            strip_start,
            end - strip_start,
            &mut callback,
        );
    }
}

fn build_collision_faces(surfaces: &[Surface], buffer: &ChunkMeshBuffer) -> PackedVector3Array {
    let mut faces = PackedVector3Array::new();
    for_each_triangle(surfaces, buffer, |positions| {
        for position in positions {
            faces.push(sr2_vec_to_godot(&position));
        }
    });
    faces
}

fn build_submesh(
    surfaces: &[Surface],
    buffer: &ChunkMeshBuffer,
    mat: &Gd<Material>,
) -> Gd<ArrayMesh> {
    let mut mesh = ArrayMesh::new_gd();

    for surface in surfaces {
        let mut st = SurfaceTool::new_gd();
        st.begin(PrimitiveType::TRIANGLES);
        let mut added = false;
        for_each_triangle(std::slice::from_ref(surface), buffer, |positions| {
            for position in positions {
                st.add_vertex(sr2_vec_to_godot(&position));
            }
            added = true;
        });

        if added {
            st.set_material(mat);
            mesh = st.commit_ex().existing(&mesh).done().unwrap();
        }
    }

    mesh
}

#[cfg(test)]
mod tests {
    use super::{
        for_each_triangle, object_render_layers, strip_triangle_indices, surface_is_valid,
    };
    use crate::sr2_godot::RenderLayer;
    use v_types::{ChunkMeshBuffer, IndexBuffer, MeshBufferType, Surface, Vector, VertexBuffer};

    #[test]
    fn wave_killer_meshes_use_the_dedicated_layer() {
        assert_eq!(
            object_render_layers(true, false),
            (RenderLayer::WaveKiller, RenderLayer::WaveKiller)
        );
        assert_eq!(
            object_render_layers(true, true),
            (RenderLayer::WaveKiller, RenderLayer::WaveKiller)
        );
        assert_eq!(
            object_render_layers(false, true),
            (RenderLayer::Common, RenderLayer::Unknown)
        );
        assert_eq!(
            object_render_layers(false, false),
            (RenderLayer::Common, RenderLayer::Common)
        );
    }

    #[test]
    fn triangle_strip_expansion_handles_winding_restarts_and_degenerates() {
        assert_eq!(strip_triangle_indices(5, 4, 0), Some([5, 7, 6]));
        assert_eq!(strip_triangle_indices(5, 4, 1), Some([6, 7, 8]));
        assert_eq!(strip_triangle_indices(5, 4, 2), None);

        let positions = [
            Vector {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            Vector {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            Vector {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            Vector {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            Vector {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        ];
        let mut vertex_data = Vec::new();
        for position in &positions {
            vertex_data.extend_from_slice(&position.to_bytes());
        }
        let buffer = ChunkMeshBuffer {
            header: IndexBuffer {
                mesh_type: MeshBufferType::Cpu as i16,
                num_vertex_buffers: 1,
                num_indices: 9,
                runtime_08: -1,
                runtime_0c: -1,
                runtime_10: 0,
            },
            vertex_headers: vec![VertexBuffer {
                attributes: 0,
                num_uv_channels: 0,
                stride: 12,
                num_vertices: positions.len() as u32,
                ptr_render_data: -1,
                unk_0c: 0,
            }],
            vertex_data,
            indices: vec![0, 1, 2, 2, u16::MAX, 0, 1, 2, 3],
        };
        let surface = Surface {
            vbuf: 0,
            start_index: 0,
            start_vertex: 1,
            num_indices: 9,
            material: 0,
        };
        let mut triangles = Vec::new();
        for_each_triangle(std::slice::from_ref(&surface), &buffer, |triangle| {
            triangles.push(triangle);
        });

        assert!(surface_is_valid(&buffer, &surface));
        assert_eq!(triangles.len(), 3);
        assert_eq!(triangles[0], [positions[1], positions[3], positions[2]]);
        assert_eq!(triangles[1], [positions[1], positions[3], positions[2]]);
        assert_eq!(triangles[2], [positions[2], positions[3], positions[4]]);
    }
}
