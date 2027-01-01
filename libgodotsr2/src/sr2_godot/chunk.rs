// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: 2025 sevonj
/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */

use godot::prelude::*;
use std::{
    fs::File,
    io::{BufReader, Read, Seek},
    path::{Path, PathBuf},
};

use godot::classes::{Material, MeshInstance3D, Texture2D};
use v_types::{ChunkMeshBuffer, MeshBufferType, VolitionError};

use super::RenderLayer;

use super::document::{ChunkDocument, ChunkPaths};
use super::light_model::{LightId, LightParamsClipboard, Sr2LightData};
use super::transform::{
    copy_light_params_to_target, godot_vec_to_sr2, sr2_vec_to_godot, transform_light_data_to_parent,
};
use super::{aabb::build_bbox_mesh, Sr2Light, Sr2Mesh, Sr2MeshInstance, Sr2Object, WorldCollision};

fn object_placement<'a>(
    geometry: &'a v_types::ChunkGeometry,
    object: &super::object::ChunkObject,
) -> Result<&'a v_types::ChunkPlacement, VolitionError> {
    geometry
        .placements
        .get(object.idx_mesh_inst as usize)
        .ok_or(VolitionError::UnexpectedValue {
            desc: "Object placement index is out of range",
            got: i32::try_from(object.idx_mesh_inst).unwrap_or(i32::MAX),
        })
}

fn missing_light(id: LightId) -> VolitionError {
    VolitionError::UnexpectedValue {
        desc: "Light ID does not exist",
        got: i32::try_from(id).unwrap_or(i32::MAX),
    }
}

fn invalid_edit(desc: &'static str) -> VolitionError {
    VolitionError::UnexpectedValue { desc, got: 0 }
}

/// Godot scene facade for a [`ChunkDocument`]. Raw data and parsed geometry are
/// owned by the document; scene vectors are derived views of its canonical entries.
#[derive(Debug, GodotClass)]
#[class(no_init, base=Node)]
pub struct Chunk {
    document: ChunkDocument,

    chunk_bbox: Gd<MeshInstance3D>,
    world_collision: Gd<WorldCollision>,
    meshes: Vec<Sr2Mesh>,
    objects: Vec<Gd<Sr2Object>>,
    lights: Vec<Gd<Sr2Light>>,
    objects_parent: Gd<Node>,
    lights_parent: Gd<Node>,

    base: Base<Node>,
}

#[godot_api]
impl INode for Chunk {
    fn ready(&mut self) {
        let chunk_bbox_mat: Gd<Material> = load("res://assets/materials/mat_gizmo_chunk_bbox.tres");

        let mut chunk_bbox = self.chunk_bbox.clone();
        chunk_bbox.set_material_override(&chunk_bbox_mat);
        chunk_bbox.set_name("chunk_bbox");
        self.base_mut().add_child(&chunk_bbox);

        let mut objects_parent = self.objects_parent.clone();
        objects_parent.set_name("objects");
        self.base_mut().add_child(&objects_parent);

        let mut lights_parent = self.lights_parent.clone();
        lights_parent.set_name("lights");
        self.base_mut().add_child(&lights_parent);

        for obj in self.objects.clone() {
            if obj.get_parent().is_some() {
                continue;
            }
            objects_parent.add_child(&obj);
        }
        for light in self.lights.clone() {
            if light.get_parent().is_some() {
                continue;
            }
            let position = light.get_position();
            self.place_light(light, position);
        }
        let world_collision = self.world_collision.clone();
        self.base_mut().add_child(&world_collision);
    }
}

#[godot_api]
impl Chunk {
    #[signal]
    fn lights_changed();

    #[signal]
    fn document_changed();

    #[func]
    fn emit_lights_changed(&mut self) {
        self.base_mut().emit_signal("lights_changed", &[]);
    }

    #[func]
    fn emit_document_changed(&mut self) {
        self.base_mut().emit_signal("document_changed", &[]);
    }
}

impl Chunk {
    pub fn new<P: Into<PathBuf>>(filepath: P) -> Result<Gd<Self>, VolitionError> {
        let ChunkPaths {
            cpu: cpu_path,
            companions,
        } = ChunkPaths::new(filepath.into())?;
        let gpu_path = &companions[0];

        let bytes = std::fs::read(&cpu_path)?;
        let data = v_types::Chunk::from_bytes(&bytes)?;
        let mut geometry = data.static_geometry()?;
        if gpu_path.exists() {
            load_gpu_buffers(gpu_path, &mut geometry.mesh_buffers)?;
        }
        let document = ChunkDocument::new(data, geometry, cpu_path)?;
        let lights = light_nodes(&document);

        let mut chunk_bbox = MeshInstance3D::new_alloc();
        chunk_bbox.set_mesh(&build_bbox_mesh(
            sr2_vec_to_godot(&document.data().header.bbox_min),
            sr2_vec_to_godot(&document.data().header.bbox_max),
        ));
        chunk_bbox.set_layer_mask(RenderLayer::BBox.mask());

        let world_collision = WorldCollision::from_bytes(&document.geometry().collision_data)?;
        let meshes = document
            .geometry()
            .meshes
            .iter()
            .map(|mesh| Sr2Mesh::from_sr2(mesh, &document.geometry().mesh_buffers))
            .collect::<Result<Vec<_>, _>>()?;
        let objects = document
            .objects()
            .iter()
            .cloned()
            .map(|object| {
                let placement = object_placement(document.geometry(), &object)?;
                let mesh_inst =
                    Sr2MeshInstance::from_sr2(placement, &meshes, object.is_wave_killer())?;
                Ok(Sr2Object::from_sr2(object, mesh_inst))
            })
            .collect::<Result<Vec<_>, VolitionError>>()?;

        Ok(Gd::from_init_fn(|base| Self {
            document,
            chunk_bbox,
            world_collision,
            meshes,
            objects,
            lights,
            objects_parent: Node::new_alloc(),
            lights_parent: Node::new_alloc(),
            base,
        }))
    }

    pub fn data(&self) -> &v_types::Chunk {
        self.document.data()
    }

    pub fn geometry(&self) -> &v_types::ChunkGeometry {
        self.document.geometry()
    }

    pub fn objects(&self) -> &[Gd<Sr2Object>] {
        &self.objects
    }

    pub fn document_objects(&self) -> &[super::object::ChunkObject] {
        self.document.objects()
    }

    pub fn lights(&self) -> &[Gd<Sr2Light>] {
        &self.lights
    }

    pub fn meshes(&self) -> &[Sr2Mesh] {
        &self.meshes
    }

    pub fn light_entries(&self) -> &[super::light_model::LightEntry] {
        self.document.light_entries()
    }

    pub fn source_path(&self) -> &Path {
        self.document.source_path()
    }

    pub fn is_dirty(&self) -> bool {
        self.document.is_dirty()
    }

    pub fn save<P: Into<PathBuf>>(&mut self, filepath: P) -> Result<(), VolitionError> {
        self.document.save(filepath)?;
        self.notify_document_changed();
        Ok(())
    }

    pub fn mark_geometry_dirty(&mut self) {
        self.document.mark_geometry_dirty();
        self.notify_document_changed();
    }

    fn notify_document_changed(&mut self) {
        self.base_mut().call_deferred("emit_document_changed", &[]);
    }

    fn notify_lights_changed(&mut self) {
        self.base_mut().call_deferred("emit_lights_changed", &[]);
    }

    pub fn bounds_center(&self) -> Vector3 {
        let min = self.document.data().header.bbox_min;
        let max = self.document.data().header.bbox_max;
        let center = min + (max - min) / 2.;
        sr2_vec_to_godot(&center)
    }

    pub fn light_id_at(&self, index: usize) -> Option<LightId> {
        self.document
            .light_entries()
            .get(index)
            .map(|entry| entry.id())
    }

    pub fn light_index(&self, id: LightId) -> Option<usize> {
        self.document.light_index(id)
    }

    pub fn light_by_id(&self, id: LightId) -> Option<Gd<Sr2Light>> {
        self.lights
            .iter()
            .find(|light| light.bind().id() == id)
            .cloned()
    }

    pub fn light_data(&self, id: LightId) -> Option<Sr2LightData> {
        self.document.light_data(id)
    }

    pub fn add_light(&mut self, data: Sr2LightData) -> Result<LightId, VolitionError> {
        let id = self.document.add_light(data)?;
        let (light_data, name) = {
            let entry = self
                .document
                .light_entry(id)
                .ok_or_else(|| missing_light(id))?;
            (entry.data().data.clone(), entry.data().name.clone())
        };
        let texture: Gd<Texture2D> = load("res://assets/ui/icons/icon_lightbulb.png");
        let position = sr2_vec_to_godot(&light_data.position);
        let light = Sr2Light::from_sr2(id, &light_data, &name, &texture);
        self.lights.push(light.clone());
        self.sync_light_scene_order();
        self.place_light(light, position);
        self.notify_lights_changed();
        self.notify_document_changed();
        Ok(id)
    }

    pub fn duplicate_light(&mut self, id: LightId) -> Result<LightId, VolitionError> {
        let data = self.light_data(id).ok_or_else(|| missing_light(id))?;
        self.add_light(data)
    }

    pub fn delete_light(&mut self, id: LightId) -> Result<(), VolitionError> {
        let scene_index = self
            .lights
            .iter()
            .position(|light| light.bind().id() == id)
            .ok_or_else(|| missing_light(id))?;
        self.document.delete_light(id)?;
        let mut light = self.lights.remove(scene_index);
        if let Some(mut parent) = light.get_parent() {
            parent.remove_child(&light);
        }
        light.queue_free();
        self.sync_light_scene_order();
        self.notify_lights_changed();
        self.notify_document_changed();
        Ok(())
    }

    pub fn reorder_light(&mut self, id: LightId, new_index: usize) -> Result<(), VolitionError> {
        if self.light_by_id(id).is_none() {
            return Err(missing_light(id));
        }
        if new_index >= self.document.light_entries().len() {
            return Err(invalid_edit("Light reorder index is out of range"));
        }
        self.document.reorder_light(id, new_index)?;
        self.sync_light_scene_order();
        self.notify_lights_changed();
        self.notify_document_changed();
        Ok(())
    }

    pub fn move_light(
        &mut self,
        id: LightId,
        world_position: Vector3,
    ) -> Result<(), VolitionError> {
        let mut data = self.light_data(id).ok_or_else(|| missing_light(id))?;
        let light = self.light_by_id(id).ok_or_else(|| missing_light(id))?;
        let local_position = match light.get_parent_node_3d() {
            Some(parent) => parent.get_global_transform().affine_inverse() * world_position,
            None => world_position,
        };
        data.data.position = godot_vec_to_sr2(&local_position);
        self.update_light(id, data)
    }

    /// Changes a light's parent while preserving its global transform.
    pub fn set_light_parent(
        &mut self,
        id: LightId,
        parent_object_idx: i32,
    ) -> Result<(), VolitionError> {
        let mut data = self.light_data(id).ok_or_else(|| missing_light(id))?;
        data.data.parent_object_idx = parent_object_idx;
        self.update_light(id, data)
    }

    /// Moves a light to its parent's origin, or to the world origin when it is
    /// unparented, without changing its orientation or other parameters.
    pub fn recenter_light(&mut self, id: LightId) -> Result<(), VolitionError> {
        let mut data = self.light_data(id).ok_or_else(|| missing_light(id))?;
        data.data.position = godot_vec_to_sr2(&Vector3::ZERO);
        self.update_light(id, data)
    }

    pub fn rotate_light(
        &mut self,
        id: LightId,
        rotation: [f32; 9],
        direction: [f32; 3],
    ) -> Result<(), VolitionError> {
        let mut data = self.light_data(id).ok_or_else(|| missing_light(id))?;
        data.data.rotation = rotation;
        data.data.unk_0x30 = direction[0];
        data.data.unk_0x34 = direction[1];
        data.data.unk_0x38 = direction[2];
        self.update_light(id, data)
    }

    pub fn copy_light_params(&self, id: LightId) -> Option<LightParamsClipboard> {
        let data = self.light_data(id)?;
        let parent_basis = self.light_parent_basis(id)?;
        Some(LightParamsClipboard { data, parent_basis })
    }

    pub fn paste_light_params(
        &mut self,
        source: &LightParamsClipboard,
        target: LightId,
    ) -> Result<(), VolitionError> {
        let target_data = self
            .light_data(target)
            .ok_or_else(|| missing_light(target))?;
        let target_parent = self
            .light_parent_basis(target)
            .ok_or_else(|| missing_light(target))?;
        let copied = copy_light_params_to_target(
            &source.data.data,
            source.parent_basis,
            &target_data.data,
            target_parent,
        )
        .ok_or_else(|| invalid_edit("Could not transform copied light orientation"))?;
        let mut data = source.data.clone();
        data.data = copied;
        self.update_light(target, data)
    }

    pub fn update_light(
        &mut self,
        id: LightId,
        mut data: Sr2LightData,
    ) -> Result<(), VolitionError> {
        let parent_valid = data.data.parent_object_idx == -1
            || (data.data.parent_object_idx >= 0
                && (data.data.parent_object_idx as usize) < self.objects.len());
        if !parent_valid {
            return Err(invalid_edit("Light parent object index is out of range"));
        }
        let old_data = self.light_data(id).ok_or_else(|| missing_light(id))?;
        let mut light = self.light_by_id(id).ok_or_else(|| missing_light(id))?;
        let parent_changed = old_data.data.parent_object_idx != data.data.parent_object_idx;
        let browser_changed = old_data.name != data.name || parent_changed;

        if parent_changed {
            let old_parent = light
                .get_parent_node_3d()
                .map(|parent| parent.get_global_transform())
                .unwrap_or(Transform3D::IDENTITY);
            let new_parent = self
                .light_parent_transform(data.data.parent_object_idx)
                .ok_or_else(|| invalid_edit("Light parent object index is out of range"))?;
            let local_transform = new_parent.affine_inverse() * light.get_global_transform();
            if !local_transform.is_finite() {
                return Err(invalid_edit("Light parent transform is not finite"));
            }
            let relative_basis = new_parent.basis.inverse() * old_parent.basis;
            let mut transformed = transform_light_data_to_parent(&data.data, relative_basis)
                .ok_or_else(|| invalid_edit("Could not transform light into its new parent"))?;
            transformed.position = godot_vec_to_sr2(&local_transform.origin);
            data.data = transformed;
        }

        self.document.update_light(id, data)?;
        let updated = self.light_data(id).ok_or_else(|| missing_light(id))?;
        let position = sr2_vec_to_godot(&updated.data.position);
        light.bind_mut().apply_data(&updated);
        self.place_light(light, position);
        if browser_changed {
            self.notify_lights_changed();
        }
        self.notify_document_changed();
        Ok(())
    }

    fn light_parent_transform(&self, parent_index: i32) -> Option<Transform3D> {
        if parent_index < 0 {
            return Some(Transform3D::IDENTITY);
        }
        let object = self.objects.get(parent_index as usize)?;
        Some(object.bind().mesh_instance().get_global_transform())
    }

    fn light_parent_basis(&self, id: LightId) -> Option<Basis> {
        let light = self.light_by_id(id)?;
        Some(
            light
                .get_parent_node_3d()
                .map(|parent| parent.get_global_transform().basis)
                .unwrap_or(Basis::IDENTITY),
        )
    }

    fn sync_light_scene_order(&mut self) {
        let order: Vec<LightId> = self
            .document
            .light_entries()
            .iter()
            .map(|entry| entry.id())
            .collect();
        self.lights.sort_by_key(|light| {
            let id = light.bind().id();
            order
                .iter()
                .position(|ordered| *ordered == id)
                .unwrap_or(usize::MAX)
        });
    }

    fn place_light(&mut self, mut light: Gd<Sr2Light>, position: Vector3) {
        let parent_index = light.bind().parent_object_idx();
        let parent: Option<Gd<Node>> = if parent_index >= 0 {
            self.objects
                .get(parent_index as usize)
                .map(|object| object.bind().mesh_instance().upcast())
        } else {
            None
        };
        let (mut new_parent, parented) = match parent {
            Some(parent) => (parent, true),
            None => {
                if parent_index >= 0 {
                    godot_warn!("Invalid parent object index: {parent_index}");
                }
                (self.lights_parent.clone(), false)
            }
        };

        let current_parent = light.get_parent();
        let same_parent = current_parent
            .as_ref()
            .map(|parent| parent.instance_id())
            .is_some_and(|id| id == new_parent.instance_id());
        let global_transform = if light.is_inside_tree() && !same_parent {
            Some(light.get_global_transform())
        } else {
            None
        };
        if !same_parent {
            if let Some(mut old_parent) = current_parent {
                old_parent.remove_child(&light);
            }
            new_parent.add_child(&light);
        }

        if let Some(global_transform) = global_transform {
            light.set_global_transform(global_transform);
        } else if parented {
            light.set_position(position);
        } else {
            light.set_global_position(position);
        }
        light.bind_mut().refresh_visualization();
    }
}

fn light_nodes(document: &ChunkDocument) -> Vec<Gd<Sr2Light>> {
    let texture: Gd<Texture2D> = load("res://assets/ui/icons/icon_lightbulb.png");
    document
        .light_entries()
        .iter()
        .map(|entry| {
            let data = entry.data();
            Sr2Light::from_sr2(entry.id(), &data.data, &data.name, &texture)
        })
        .collect()
}

fn load_gpu_buffers(path: &Path, buffers: &mut [ChunkMeshBuffer]) -> Result<(), VolitionError> {
    let mut reader = BufReader::new(File::open(path)?);

    for buffer in buffers {
        if buffer.header.mesh_type != MeshBufferType::Gpu as i16 {
            continue;
        }

        // GPU banks are file-aligned, while vertex_data packs their bytes
        // without the alignment padding.
        let mut vertex_data = Vec::new();
        for header in &buffer.vertex_headers {
            seek_align(&mut reader, 16)?;
            let len = (header.num_vertices as usize)
                .checked_mul(header.stride as usize)
                .ok_or(VolitionError::BufferTooSmall {
                    for_what: "GPU vertex data",
                    need: usize::MAX,
                    avail: 0,
                })?;
            let mut data = vec![0; len];
            reader.read_exact(&mut data)?;
            vertex_data.extend_from_slice(&data);
        }
        buffer.vertex_data = vertex_data;

        seek_align(&mut reader, 16)?;
        let mut indices = Vec::with_capacity(buffer.header.num_indices as usize);
        for _ in 0..buffer.header.num_indices {
            let mut bytes = [0; 2];
            reader.read_exact(&mut bytes)?;
            indices.push(u16::from_le_bytes(bytes));
        }
        buffer.indices = indices;
    }

    Ok(())
}

fn seek_align<R: Seek>(reader: &mut R, alignment: u64) -> Result<(), VolitionError> {
    let position = reader.stream_position()?;
    let padding = (alignment - position % alignment) % alignment;
    reader.seek_relative(padding as i64)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::document::{companion_paths, cpu_chunk_path, ChunkPaths};
    use super::super::light_model::{light_block_from_editor_data, light_editor_data_from_block};
    use super::super::object::parse_objects;
    use super::*;
    use crate::sr2_godot::mesh::{buffer_for_header, validate_mesh};
    use v_types::{Light, LightBlock, Vector};

    fn fixture(relative: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(relative)
    }

    fn read_geometry(path: &Path) -> v_types::ChunkGeometry {
        let bytes = std::fs::read(path).unwrap();
        let chunk = v_types::Chunk::from_bytes(&bytes).unwrap();
        chunk.static_geometry().unwrap()
    }

    fn validate_mesh_buffers(geometry: &v_types::ChunkGeometry) -> Result<(), VolitionError> {
        geometry
            .meshes
            .iter()
            .try_for_each(|mesh| validate_mesh(mesh, &geometry.mesh_buffers))
    }

    #[test]
    fn resolves_cpu_and_companion_paths() {
        let cpu = cpu_chunk_path(PathBuf::from("chunk.chunk_pc")).unwrap();
        assert_eq!(cpu, PathBuf::from("chunk.chunk_pc"));
        for input in ["chunk.g_chunk_pc", "chunk.peg_pc", "chunk.g_peg_pc"] {
            assert_eq!(
                cpu_chunk_path(PathBuf::from(input)).unwrap(),
                PathBuf::from("chunk.chunk_pc")
            );
            let paths = ChunkPaths::new(PathBuf::from(input)).unwrap();
            assert_eq!(paths.cpu, PathBuf::from("chunk.chunk_pc"));
            assert_eq!(
                paths.companions,
                companion_paths(Path::new("chunk.chunk_pc"))
            );
        }
        assert_eq!(
            companion_paths(Path::new("chunk.chunk_pc")),
            [
                PathBuf::from("chunk.g_chunk_pc"),
                PathBuf::from("chunk.peg_pc"),
                PathBuf::from("chunk.g_peg_pc"),
            ]
        );
        assert!(cpu_chunk_path(PathBuf::from("chunk.txt")).is_err());
    }

    #[test]
    fn missing_gpu_data_is_rejected() {
        let geometry = read_geometry(&fixture("project/tests/fixtures/synthetic_chunk.chunk_pc"));
        let error = validate_mesh_buffers(&geometry).unwrap_err();
        assert!(error.to_string().contains(".g_chunk_pc"));
    }

    #[test]
    fn cpu_only_buffer_is_valid() {
        let path = fixture("project/tests/fixtures/synthetic_chunk.chunk_pc");
        let mut geometry = read_geometry(&path);
        let cpu_buffer = geometry
            .mesh_buffers
            .iter()
            .find(|buffer| buffer.header.mesh_type == MeshBufferType::Cpu as i16)
            .unwrap()
            .clone();
        for buffer in &mut geometry.mesh_buffers {
            buffer.header.mesh_type = MeshBufferType::Cpu as i16;
            buffer.vertex_headers = cpu_buffer.vertex_headers.clone();
            buffer.vertex_data = cpu_buffer.vertex_data.clone();
            buffer.indices = cpu_buffer.indices.clone();
        }
        validate_mesh_buffers(&geometry).unwrap();
    }

    #[test]
    fn populated_cpu_buffer_is_used_when_gpu_is_missing() {
        let path = fixture("project/tests/fixtures/synthetic_chunk.chunk_pc");
        let mut geometry = read_geometry(&path);
        for mesh in &mut geometry.meshes {
            mesh.mesh_header.as_mut().unwrap().ptr_08 = 1;
            if let Some(header) = mesh.shadow_mesh_header.as_mut() {
                header.ptr_08 = 1;
            }
        }
        validate_mesh_buffers(&geometry).unwrap();
    }

    #[test]
    fn cpu_gpu_multi_buffer_fixture_is_valid() {
        let path = fixture("project/tests/fixtures/synthetic_chunk.chunk_pc");
        let mut geometry = read_geometry(&path);
        assert!(geometry.mesh_buffers.len() > 1);
        assert!(geometry
            .meshes
            .iter()
            .any(|mesh| mesh.shadow_mesh_surfaces.is_some()));
        let gpu_path = path.with_extension("g_chunk_pc");
        assert!(gpu_path.exists(), "missing test GPU fixture");
        load_gpu_buffers(&gpu_path, &mut geometry.mesh_buffers).unwrap();
        validate_mesh_buffers(&geometry).unwrap();
    }

    #[test]
    fn gpu_vertex_banks_are_aligned_and_packed() {
        let path = fixture("project/tests/fixtures/synthetic_chunk.chunk_pc");
        let geometry = read_geometry(&path);
        let mut buffer = geometry.mesh_buffers[0].clone();
        let mut first_header = buffer.vertex_headers[0].clone();
        first_header.num_vertices = 1;
        let mut second_header = first_header.clone();
        second_header.num_vertices = 1;
        buffer.vertex_headers = vec![first_header, second_header];
        buffer.header.num_vertex_buffers = 2;
        buffer.header.num_indices = 1;

        let first_position = Vector {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let second_position = Vector {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        };
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&first_position.to_bytes());
        bytes.resize(16, 0);
        bytes.extend_from_slice(&second_position.to_bytes());
        bytes.resize(32, 0);
        bytes.extend_from_slice(&0_u16.to_le_bytes());

        let temp_path = std::env::temp_dir().join(format!(
            "godotsr2-gpu-vertex-buffers-{}.g_chunk_pc",
            std::process::id()
        ));
        std::fs::write(&temp_path, bytes).unwrap();
        let mut buffers = vec![buffer];
        let result = load_gpu_buffers(&temp_path, &mut buffers);
        let _ = std::fs::remove_file(&temp_path);
        result.unwrap();

        let expected = [first_position.to_bytes(), second_position.to_bytes()].concat();
        assert_eq!(buffers[0].vertex_data, expected);
        assert_eq!(buffers[0].indices, vec![0]);
    }

    #[test]
    fn invalid_surface_index_is_rejected() {
        let path = fixture("project/tests/fixtures/synthetic_chunk.chunk_pc");
        let mut geometry = read_geometry(&path);
        load_gpu_buffers(
            &path.with_extension("g_chunk_pc"),
            &mut geometry.mesh_buffers,
        )
        .unwrap();

        let buffer_index = geometry
            .mesh_buffers
            .iter()
            .position(|buffer| buffer.header.mesh_type == MeshBufferType::Gpu as i16)
            .unwrap();
        let bad_index = geometry
            .meshes
            .iter()
            .flat_map(|mesh| mesh.mesh_surfaces.iter().flatten())
            .find(|surface| surface.num_indices > 0)
            .unwrap()
            .start_index as usize;
        geometry.mesh_buffers[buffer_index].indices[bad_index] = u16::MAX - 1;

        let error = validate_mesh_buffers(&geometry).unwrap_err();
        assert!(error.to_string().contains("invalid vertex/index data"));
    }

    #[test]
    fn truncated_gpu_companion_is_rejected() {
        let path = fixture("project/tests/fixtures/synthetic_chunk.chunk_pc");
        let gpu_path = path.with_extension("g_chunk_pc");
        let bytes = std::fs::read(&gpu_path).unwrap();
        let temp_path = std::env::temp_dir().join(format!(
            "godotsr2-truncated-{}.g_chunk_pc",
            std::process::id()
        ));
        std::fs::write(&temp_path, &bytes[..32]).unwrap();

        let mut geometry = read_geometry(&path);
        let result = load_gpu_buffers(&temp_path, &mut geometry.mesh_buffers);
        let _ = std::fs::remove_file(&temp_path);
        assert!(result.is_err());
    }

    #[test]
    fn mesh_headers_select_ordinary_and_shadow_buffers() {
        let path = fixture("project/tests/fixtures/synthetic_chunk.chunk_pc");
        let mut geometry = read_geometry(&path);
        load_gpu_buffers(
            &path.with_extension("g_chunk_pc"),
            &mut geometry.mesh_buffers,
        )
        .unwrap();
        let mesh = &geometry.meshes[0];
        let (ordinary_index, ordinary) =
            buffer_for_header(&geometry.mesh_buffers, mesh.mesh_header.as_ref()).unwrap();
        let (shadow_index, shadow) =
            buffer_for_header(&geometry.mesh_buffers, mesh.shadow_mesh_header.as_ref()).unwrap();
        assert_eq!(ordinary_index, 0);
        assert_eq!(shadow_index, 1);
        assert_eq!(ordinary.header.mesh_type, MeshBufferType::Gpu as i16);
        assert_eq!(shadow.header.mesh_type, MeshBufferType::Cpu as i16);
        validate_mesh_buffers(&geometry).unwrap();
    }

    #[test]
    fn invalid_mesh_buffer_mapping_is_rejected() {
        let path = fixture("project/tests/fixtures/synthetic_chunk.chunk_pc");
        let mut geometry = read_geometry(&path);
        geometry.meshes[0].mesh_header.as_mut().unwrap().ptr_08 = 99;
        let error = validate_mesh_buffers(&geometry).unwrap_err();
        assert!(error.to_string().contains("valid vertex/index buffer"));
    }

    #[test]
    fn invalid_object_placement_is_rejected() {
        let path = fixture("project/tests/fixtures/synthetic_chunk.chunk_pc");
        let geometry = read_geometry(&path);
        let mut objects = parse_objects(&geometry.remaining_data, 1).unwrap();
        objects[0].idx_mesh_inst = 99;
        let error = object_placement(&geometry, &objects[0]).unwrap_err();
        assert!(error.to_string().contains("placement index"));
    }

    #[test]
    fn invalid_render_model_is_rejected() {
        let path = fixture("project/tests/fixtures/synthetic_chunk.chunk_pc");
        let geometry = read_geometry(&path);
        for render_model in [-1, 99] {
            let mut placement = geometry.placements[0].clone();
            placement.render_model = render_model;
            let error = Sr2MeshInstance::from_sr2(&placement, &[], false).unwrap_err();
            assert!(error.to_string().contains("render model index"));
        }
    }

    fn test_light(x: f32) -> Light {
        Light {
            ptr_0x24: -1,
            ptr_0x2c: -1,
            ptr_0x80: -1,
            position: Vector { x, y: 2.0, z: 3.0 },
            rotation: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            inner_radius: 1.0,
            outer_radius: 5.0,
            parent_object_idx: -1,
            ..Default::default()
        }
    }

    fn test_editor_data(name: &str, light: Light) -> Sr2LightData {
        Sr2LightData {
            data: light,
            name: name.to_string(),
            brightness_keyframes: vec![0.25, 0.5],
            unkshorts: vec![1, 65535],
            num_unkshorts_neg: true,
            included_in_unknown_array: true,
        }
    }

    #[test]
    fn light_block_round_trip_preserves_editor_data() {
        let mut editors = vec![
            test_editor_data("first", test_light(1.0)),
            test_editor_data("second", test_light(4.0)),
        ];
        editors[1].brightness_keyframes = vec![0.75];
        editors[1].unkshorts = vec![7];
        editors[1].num_unkshorts_neg = false;
        editors[1].included_in_unknown_array = false;

        let block = light_block_from_editor_data(&mut editors).unwrap();
        let bytes = block.to_bytes();
        let (decoded, _) = LightBlock::from_bytes(&bytes, 0).unwrap();
        assert_eq!(decoded.names, vec!["first", "second"]);
        assert_eq!(decoded.lights.len(), editors.len());
        for (index, editor) in editors.iter().enumerate() {
            assert_eq!(decoded.lights[index].to_bytes(), editor.data.to_bytes());
            let decoded_editor = light_editor_data_from_block(&decoded, index).unwrap();
            assert_eq!(decoded_editor.name, editor.name);
            assert_eq!(
                decoded_editor.brightness_keyframes,
                editor.brightness_keyframes
            );
            assert_eq!(decoded_editor.unkshorts, editor.unkshorts);
            assert_eq!(decoded_editor.num_unkshorts_neg, editor.num_unkshorts_neg);
            assert_eq!(
                decoded_editor.included_in_unknown_array,
                editor.included_in_unknown_array
            );
        }
    }

    fn two_light_editors() -> Vec<Sr2LightData> {
        vec![
            test_editor_data("first", test_light(1.0)),
            test_editor_data("second", test_light(4.0)),
        ]
    }

    #[test]
    fn metadata_and_cone_edits_keep_cull_tree_stable() {
        let mut editors = two_light_editors();
        let baseline = light_block_from_editor_data(&mut editors)
            .unwrap()
            .cull_tree
            .to_bytes();

        editors[0].name = "renamed".to_string();
        editors[0].data.color = Vector {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        editors[0].data.flags ^= v_types::Light::FLAG_IS_SPOTLIGHT;
        editors[0].brightness_keyframes.push(1.0);
        editors[0].data.inner_cone_half_angle = 0.5;
        editors[0].data.outer_cone_half_angle = 0.75;

        let edited = light_block_from_editor_data(&mut editors)
            .unwrap()
            .cull_tree
            .to_bytes();
        // Characterization: v_types::Light::calc_bounds currently ignores cone
        // angles, so only spatial position/radius/parent edits change the tree.
        assert_eq!(edited, baseline);
    }

    #[test]
    fn position_and_radius_edits_update_cull_bounds() {
        let mut editors = two_light_editors();
        let baseline = light_block_from_editor_data(&mut editors)
            .unwrap()
            .cull_tree
            .to_bytes();

        editors[0].data.position.x = 10.0;
        let moved = light_block_from_editor_data(&mut editors).unwrap();
        assert_ne!(moved.cull_tree.to_bytes(), baseline);
        let root = &moved.cull_tree.nodes[0];
        assert_eq!(root.bounds_min.x, -1.0);
        assert_eq!(root.bounds_max.x, 15.0);

        editors[0].data.position.x = 1.0;
        editors[0].data.outer_radius = 10.0;
        let resized = light_block_from_editor_data(&mut editors).unwrap();
        assert_ne!(resized.cull_tree.to_bytes(), moved.cull_tree.to_bytes());
        let root = &resized.cull_tree.nodes[0];
        assert_eq!(root.bounds_min.x, -9.0);
        assert_eq!(root.bounds_max.x, 11.0);
    }

    #[test]
    fn parent_edit_removes_light_from_cull_tree() {
        let mut editors = two_light_editors();
        editors[0].data.parent_object_idx = 0;
        let block = light_block_from_editor_data(&mut editors).unwrap();
        assert_eq!(block.cull_tree.indices, vec![1]);
        assert_eq!(block.cull_tree.nodes.len(), 1);
    }
}
