// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: 2025 sevonj
/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */

use crate::editor::ui::*;
use crate::sr2_godot::Chunk;
use godot::classes::control::SizeFlags;
use godot::prelude::*;

use godot::classes::{HBoxContainer, IMarginContainer, Label, MarginContainer, VBoxContainer};
use v_types::VolitionError;

#[derive(Debug, GodotClass)]
#[class(no_init, base=MarginContainer)]
pub struct MaterialInspector {
    chunk: Gd<Chunk>,
    mat_index: usize,

    ui_mat_checksum: Gd<UiTextField>,
    ui_shad_checksum: Gd<UiTextField>,
    //flags
    //unknown2
    ui_textures: Gd<VBoxContainer>,
    //unk_0x10
    //flags_0x12
    //runtime_0x14
    base: Base<MarginContainer>,
}

fn material_at(
    geometry: &v_types::ChunkGeometry,
    index: usize,
) -> Result<v_types::MaterialRearranged, VolitionError> {
    geometry
        .matlib
        .materials
        .get(index)
        .cloned()
        .ok_or(VolitionError::UnexpectedValue {
            desc: "Material index is out of range",
            got: i32::try_from(index).unwrap_or(i32::MAX),
        })
}

#[godot_api]
impl IMarginContainer for MaterialInspector {
    fn ready(&mut self) {
        self.base_mut().set_h_size_flags(SizeFlags::EXPAND_FILL);
        self.setup_ui();
    }
}

impl MaterialInspector {
    pub fn new(chunk: Gd<Chunk>, mat_index: usize) -> Result<Gd<Self>, VolitionError> {
        let material = material_at(&chunk.bind().geometry(), mat_index)?;

        let ui_mat_checksum =
            UiTextField::new_read_only("Material:", format!("{:#10X}", material.id).as_str());

        let ui_shad_checksum =
            UiTextField::new_read_only("Shader:", format!("{:#10X}", material.shader).as_str());

        let ui_textures = VBoxContainer::new_alloc();

        Ok(Gd::from_init_fn(|base| Self {
            chunk,
            mat_index,
            ui_mat_checksum,
            ui_shad_checksum,
            ui_textures,
            base,
        }))
    }

    pub fn setup_ui(&mut self) {
        let mut main_vbox = VBoxContainer::new_alloc();
        main_vbox.set_name("main_vbox");
        self.base_mut().add_child(&main_vbox);

        let mut ui_mat_checksum = self.ui_mat_checksum.clone();
        ui_mat_checksum.set_name("ui_mat_checksum");
        main_vbox.add_child(&ui_mat_checksum);

        let mut ui_shad_checksum = self.ui_shad_checksum.clone();
        ui_shad_checksum.set_name("ui_shad_checksum");
        main_vbox.add_child(&ui_shad_checksum);

        let mut ui_textures = self.ui_textures.clone();
        ui_textures.set_name("ui_textures");
        ui_textures.set_h_size_flags(SizeFlags::EXPAND_FILL);

        let mat = match material_at(&self.chunk.bind().geometry(), self.mat_index) {
            Ok(mat) => mat,
            Err(error) => {
                godot_error!("{error}");
                return;
            }
        };

        for (idx, tex) in mat.textures.iter().enumerate() {
            match UiTextureEntry::new(idx, tex, &self.chunk.bind().geometry()) {
                Ok(Some(entry)) => ui_textures.add_child(&entry),
                Ok(None) => {}
                Err(error) => {
                    godot_error!("{error}");
                    return;
                }
            }
        }

        main_vbox.add_child(&ui_textures);
    }
}

#[derive(Debug, GodotClass)]
#[class(no_init, base=HBoxContainer)]
struct UiTextureEntry {
    _ui_field: Gd<Label>,
    _ui_texture: Gd<UiTextField>,
    _ui_flags: Gd<UiTextField>,
    base: Base<HBoxContainer>,
}

impl UiTextureEntry {
    pub fn new(
        idx: usize,
        data: &v_types::MaterialTextureEntry,
        chunk: &v_types::ChunkGeometry,
    ) -> Result<Option<Gd<Self>>, VolitionError> {
        if data.is_placeholder() {
            return Ok(None);
        }
        let index = usize::try_from(data.index).map_err(|_| VolitionError::UnexpectedValue {
            desc: "Texture index is negative",
            got: data.index as i32,
        })?;
        if data.flags < 0 {
            return Err(VolitionError::UnexpectedValue {
                desc: "Texture entry has invalid flags",
                got: data.flags as i32,
            });
        }
        let texture_name =
            chunk
                .texture_names
                .get(index)
                .cloned()
                .ok_or(VolitionError::UnexpectedValue {
                    desc: "Texture index is out of range",
                    got: data.index as i32,
                })?;

        let mut vbox = VBoxContainer::new_alloc();
        vbox.set_h_size_flags(SizeFlags::EXPAND_FILL);

        let mut ui_field = Label::new_alloc();
        ui_field.set_text(format!("Field {idx}: TODO").as_str());
        vbox.add_child(&ui_field);

        let ui_texture = UiTextField::new_read_only("Texture:", texture_name.as_str());
        vbox.add_child(&ui_texture);

        let ui_flags = UiTextField::new_read_only("Flags:", format!("{:#6X}", data.flags).as_str());
        vbox.add_child(&ui_flags);

        let mut this = Gd::from_init_fn(|base| Self {
            _ui_field: ui_field,
            _ui_texture: ui_texture,
            _ui_flags: ui_flags,
            base,
        });

        this.set_h_size_flags(SizeFlags::EXPAND_FILL);
        this.add_child(&vbox);
        Ok(Some(this))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn geometry() -> v_types::ChunkGeometry {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../project/tests/fixtures/synthetic_chunk.chunk_pc");
        let bytes = std::fs::read(path).unwrap();
        v_types::Chunk::from_bytes(&bytes)
            .unwrap()
            .static_geometry()
            .unwrap()
    }

    #[test]
    fn invalid_material_index_is_an_error() {
        let error = material_at(&geometry(), 0).unwrap_err();
        assert!(error.to_string().contains("Material index"));
    }

    #[test]
    fn invalid_texture_index_is_an_error() {
        let entry = v_types::MaterialTextureEntry { index: 0, flags: 0 };
        let error = UiTextureEntry::new(0, &entry, &geometry()).unwrap_err();
        assert!(error.to_string().contains("Texture index"));
    }

    #[test]
    fn unused_texture_entries_are_skipped() {
        let entry = v_types::MaterialTextureEntry::placeholder();
        assert!(UiTextureEntry::new(0, &entry, &geometry())
            .unwrap()
            .is_none());
    }
}
