// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: 2025 sevonj
/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */

use godot::classes::control::SizeFlags;
use godot::prelude::*;

use godot::classes::{ButtonGroup, IVBoxContainer, VBoxContainer};

use crate::editor::ui::UiListButton;
use crate::sr2_godot::Chunk;

#[derive(Debug, GodotClass)]
#[class(no_init, base=VBoxContainer)]
pub struct MaterialBrowser {
    chunk: Gd<Chunk>,
    button_group: Gd<ButtonGroup>,
    selected: Option<usize>,

    base: Base<VBoxContainer>,
}

#[godot_api]
impl IVBoxContainer for MaterialBrowser {
    fn ready(&mut self) {
        self.base_mut().set_h_size_flags(SizeFlags::EXPAND_FILL);
        self.refresh();
    }
}

#[godot_api]
impl MaterialBrowser {
    #[signal]
    fn selected(idx: u32);
}

impl MaterialBrowser {
    pub fn new(chunk: Gd<Chunk>) -> Gd<Self> {
        Gd::from_init_fn(|base| Self {
            chunk,
            button_group: ButtonGroup::new_gd(),
            selected: None,
            base,
        })
    }

    pub fn select(&mut self, index: usize) {
        self.set_selection(Some(index));
    }

    pub fn clear_selection(&mut self) {
        self.set_selection(None);
    }

    fn set_selection(&mut self, selected: Option<usize>) {
        self.selected = selected;
        let children = self.base().get_children();
        for (child_index, child) in children.iter_shared().enumerate() {
            let Ok(mut button) = child.try_cast::<UiListButton>() else {
                continue;
            };
            button.set_pressed_no_signal(Some(child_index) == selected);
        }
    }

    pub fn refresh(&mut self) {
        let material_count = self.chunk.bind().geometry().matlib.materials.len();
        if self.selected.is_some_and(|index| index >= material_count) {
            self.selected = None;
        }
        let selected = self.selected;
        let children = self.base().get_children();
        for mut child in children.iter_shared() {
            self.base_mut().remove_child(&child);
            child.queue_free();
        }

        let chunk = self.chunk.clone();
        let button_group = self.button_group.clone();
        for (i, mat) in chunk.bind().geometry().matlib.materials.iter().enumerate() {
            let mat_id = format!("{:#10X}", mat.id);

            let mut button = UiListButton::new(&mat_id);
            button.set_toggle_mode(true);
            button.set_button_group(&button_group);
            button.set_pressed_no_signal(selected == Some(i));
            button.connect(
                "pressed",
                &Callable::from_object_method(&self.to_gd(), "emit_signal")
                    .bind(&[Variant::from("selected"), Variant::from(i as u32)]),
            );
            self.base_mut().add_child(&button);
        }
    }
}
