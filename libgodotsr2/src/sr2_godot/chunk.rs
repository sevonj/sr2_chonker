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
use v_types::{ChunkMeshBuffer, LightBlock, MeshBufferType, VolitionError};

use crate::editor::RenderLayer;

use super::chunk_save::{data_for_save, write_chunk_set};
use super::{
    aabb::build_bbox_mesh, godot_vec_to_sr2, object::parse_objects, sr2_vec_to_godot,
    transform_light_data_to_parent, Sr2Light, Sr2LightData, Sr2Mesh, Sr2MeshInstance, Sr2Object,
    WorldCollision,
};

fn cpu_chunk_path(input: PathBuf) -> Result<PathBuf, VolitionError> {
    match input.extension().and_then(|extension| extension.to_str()) {
        Some("chunk_pc") => Ok(input),
        Some("g_chunk_pc") | Some("peg_pc") | Some("g_peg_pc") => {
            Ok(input.with_extension("chunk_pc"))
        }
        _ => Err(VolitionError::UnexpectedValue {
            desc: "Expected a .chunk_pc, .g_chunk_pc, .peg_pc, or .g_peg_pc path",
            got: 0,
        }),
    }
}

fn companion_paths(cpu_path: &Path) -> [PathBuf; 3] {
    [
        cpu_path.with_extension("g_chunk_pc"),
        cpu_path.with_extension("peg_pc"),
        cpu_path.with_extension("g_peg_pc"),
    ]
}

struct ChunkPaths {
    cpu: PathBuf,
    companions: [PathBuf; 3],
}

impl ChunkPaths {
    fn new(input: PathBuf) -> Result<Self, VolitionError> {
        let cpu = cpu_chunk_path(input)?;
        let companions = companion_paths(&cpu);
        Ok(Self { cpu, companions })
    }
}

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

/// This [Node] is the Godot-representation of the entire SR2 Chunk, including CPU/GPU chunkfiles and the peg file.
#[derive(Debug, GodotClass)]
#[class(no_init, base=Node)]
pub struct Chunk {
    pub data: v_types::Chunk,
    source_path: PathBuf,
    dirty: bool,
    geometry_dirty: bool,
    pub geometry: v_types::ChunkGeometry,
    light_block: Option<LightBlock>,

    pub chunk_bbox: Gd<MeshInstance3D>,

    pub world_collision: Gd<WorldCollision>,

    pub meshes: Vec<Sr2Mesh>,
    pub objects: Vec<Gd<Sr2Object>>,
    pub lights: Vec<Gd<Sr2Light>>,
    pub objects_parent: Gd<Node>,
    pub lights_parent: Gd<Node>,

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
        let (lights, light_block) = light_nodes(&data)?;

        if gpu_path.exists() {
            load_gpu_buffers(gpu_path, &mut geometry.mesh_buffers)?;
        }

        let mut chunk_bbox = MeshInstance3D::new_alloc();
        chunk_bbox.set_mesh(&build_bbox_mesh(
            sr2_vec_to_godot(&data.header.bbox_min),
            sr2_vec_to_godot(&data.header.bbox_max),
        ));
        chunk_bbox.set_layer_mask(RenderLayer::BBox.mask());

        let world_collision = WorldCollision::from_bytes(&geometry.collision_data)?;

        let meshes = geometry
            .meshes
            .iter()
            .map(|mesh| Sr2Mesh::from_sr2(mesh, &geometry.mesh_buffers))
            .collect::<Result<Vec<_>, _>>()?;

        let objects = parse_objects(&geometry.remaining_data, data.header.num_objects as usize)?
            .into_iter()
            .map(|object| {
                let placement = object_placement(&geometry, &object)?;
                let mesh_inst = Sr2MeshInstance::from_sr2(placement, &meshes)?;
                Ok(Sr2Object::from_sr2(object, mesh_inst))
            })
            .collect::<Result<Vec<_>, VolitionError>>()?;

        let this = Gd::from_init_fn(|base| Self {
            data,
            source_path: cpu_path,
            dirty: false,
            geometry_dirty: false,
            geometry,
            light_block,

            chunk_bbox,

            world_collision,

            meshes,
            objects,
            lights,
            objects_parent: Node::new_alloc(),
            lights_parent: Node::new_alloc(),

            base,
        });

        Ok(this)
    }

    /// Writes the edited chunk and mirrors the current companion set to the
    /// output basename. The source path advances only after a complete save.
    pub fn save<P: Into<PathBuf>>(&mut self, filepath: P) -> Result<(), VolitionError> {
        let output = filepath.into();
        let source_companions = companion_paths(&self.source_path);
        let target_companions = companion_paths(&output);
        let data = data_for_save(&self.data, &self.geometry, self.geometry_dirty);
        write_chunk_set(&data, &output, &source_companions, &target_companions)?;

        self.data = data;
        self.source_path = output;
        self.dirty = false;
        self.geometry_dirty = false;
        self.base_mut().call_deferred("emit_document_changed", &[]);
        Ok(())
    }

    pub fn source_path(&self) -> &Path {
        &self.source_path
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty || self.geometry_dirty
    }

    /// Marks parsed geometry for serialization on the next save. Light-only
    /// saves continue to preserve the original `static_geom` bytes.
    pub fn mark_geometry_dirty(&mut self) {
        self.geometry_dirty = true;
        self.mark_dirty();
    }

    fn mark_dirty(&mut self) {
        if self.dirty {
            return;
        }
        self.dirty = true;
        self.base_mut().call_deferred("emit_document_changed", &[]);
    }

    pub fn bounds_center(&self) -> Vector3 {
        let min = self.data.header.bbox_min;
        let max = self.data.header.bbox_max;
        let center = min + (max - min) / 2.;
        sr2_vec_to_godot(&center)
    }

    pub fn light_data(&self, index: usize) -> Option<Sr2LightData> {
        light_editor_data_from_block(self.light_block.as_ref()?, index)
    }

    /// Appends a light and returns its index in the chunk and light browser.
    pub fn add_light(&mut self, data: Sr2LightData) -> Option<usize> {
        let mut editors = match self.light_block.as_ref() {
            Some(block) => light_editors_from_block(block)?,
            None => Vec::new(),
        };
        let index = editors.len();
        editors.push(data);
        let new_block = light_block_from_editor_data(&mut editors)?;

        let texture: Gd<Texture2D> = load("res://assets/ui/icons/icon_lightbulb.png");
        let light_data = editors[index].data.clone();
        let name = editors[index].name.clone();
        let position = sr2_vec_to_godot(&light_data.position);
        let light = Sr2Light::from_sr2(&light_data, &name, &texture);

        self.data.lights = Some(new_block.to_bytes());
        self.light_block = Some(new_block);
        self.lights.push(light.clone());
        self.place_light(light, position);
        self.mark_dirty();
        self.base_mut().call_deferred("emit_lights_changed", &[]);
        Some(index)
    }

    /// Duplicates a light with all of its editor data and returns the new index.
    pub fn duplicate_light(&mut self, index: usize) -> Option<usize> {
        let data = self.light_data(index)?;
        self.add_light(data)
    }

    /// Copies all light parameters from `source` to `target`, preserving the
    /// target's position and parent.
    pub fn paste_light_params(&mut self, source: &Sr2LightData, target: usize) -> bool {
        let Some(target_data) = self.light_data(target) else {
            return false;
        };
        let mut data = source.clone();
        data.data.position = target_data.data.position;
        data.data.parent_object_idx = target_data.data.parent_object_idx;
        self.update_light(target, data)
    }

    /// Removes a light, remaps the unknown-light index array, and regenerates
    /// the cull tree for the remaining lights.
    pub fn delete_light(&mut self, index: usize) -> bool {
        let Some(old_block) = self.light_block.clone() else {
            return false;
        };
        if index >= old_block.lights.len() || index >= self.lights.len() {
            return false;
        }
        let Some(mut editors) = light_editors_from_block(&old_block) else {
            return false;
        };
        editors.remove(index);
        let Some(new_block) = light_block_from_editor_data(&mut editors) else {
            return false;
        };
        let bytes = new_block.to_bytes();

        let mut light = self.lights.remove(index);
        if let Some(mut parent) = light.get_parent() {
            parent.remove_child(&light);
        }
        light.queue_free();

        self.data.lights = Some(bytes);
        self.light_block = Some(new_block);
        self.mark_dirty();
        self.base_mut().call_deferred("emit_lights_changed", &[]);
        true
    }

    /// Moves a light to a world-space position and writes the corresponding local
    /// position back into the chunk data.
    pub fn move_light(&mut self, index: usize, world_position: Vector3) -> bool {
        let Some(mut data) = self.light_data(index) else {
            return false;
        };
        let Some(light) = self.lights.get(index).cloned() else {
            return false;
        };
        let local_position = match light.get_parent_node_3d() {
            Some(parent) => parent.get_global_transform().affine_inverse() * world_position,
            None => world_position,
        };
        data.data.position = godot_vec_to_sr2(&local_position);
        self.update_light(index, data)
    }

    pub fn update_light_rotation(&mut self, index: usize, rotation: v_types::Light) -> bool {
        let Some(mut data) = self.light_data(index) else {
            return false;
        };
        data.data = rotation;
        self.update_light(index, data)
    }

    pub fn update_light(&mut self, index: usize, mut data: Sr2LightData) -> bool {
        let Some(old_block) = self.light_block.clone() else {
            return false;
        };
        if index >= old_block.lights.len() {
            return false;
        }
        let Some(mut light) = self.lights.get(index).cloned() else {
            return false;
        };
        let parent_changed = old_block
            .lights
            .get(index)
            .map(|light| light.parent_object_idx)
            != Some(data.data.parent_object_idx);
        let browser_changed = old_block.names.get(index).map(String::as_str)
            != Some(data.name.as_str())
            || parent_changed;

        if parent_changed {
            let old_parent = light
                .get_parent_node_3d()
                .map(|parent| parent.get_global_transform())
                .unwrap_or(Transform3D::IDENTITY);
            let new_parent = self.light_parent_transform(data.data.parent_object_idx);
            let local_transform = new_parent.affine_inverse() * light.get_global_transform();
            if !local_transform.is_finite() {
                return false;
            }
            let relative_basis = new_parent.basis.inverse() * old_parent.basis;
            let Some(mut transformed) = transform_light_data_to_parent(&data.data, relative_basis)
            else {
                return false;
            };
            transformed.position = godot_vec_to_sr2(&local_transform.origin);
            data.data = transformed;
        }

        let mut editors = Vec::with_capacity(old_block.lights.len());
        for light_index in 0..old_block.lights.len() {
            let Some(editor) = light_editor_data_from_block(&old_block, light_index) else {
                return false;
            };
            editors.push(editor);
        }
        editors[index] = data;
        let Some(new_block) = light_block_from_editor_data(&mut editors) else {
            return false;
        };
        let bytes = new_block.to_bytes();
        self.data.lights = Some(bytes);
        self.light_block = Some(new_block);

        let updated = editors[index].clone();
        let position = sr2_vec_to_godot(&updated.data.position);
        light.bind_mut().apply_data(&updated);
        self.place_light(light, position);

        self.mark_dirty();
        if browser_changed {
            self.base_mut().call_deferred("emit_lights_changed", &[]);
        }
        true
    }

    fn light_parent_transform(&self, parent_index: i32) -> Transform3D {
        if parent_index >= 0 {
            if let Some(object) = self.objects.get(parent_index as usize) {
                return object.bind().mesh_instance().get_global_transform();
            }
        }
        Transform3D::IDENTITY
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

fn light_editors_from_block(block: &LightBlock) -> Option<Vec<Sr2LightData>> {
    (0..block.lights.len())
        .map(|index| light_editor_data_from_block(block, index))
        .collect()
}

fn light_editor_data_from_block(block: &LightBlock, index: usize) -> Option<Sr2LightData> {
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

fn light_block_from_editor_data(editors: &mut [Sr2LightData]) -> Option<LightBlock> {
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

fn light_nodes(
    data: &v_types::Chunk,
) -> Result<(Vec<Gd<Sr2Light>>, Option<LightBlock>), VolitionError> {
    let Some(raw_lights) = &data.lights else {
        return Ok((Vec::new(), None));
    };
    let (light_block, _) = LightBlock::from_bytes(raw_lights, 0)?;
    let texture: Gd<Texture2D> = load("res://assets/ui/icons/icon_lightbulb.png");

    let lights = light_block
        .lights
        .iter()
        .enumerate()
        .map(|(index, light)| {
            let name = light_block
                .names
                .get(index)
                .map(String::as_str)
                .unwrap_or("Unnamed light");
            let mut node = Sr2Light::from_sr2(light, name, &texture);
            //node.set_name(format!("light_{index}").as_str());
            node
        })
        .collect();

    Ok((lights, Some(light_block)))
}

fn load_gpu_buffers(path: &Path, buffers: &mut [ChunkMeshBuffer]) -> Result<(), VolitionError> {
    let mut reader = BufReader::new(File::open(path)?);

    for buffer in buffers {
        if buffer.header.mesh_type != MeshBufferType::Gpu as i16 {
            continue;
        }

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
    use super::*;
    use crate::sr2_godot::mesh::{buffer_for_header, validate_mesh};
    use v_types::{Light, Vector};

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
        geometry.mesh_buffers[buffer_index].indices[bad_index] = u16::MAX;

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
            let error = Sr2MeshInstance::from_sr2(&placement, &[]).unwrap_err();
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
