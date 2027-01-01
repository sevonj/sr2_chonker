// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: 2025 sevonj
/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */

use std::path::{Path, PathBuf};

use v_types::{Chunk as RawChunk, ChunkGeometry, LightBlock, VolitionError};

use super::chunk_save::{data_for_save, write_chunk_set};
use super::light_model::{
    light_block_from_entries, light_entries_from_block, validate_light_data, LightEntry, LightId,
    Sr2LightData,
};
use super::object::{parse_objects, ChunkObject};

pub(crate) fn cpu_chunk_path(input: PathBuf) -> Result<PathBuf, VolitionError> {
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

pub(crate) fn companion_paths(cpu_path: &Path) -> [PathBuf; 3] {
    [
        cpu_path.with_extension("g_chunk_pc"),
        cpu_path.with_extension("peg_pc"),
        cpu_path.with_extension("g_peg_pc"),
    ]
}

pub(crate) struct ChunkPaths {
    pub(crate) cpu: PathBuf,
    pub(crate) companions: [PathBuf; 3],
}

impl ChunkPaths {
    pub(crate) fn new(input: PathBuf) -> Result<Self, VolitionError> {
        let cpu = cpu_chunk_path(input)?;
        let companions = companion_paths(&cpu);
        Ok(Self { cpu, companions })
    }
}

fn edit_error(desc: &'static str, id: LightId) -> VolitionError {
    VolitionError::UnexpectedValue {
        desc,
        got: i32::try_from(id).unwrap_or(i32::MAX),
    }
}

/// Owns all non-scene chunk state. Scene nodes are derived views; callers cannot
/// mutate raw data or parsed geometry behind the validated edit operations.
#[derive(Debug, Clone)]
pub struct ChunkDocument {
    data: RawChunk,
    geometry: ChunkGeometry,
    objects: Vec<ChunkObject>,
    light_block: Option<LightBlock>,
    light_entries: Vec<LightEntry>,
    next_light_id: LightId,
    source_path: PathBuf,
    dirty: bool,
    geometry_dirty: bool,
}

impl ChunkDocument {
    pub fn new(
        data: RawChunk,
        geometry: ChunkGeometry,
        source_path: PathBuf,
    ) -> Result<Self, VolitionError> {
        let (light_block, light_entries, next_light_id) = match data.lights.as_ref() {
            Some(raw_lights) => {
                let (block, _) = LightBlock::from_bytes(raw_lights, 0)?;
                let mut next_light_id = 1;
                let entries = light_entries_from_block(&block, &mut next_light_id).ok_or(
                    VolitionError::UnexpectedValue {
                        desc: "Could not decode light block entries",
                        got: 0,
                    },
                )?;
                (Some(block), entries, next_light_id)
            }
            None => (None, Vec::new(), 1),
        };
        let objects = parse_objects(&geometry.remaining_data, data.header.num_objects as usize)?;
        Ok(Self {
            data,
            geometry,
            objects,
            light_block,
            light_entries,
            next_light_id,
            source_path,
            dirty: false,
            geometry_dirty: false,
        })
    }

    pub fn data(&self) -> &RawChunk {
        &self.data
    }

    pub fn geometry(&self) -> &ChunkGeometry {
        &self.geometry
    }

    pub fn objects(&self) -> &[ChunkObject] {
        &self.objects
    }

    pub fn source_path(&self) -> &Path {
        &self.source_path
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty || self.geometry_dirty
    }

    pub fn light_entries(&self) -> &[LightEntry] {
        &self.light_entries
    }

    pub fn light_entry(&self, id: LightId) -> Option<&LightEntry> {
        self.light_entries.iter().find(|entry| entry.id == id)
    }

    pub fn light_index(&self, id: LightId) -> Option<usize> {
        self.light_entries.iter().position(|entry| entry.id == id)
    }

    pub fn light_data(&self, id: LightId) -> Option<Sr2LightData> {
        self.light_entry(id).map(|entry| entry.data.clone())
    }

    pub fn light_block(&self) -> Option<&LightBlock> {
        self.light_block.as_ref()
    }

    pub fn add_light(&mut self, data: Sr2LightData) -> Result<LightId, VolitionError> {
        validate_light_data(&data)?;
        let id = self.next_light_id;
        let next_id = id
            .checked_add(1)
            .ok_or_else(|| edit_error("Light ID space is exhausted", id))?;
        let mut entries = self.light_entries.clone();
        entries.push(LightEntry { id, data });
        let block = light_block_from_entries(&mut entries).ok_or_else(|| {
            VolitionError::UnexpectedValue {
                desc: "Could not serialize the updated light block",
                got: 0,
            }
        })?;
        self.commit_light_entries(entries, block);
        self.next_light_id = next_id;
        self.mark_dirty();
        Ok(id)
    }

    pub fn duplicate_light(&mut self, id: LightId) -> Result<LightId, VolitionError> {
        let data = self
            .light_data(id)
            .ok_or_else(|| edit_error("Light ID does not exist", id))?;
        self.add_light(data)
    }

    pub fn delete_light(&mut self, id: LightId) -> Result<(), VolitionError> {
        let index = self
            .light_index(id)
            .ok_or_else(|| edit_error("Light ID does not exist", id))?;
        let mut entries = self.light_entries.clone();
        entries.remove(index);
        let block = light_block_from_entries(&mut entries).ok_or_else(|| {
            VolitionError::UnexpectedValue {
                desc: "Could not serialize the light block after deletion",
                got: 0,
            }
        })?;
        self.commit_light_entries(entries, block);
        self.mark_dirty();
        Ok(())
    }

    pub fn update_light(&mut self, id: LightId, data: Sr2LightData) -> Result<(), VolitionError> {
        validate_light_data(&data)?;
        let index = self
            .light_index(id)
            .ok_or_else(|| edit_error("Light ID does not exist", id))?;
        let mut entries = self.light_entries.clone();
        entries[index].data = data;
        let block = light_block_from_entries(&mut entries).ok_or_else(|| {
            VolitionError::UnexpectedValue {
                desc: "Could not serialize the updated light block",
                got: 0,
            }
        })?;
        self.commit_light_entries(entries, block);
        self.mark_dirty();
        Ok(())
    }

    /// Reorders whole canonical entries while preserving their IDs. The serialized
    /// order remains the SR2 order, including flattened lists and cull-tree indices.
    pub fn reorder_light(&mut self, id: LightId, new_index: usize) -> Result<(), VolitionError> {
        let old_index = self
            .light_index(id)
            .ok_or_else(|| edit_error("Light ID does not exist", id))?;
        if new_index >= self.light_entries.len() {
            return Err(edit_error("Light reorder index is out of range", id));
        }
        if old_index == new_index {
            return Ok(());
        }
        let mut entries = self.light_entries.clone();
        let entry = entries.remove(old_index);
        entries.insert(new_index, entry);
        let block = light_block_from_entries(&mut entries).ok_or_else(|| {
            VolitionError::UnexpectedValue {
                desc: "Could not serialize the reordered light block",
                got: 0,
            }
        })?;
        self.commit_light_entries(entries, block);
        self.mark_dirty();
        Ok(())
    }

    fn commit_light_entries(&mut self, entries: Vec<LightEntry>, block: LightBlock) {
        self.data.lights = Some(block.to_bytes());
        self.light_block = Some(block);
        self.light_entries = entries;
    }

    pub fn mark_geometry_dirty(&mut self) {
        self.geometry_dirty = true;
        self.mark_dirty();
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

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
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document() -> ChunkDocument {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../project/tests/fixtures/synthetic_chunk.chunk_pc");
        let bytes = std::fs::read(&path).unwrap();
        let data = RawChunk::from_bytes(&bytes).unwrap();
        let geometry = data.static_geometry().unwrap();
        ChunkDocument::new(data, geometry, path).unwrap()
    }

    fn ids(document: &ChunkDocument) -> Vec<LightId> {
        document
            .light_entries()
            .iter()
            .map(|entry| entry.id())
            .collect()
    }

    #[test]
    fn light_ids_survive_reorder_delete_and_add() {
        let mut document = document();
        let original_ids = ids(&document);
        assert!(original_ids.len() >= 2, "fixture needs two lights");
        let first = original_ids[0];
        let second = original_ids[1];
        let first_data = document.light_data(first).unwrap();

        document.reorder_light(first, 1).unwrap();
        assert_eq!(ids(&document), vec![second, first]);
        assert_eq!(document.light_index(first), Some(1));
        assert_eq!(
            document.light_data(first).unwrap().data.to_bytes(),
            first_data.data.to_bytes()
        );

        document.delete_light(second).unwrap();
        let added = document.add_light(first_data).unwrap();
        assert!(!original_ids.contains(&added));
        assert_eq!(ids(&document), vec![first, added]);
        assert_eq!(document.light_index(first), Some(0));
        assert_eq!(document.light_index(added), Some(1));
    }

    #[test]
    fn duplicate_light_gets_a_fresh_identity() {
        let mut document = document();
        let original = document.light_entries()[0].id();
        let duplicated = document.duplicate_light(original).unwrap();
        assert_ne!(original, duplicated);
        assert_eq!(
            document.light_data(original).unwrap().data.to_bytes(),
            document.light_data(duplicated).unwrap().data.to_bytes()
        );
        assert_eq!(
            document.light_data(original).unwrap().name,
            document.light_data(duplicated).unwrap().name
        );
    }

    #[test]
    fn invalid_edits_leave_document_unchanged() {
        let mut document = document();
        let id = document.light_entries()[0].id();
        let original_block = document.data().lights.clone();
        let original_ids = ids(&document);

        let mut invalid = document.light_data(id).unwrap();
        invalid.data.position.x = f32::NAN;
        assert!(document.update_light(id, invalid).is_err());
        assert_eq!(document.data().lights, original_block);
        assert_eq!(ids(&document), original_ids);
        assert!(!document.is_dirty());

        let mut invalid = document.light_data(id).unwrap();
        invalid.data.inner_radius = -1.0;
        assert!(document.update_light(id, invalid).is_err());
        assert_eq!(document.data().lights, original_block);
        assert!(!document.is_dirty());

        assert!(document.reorder_light(id, usize::MAX).is_err());
        assert_eq!(document.data().lights, original_block);
        assert_eq!(ids(&document), original_ids);
        assert!(!document.is_dirty());
    }
}
