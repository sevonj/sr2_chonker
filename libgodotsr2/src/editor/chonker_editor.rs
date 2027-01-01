// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: 2025 sevonj
/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */

use godot::prelude::*;

use std::path::PathBuf;

use godot::classes::{
    control::{LayoutPreset, MouseFilter, SizeFlags},
    file_dialog::{Access, FileMode},
    ConfirmationDialog, Control, FileDialog, HBoxContainer, InputEvent, InputEventKey, Label,
    LineEdit, MarginContainer, MenuButton, Node, PanelContainer, PhysicsRayQueryParameters3D,
    PopupMenu, SpinBox, StyleBox, SubViewport, SubViewportContainer, TextEdit, VBoxContainer,
};
use godot::global::Key;

use super::materials::{MaterialBrowser, MaterialInspector};
use super::ui::{BrowserTab, LightBrowser, LightInspector, ObjectBrowser, UiBrowser, UiInspector};
use super::{
    viewport_ui_root::ViewportUiRoot, CameraRigOrbit, Gizmo3D, GizmoDragResult, GizmoMode,
    SceneGrid, ViewportCameraPanel,
};
use super::{SceneAxisLines, ViewportVisibilityPanel};
use crate::sr2_godot::{
    Chunk, LightId, LightParamsClipboard, RenderLayer, Sr2Light, Sr2LightData, Sr2Object,
    LIGHT_PICK_COLLISION_LAYER, OBJECT_PICK_COLLISION_LAYER,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SelectionTarget {
    Object(usize),
    Light(LightId),
    Material(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DocumentAction {
    Close,
    Open(String),
    Quit,
    Reload,
}

const FILE_OPEN_ID: i32 = 0;
const FILE_SAVE_AS_ID: i32 = 1;
const FILE_CLOSE_ID: i32 = 2;
const FILE_QUIT_ID: i32 = 3;
const FILE_DISCARD_ID: i32 = 4;
const SAVE_AS_ITEM_INDEX: i32 = 1;
const CLOSE_ITEM_INDEX: i32 = 2;
const DISCARD_ITEM_INDEX: i32 = 4;
const VIEWPORT_ADD_LIGHT_ID: i32 = 0;

/// The root [Node] of an
#[derive(Debug, GodotClass)]
#[class(base=Node)]
pub struct ChonkerEditor {
    edited_chunk: Option<Gd<Chunk>>,
    selected: Option<SelectionTarget>,
    light_clipboard: Option<LightParamsClipboard>,
    parent_pick: Option<LightId>,
    bbox_object: Option<usize>,
    hovered: Option<SelectionTarget>,

    scn_camera: Gd<CameraRigOrbit>,
    scn_grid: Gd<SceneGrid>,
    scn_axis: Gd<SceneAxisLines>,
    scn_gizmo: Gd<Gizmo3D>,

    ui_hbox: Gd<HBoxContainer>,
    file_menu: Gd<MenuButton>,
    add_light_menu: Gd<MenuButton>,
    open_dialog: Gd<FileDialog>,
    save_dialog: Gd<FileDialog>,
    unsaved_dialog: Gd<ConfirmationDialog>,
    pending_action: Option<DocumentAction>,
    viewport_context_menu: Gd<PopupMenu>,
    ui_browser: Gd<UiBrowser>,
    material_browser: Option<Gd<MaterialBrowser>>,
    object_browser: Option<Gd<ObjectBrowser>>,
    light_browser: Option<Gd<LightBrowser>>,
    ui_inspector: Gd<UiInspector>,

    viewport_margin: Gd<MarginContainer>,
    viewport_cont: Gd<SubViewportContainer>,
    viewport_ui: Gd<ViewportUiRoot>,
    hovered_label: Gd<Label>,
    viewport: Gd<SubViewport>,

    base: Base<Node>,
}

#[godot_api]
impl INode for ChonkerEditor {
    fn init(base: Base<Self::Base>) -> Self {
        Self {
            edited_chunk: None,
            selected: None,
            light_clipboard: None,
            parent_pick: None,
            bbox_object: None,
            hovered: None,

            scn_camera: CameraRigOrbit::new_alloc(),
            scn_grid: SceneGrid::new_alloc(),
            scn_axis: SceneAxisLines::new_alloc(),
            scn_gizmo: Gizmo3D::new_alloc(),

            ui_hbox: HBoxContainer::new_alloc(),
            file_menu: MenuButton::new_alloc(),
            add_light_menu: MenuButton::new_alloc(),
            open_dialog: FileDialog::new_alloc(),
            save_dialog: FileDialog::new_alloc(),
            unsaved_dialog: ConfirmationDialog::new_alloc(),
            pending_action: None,
            viewport_context_menu: PopupMenu::new_alloc(),
            ui_browser: UiBrowser::new_alloc(),
            material_browser: None,
            object_browser: None,
            light_browser: None,
            ui_inspector: UiInspector::new_alloc(),

            viewport_margin: MarginContainer::new_alloc(),
            viewport_cont: SubViewportContainer::new_alloc(),
            viewport_ui: ViewportUiRoot::new_alloc(),
            hovered_label: Label::new_alloc(),
            viewport: SubViewport::new_alloc(),

            base,
        }
    }

    fn ready(&mut self) {
        self.setup_scene();
        self.setup_ui();
        self.setup_viewport_ui();

        let Some(mut vport) = self.base().get_viewport() else {
            godot_error!("Couldn't get viewport!");
            return;
        };
        vport.connect(
            "files_dropped",
            &Callable::from_object_method(&self.to_gd(), "on_files_dropped"),
        );
    }

    fn input(&mut self, event: Gd<InputEvent>) {
        let Ok(event) = event.try_cast::<InputEventKey>() else {
            return;
        };
        if !event.is_pressed() || event.is_echo() {
            return;
        }
        let keycode = event.get_keycode();
        let physical_keycode = event.get_physical_keycode();
        let ctrl_pressed = event.is_ctrl_pressed();
        let shift_pressed = event.is_shift_pressed();
        let escape_pressed = keycode == Key::ESCAPE || physical_keycode == Key::ESCAPE;
        if self.shortcut_input_blocked() {
            return;
        }
        if escape_pressed && self.parent_pick.is_some() {
            self.cancel_parent_pick();
            return;
        }
        if ctrl_pressed && !shift_pressed && (keycode == Key::O || physical_keycode == Key::O) {
            self.show_open_dialog();
            return;
        }
        if ctrl_pressed && shift_pressed && (keycode == Key::S || physical_keycode == Key::S) {
            self.show_save_dialog();
            return;
        }
        if ctrl_pressed && !shift_pressed && (keycode == Key::W || physical_keycode == Key::W) {
            self.request_close();
            return;
        }
        if ctrl_pressed && !shift_pressed && (keycode == Key::Q || physical_keycode == Key::Q) {
            self.request_quit();
            return;
        }

        let viewport_shortcut = self.viewport_shortcut_allowed();
        if ctrl_pressed && !shift_pressed && (keycode == Key::C || physical_keycode == Key::C) {
            if viewport_shortcut {
                self.copy_light_params();
            }
            return;
        }
        if ctrl_pressed && !shift_pressed && (keycode == Key::V || physical_keycode == Key::V) {
            if viewport_shortcut {
                self.paste_light_params();
            }
            return;
        }
        if shift_pressed && (keycode == Key::A || physical_keycode == Key::A) {
            if viewport_shortcut {
                self.show_viewport_context_menu();
            }
            return;
        }
        if shift_pressed && (keycode == Key::D || physical_keycode == Key::D) {
            if viewport_shortcut {
                self.duplicate_selected_light();
            }
            return;
        }
        if keycode == Key::DELETE || physical_keycode == Key::DELETE {
            if viewport_shortcut {
                self.delete_selected_light();
            }
            return;
        }
        if keycode == Key::F || physical_keycode == Key::F {
            if viewport_shortcut {
                self.center_camera_on_selection();
            }
            return;
        }
        if keycode == Key::G || physical_keycode == Key::G {
            if viewport_shortcut {
                self.scn_gizmo.bind_mut().set_mode(GizmoMode::Translate);
            }
            return;
        }
        if keycode == Key::R || physical_keycode == Key::R {
            if viewport_shortcut {
                self.scn_gizmo.bind_mut().set_mode(GizmoMode::Rotate);
            }
            return;
        }
        if keycode != Key::ESCAPE && physical_keycode != Key::ESCAPE {
            return;
        }
        if self.scn_gizmo.bind_mut().cancel_drag() {
            return;
        }
        if viewport_shortcut {
            self.deselect();
        }
    }
}

#[godot_api]
impl ChonkerEditor {
    #[func]
    fn on_files_dropped(&mut self, files: PackedStringArray) {
        if files.len() != 1 {
            godot_warn!("Expected exactly one file, got {}", files.len());
            return;
        }
        self.request_open(files[0].to_string());
    }

    #[func]
    fn on_file_menu_id_pressed(&mut self, id: i32) {
        match id {
            FILE_OPEN_ID => self.show_open_dialog(),
            FILE_SAVE_AS_ID => self.show_save_dialog(),
            FILE_CLOSE_ID => self.request_close(),
            FILE_QUIT_ID => self.request_quit(),
            FILE_DISCARD_ID => self.request_reload(),
            _ => {}
        }
    }

    #[func]
    fn on_open_file_selected(&mut self, path: GString) {
        self.request_open(path.to_string());
    }

    #[func]
    fn on_save_file_selected(&mut self, path: GString) {
        if let Err(error) = self.save_chunk(path.to_string()) {
            godot_error!("{error}");
            return;
        }
        if let Some(action) = self.pending_action.take() {
            self.perform_action(action);
        }
    }

    #[func]
    fn on_unsaved_save(&mut self) {
        self.unsaved_dialog.clone().hide();
        self.show_save_dialog();
    }

    #[func]
    fn on_unsaved_cancel(&mut self) {
        self.pending_action = None;
        self.unsaved_dialog.clone().hide();
    }

    #[func]
    fn on_unsaved_custom_action(&mut self, _action: StringName) {
        self.on_unsaved_discard();
    }

    #[func]
    fn on_unsaved_discard(&mut self) {
        self.unsaved_dialog.clone().hide();
        if let Some(action) = self.pending_action.take() {
            self.perform_action(action);
        }
    }

    #[func]
    fn on_save_dialog_canceled(&mut self) {
        self.pending_action = None;
    }

    #[func]
    fn request_close(&mut self) {
        self.request_action(DocumentAction::Close);
    }

    #[func]
    fn request_reload(&mut self) {
        self.request_action(DocumentAction::Reload);
    }

    #[func]
    fn request_quit(&mut self) {
        self.request_action(DocumentAction::Quit);
    }

    #[func]
    fn is_dirty(&self) -> bool {
        self.chunk_is_dirty()
    }

    #[func]
    fn on_chunk_changed(&mut self) {
        self.update_file_menu();
    }

    #[func]
    fn on_light_edit_started(&mut self) {
        self.cancel_parent_pick();
        self.scn_gizmo.bind_mut().cancel_drag();
    }

    #[func]
    fn on_viewport_context_menu_id_pressed(&mut self, id: i32) {
        if id != VIEWPORT_ADD_LIGHT_ID {
            return;
        }
        self.cancel_parent_pick();
        self.scn_gizmo.bind_mut().cancel_drag();
        let Some(mut chunk) = self.edited_chunk.clone() else {
            return;
        };
        let position = self.scn_camera.get_global_position();
        let added = chunk.bind_mut().add_light(Sr2LightData::new(position));
        let id = match added {
            Ok(id) => id,
            Err(error) => {
                godot_warn!("Could not add light: {error}");
                return;
            }
        };
        self.inspect_light_from_viewport(id);
    }

    #[func]
    fn inspect_material(&mut self, index: u32) {
        let Some(chunk) = self.edited_chunk.clone() else {
            return;
        };
        let inspector = match MaterialInspector::new(chunk, index as usize) {
            Ok(inspector) => inspector,
            Err(error) => {
                godot_warn!("{error}");
                return;
            }
        };
        self.scn_gizmo.bind_mut().cancel_drag();
        self.ui_inspector.bind_mut().set_inspector(inspector);
        self.select(SelectionTarget::Material(index as usize));
    }

    #[func]
    fn inspect_object(&mut self, index: u32) {
        self.inspect_object_impl(index, true);
    }

    fn inspect_object_from_viewport(&mut self, index: u32) {
        self.inspect_object_impl(index, false);
    }

    fn inspect_object_impl(&mut self, index: u32, focus_camera: bool) {
        let Some(chunk) = self.edited_chunk.clone() else {
            return;
        };
        let object = {
            let chunk = chunk.bind();
            chunk.objects().get(index as usize).cloned()
        };
        let Some(object) = object else {
            godot_warn!("Invalid object index: {index}");
            return;
        };
        self.scn_gizmo.bind_mut().cancel_drag();
        self.ui_inspector.bind_mut().clear_inspector();
        let center = object.bind().focus_position();
        self.select(SelectionTarget::Object(index as usize));
        if focus_camera {
            self.scn_camera.set_global_position(center);
        }
    }

    #[func]
    fn on_viewport_clicked(&mut self, position: Vector2) {
        if let Some(mut viewport) = self.base().get_viewport() {
            viewport.gui_release_focus();
        }
        if let Some(light_id) = self.parent_pick {
            let object_index = self.pick_object(position);
            self.cancel_parent_pick();
            if let Some(index) = object_index {
                self.apply_parent_pick(light_id, index);
            }
            return;
        }
        if self.scn_gizmo.bind().is_dragging() {
            return;
        }
        let camera = self.scn_camera.bind().camera.clone();
        if self.scn_gizmo.bind_mut().begin_drag(position, &camera) {
            return;
        }
        match self.pick_target(position) {
            Some(SelectionTarget::Object(index)) => self.inspect_object_from_viewport(index as u32),
            Some(SelectionTarget::Light(id)) => self.inspect_light_from_viewport(id),
            Some(SelectionTarget::Material(index)) => self.inspect_material(index as u32),
            None => {
                self.set_hovered(None);
                self.deselect();
            }
        }
    }

    #[func]
    fn on_viewport_mouse_moved(&mut self, position: Vector2) {
        if self.parent_pick.is_some() {
            let target = self.pick_object(position).map(SelectionTarget::Object);
            self.set_hovered(target);
            return;
        }
        let camera = self.scn_camera.bind().camera.clone();
        let gizmo_hovered = {
            let mut gizmo = self.scn_gizmo.bind_mut();
            if gizmo.is_dragging() {
                gizmo.drag_to(position, &camera);
                return;
            }
            gizmo.update_hover(position, &camera)
        };
        self.set_hovered(if gizmo_hovered {
            None
        } else {
            self.pick_target(position)
        });
    }

    #[func]
    fn on_viewport_mouse_released(&mut self, _position: Vector2) {
        if self.parent_pick.is_some() {
            return;
        }
        let Some(outcome) = self.scn_gizmo.bind_mut().finish_drag() else {
            return;
        };
        match outcome {
            GizmoDragResult::Translate {
                original_position,
                new_position,
            } => {
                if new_position.distance_to(original_position) <= f32::EPSILON {
                    return;
                }
                let Some(SelectionTarget::Light(id)) = self.selected else {
                    self.scn_gizmo
                        .bind_mut()
                        .restore_position(original_position);
                    return;
                };
                let Some(mut chunk) = self.edited_chunk.clone() else {
                    self.scn_gizmo
                        .bind_mut()
                        .restore_position(original_position);
                    return;
                };
                if let Err(error) = chunk.bind_mut().move_light(id, new_position) {
                    self.scn_gizmo
                        .bind_mut()
                        .restore_position(original_position);
                    godot_warn!("Could not move light {id}: {error}");
                    return;
                }
                self.refresh_light_inspector(id);
            }
            GizmoDragResult::Rotate {
                original_data,
                new_data,
            } => {
                let unchanged = new_data.rotation == original_data.rotation
                    && new_data.unk_0x30 == original_data.unk_0x30
                    && new_data.unk_0x34 == original_data.unk_0x34
                    && new_data.unk_0x38 == original_data.unk_0x38;
                if unchanged {
                    return;
                }
                let Some(SelectionTarget::Light(id)) = self.selected else {
                    self.scn_gizmo.bind_mut().restore_data(&original_data);
                    return;
                };
                let Some(mut chunk) = self.edited_chunk.clone() else {
                    self.scn_gizmo.bind_mut().restore_data(&original_data);
                    return;
                };
                let direction = [new_data.unk_0x30, new_data.unk_0x34, new_data.unk_0x38];
                if let Err(error) = chunk
                    .bind_mut()
                    .rotate_light(id, new_data.rotation, direction)
                {
                    self.scn_gizmo.bind_mut().restore_data(&original_data);
                    godot_warn!("Could not rotate light {id}: {error}");
                    return;
                }
                self.refresh_light_inspector(id);
            }
        }
    }

    #[func]
    fn clear_hover(&mut self) {
        self.scn_gizmo.bind_mut().clear_hover();
        self.set_hovered(None);
    }

    #[func]
    fn deselect(&mut self) {
        self.cancel_parent_pick();
        self.scn_gizmo.bind_mut().cancel_drag();
        if let Some(selected) = self.selected.take() {
            self.set_target_selected(selected, false);
        }
        self.update_selection_bbox();
        self.update_gizmo_target();
        self.clear_browser_selection();
        self.ui_inspector.bind_mut().clear_inspector();
    }

    fn duplicate_selected_light(&mut self) {
        self.cancel_parent_pick();
        self.scn_gizmo.bind_mut().cancel_drag();
        let Some(SelectionTarget::Light(id)) = self.selected else {
            return;
        };
        let Some(mut chunk) = self.edited_chunk.clone() else {
            return;
        };
        let new_id = match chunk.bind_mut().duplicate_light(id) {
            Ok(id) => id,
            Err(error) => {
                godot_warn!("Could not duplicate light {id}: {error}");
                return;
            }
        };
        self.set_hovered(None);
        self.inspect_light_from_viewport(new_id);
    }

    #[func]
    fn copy_light_params(&mut self) {
        let Some(SelectionTarget::Light(id)) = self.selected else {
            return;
        };
        let Some(chunk) = self.edited_chunk.clone() else {
            return;
        };
        self.light_clipboard = chunk.bind().copy_light_params(id);
    }

    #[func]
    fn paste_light_params(&mut self) {
        self.cancel_parent_pick();
        self.scn_gizmo.bind_mut().cancel_drag();
        let Some(SelectionTarget::Light(id)) = self.selected else {
            return;
        };
        let Some(source) = self.light_clipboard.clone() else {
            return;
        };
        let Some(mut chunk) = self.edited_chunk.clone() else {
            return;
        };
        if let Err(error) = chunk.bind_mut().paste_light_params(&source, id) {
            godot_warn!("Could not paste light params onto light {id}: {error}");
            return;
        }
        self.refresh_light_inspector(id);
    }

    fn delete_selected_light(&mut self) {
        self.cancel_parent_pick();
        self.scn_gizmo.bind_mut().cancel_drag();
        let Some(SelectionTarget::Light(id)) = self.selected else {
            return;
        };
        let Some(mut chunk) = self.edited_chunk.clone() else {
            return;
        };
        if chunk.bind().light_by_id(id).is_none() {
            return;
        }
        if let Err(error) = chunk.bind_mut().delete_light(id) {
            godot_warn!("Could not delete light {id}: {error}");
            return;
        }
        self.set_hovered(None);
        self.deselect();
    }

    #[func]
    fn inspect_light(&mut self, index: u32) {
        let id = self
            .edited_chunk
            .as_ref()
            .and_then(|chunk| chunk.bind().light_id_at(index as usize));
        let Some(id) = id else {
            godot_warn!("Invalid light index: {index}");
            return;
        };
        self.inspect_light_impl(id, true);
    }

    #[func]
    fn inspect_light_id(&mut self, id: i64) {
        self.inspect_light_impl(id as LightId, true);
    }

    fn inspect_light_from_viewport(&mut self, id: LightId) {
        self.inspect_light_impl(id, false);
    }

    fn inspect_light_impl(&mut self, id: LightId, focus_camera: bool) {
        let Some(chunk) = self.edited_chunk.clone() else {
            return;
        };
        let light = chunk.bind().light_by_id(id);
        let Some(light) = light else {
            godot_warn!("Invalid light ID: {id}");
            return;
        };
        self.scn_gizmo.bind_mut().cancel_drag();
        self.set_light_inspector(chunk.clone(), id);
        let center = light.bind().focus_position();
        self.select(SelectionTarget::Light(id));
        if focus_camera {
            self.scn_camera.set_global_position(center);
        }
    }

    #[func]
    fn on_light_parent_changed(&mut self, id: i64) {
        self.update_selection_bbox();
        self.refresh_light_inspector(id as LightId);
    }

    #[func]
    fn on_parent_selected(&mut self, index: u32) {
        self.inspect_object(index);
    }

    #[func]
    fn on_parent_pick_requested(&mut self, id: i64) {
        let Ok(id) = u64::try_from(id) else {
            return;
        };
        if self.selected != Some(SelectionTarget::Light(id))
            || self
                .edited_chunk
                .as_ref()
                .and_then(|chunk| chunk.bind().light_by_id(id))
                .is_none()
        {
            godot_warn!("Cannot pick a parent for light {id}");
            return;
        }
        if let Some(mut viewport) = self.base().get_viewport() {
            viewport.gui_release_focus();
        }
        self.scn_gizmo.bind_mut().cancel_drag();
        self.parent_pick = Some(id);
        self.set_hovered(None);
    }

    #[func]
    fn parent_pick_active(&self) -> bool {
        self.parent_pick.is_some()
    }
}

impl ChonkerEditor {
    fn center_camera_on_selection(&mut self) {
        let Some(target) = self.selected else {
            return;
        };
        let Some(chunk) = self.edited_chunk.clone() else {
            return;
        };
        let center = {
            let chunk = chunk.bind();
            match target {
                SelectionTarget::Object(index) => chunk
                    .objects()
                    .get(index)
                    .map(|object| object.bind().focus_position()),
                SelectionTarget::Light(id) => chunk
                    .light_by_id(id)
                    .map(|light| light.bind().focus_position()),
                SelectionTarget::Material(_) => None,
            }
        };
        if let Some(center) = center {
            self.scn_camera.set_global_position(center);
        }
    }

    fn update_gizmo_target(&mut self) {
        let target = match self.selected {
            Some(SelectionTarget::Light(id)) => self
                .edited_chunk
                .clone()
                .and_then(|chunk| chunk.bind().light_by_id(id)),
            _ => None,
        };
        self.scn_gizmo.bind_mut().set_target(target);
    }

    fn refresh_light_inspector(&mut self, id: LightId) {
        let Some(chunk) = self.edited_chunk.clone() else {
            return;
        };
        self.set_light_inspector(chunk, id);
    }

    fn set_light_inspector(&mut self, chunk: Gd<Chunk>, id: LightId) {
        let mut inspector = LightInspector::new(chunk, id);
        inspector.connect(
            "edit_started",
            &Callable::from_object_method(&self.to_gd(), "on_light_edit_started"),
        );
        inspector.connect(
            "parent_changed",
            &Callable::from_object_method(&self.to_gd(), "on_light_parent_changed"),
        );
        inspector.connect(
            "parent_selected",
            &Callable::from_object_method(&self.to_gd(), "on_parent_selected"),
        );
        inspector.connect(
            "parent_pick_requested",
            &Callable::from_object_method(&self.to_gd(), "on_parent_pick_requested"),
        );
        self.ui_inspector.bind_mut().set_inspector(inspector);
    }

    fn cancel_parent_pick(&mut self) {
        if self.parent_pick.take().is_some() {
            self.set_hovered(None);
        }
    }

    fn apply_parent_pick(&mut self, light_id: LightId, object_index: usize) {
        let Ok(parent) = i32::try_from(object_index) else {
            godot_warn!("Parent object index is out of range: {object_index}");
            return;
        };
        let Some(mut chunk) = self.edited_chunk.clone() else {
            return;
        };
        if let Err(error) = chunk.bind_mut().set_light_parent(light_id, parent) {
            godot_warn!("Could not set parent for light {light_id}: {error}");
            self.refresh_light_inspector(light_id);
            return;
        }
        self.select(SelectionTarget::Light(light_id));
        self.refresh_light_inspector(light_id);
    }

    fn shortcut_input_blocked(&self) -> bool {
        if self.open_dialog.is_visible()
            || self.save_dialog.is_visible()
            || self.unsaved_dialog.is_visible()
            || self.viewport_context_menu.is_visible()
        {
            return true;
        }
        let file_menu = self.file_menu.clone();
        if let Some(popup) = file_menu.get_popup() {
            if popup.is_visible() {
                return true;
            }
        }

        let Some(viewport) = self.base().get_viewport() else {
            return true;
        };
        let Some(focus) = viewport.gui_get_focus_owner() else {
            return false;
        };
        focus.clone().try_cast::<LineEdit>().is_ok()
            || focus.clone().try_cast::<TextEdit>().is_ok()
            || focus.clone().try_cast::<SpinBox>().is_ok()
    }

    fn viewport_shortcut_allowed(&self) -> bool {
        if self.parent_pick.is_some() {
            return false;
        }
        if !self.mouse_is_over_viewport() {
            return false;
        }
        let Some(viewport) = self.base().get_viewport() else {
            return false;
        };
        let Some(focus) = viewport.gui_get_focus_owner() else {
            return true;
        };
        let focus_node: Gd<Node> = focus.clone().upcast();
        !self.ui_hbox.is_ancestor_of(&focus_node)
    }

    fn mouse_is_over_viewport(&self) -> bool {
        let Some(viewport) = self.base().get_viewport() else {
            return false;
        };
        let mouse = viewport.get_mouse_position();
        if !self.viewport_cont.is_visible_in_tree()
            || !self.viewport_cont.get_global_rect().contains_point(mouse)
        {
            return false;
        }

        let children = self.viewport_ui.get_children();
        for child in children.iter_shared() {
            let Ok(control) = child.clone().try_cast::<Control>() else {
                continue;
            };
            if control.is_visible_in_tree()
                && control.get_mouse_filter() != MouseFilter::IGNORE
                && control.get_global_rect().contains_point(mouse)
            {
                return false;
            }
        }
        true
    }

    fn show_viewport_context_menu(&mut self) {
        if self.edited_chunk.is_none() {
            return;
        }
        let Some(viewport) = self.base().get_viewport() else {
            return;
        };
        let mouse = viewport.get_mouse_position();
        let screen_position = viewport.get_screen_transform() * mouse;
        let mut menu = self.viewport_context_menu.clone();
        menu.set_position(Vector2i::new(
            screen_position.x as i32,
            screen_position.y as i32,
        ));
        menu.popup();
    }

    fn clear_browser_selection(&self) {
        if let Some(mut browser) = self.material_browser.clone() {
            browser.bind_mut().clear_selection();
        }
        if let Some(mut browser) = self.object_browser.clone() {
            browser.bind_mut().clear_selection();
        }
        if let Some(mut browser) = self.light_browser.clone() {
            browser.bind_mut().clear_selection();
        }
    }

    fn selection_bbox_target(&self) -> Option<usize> {
        match self.selected {
            Some(SelectionTarget::Object(index)) => Some(index),
            Some(SelectionTarget::Light(id)) => {
                let chunk = self.edited_chunk.clone()?;
                let parent = {
                    let chunk = chunk.bind();
                    chunk
                        .light_by_id(id)
                        .map(|light| light.bind().parent_object_idx())
                }?;
                let index = usize::try_from(parent).ok()?;
                if chunk.bind().objects().get(index).is_some() {
                    Some(index)
                } else {
                    None
                }
            }
            Some(SelectionTarget::Material(_)) | None => None,
        }
    }

    fn object_at(&self, index: usize) -> Option<Gd<Sr2Object>> {
        let chunk = self.edited_chunk.clone()?;
        let object = {
            let chunk = chunk.bind();
            chunk.objects().get(index).cloned()
        };
        object
    }

    fn update_selection_bbox(&mut self) {
        let target = self.selection_bbox_target();
        if self.bbox_object == target {
            return;
        }
        if let Some(index) = self.bbox_object.take() {
            if let Some(mut object) = self.object_at(index) {
                object.bind_mut().set_bbox_selected(false);
            }
        }
        if let Some(index) = target {
            if let Some(mut object) = self.object_at(index) {
                object.bind_mut().set_bbox_selected(true);
                self.bbox_object = Some(index);
            }
        }
    }

    fn select(&mut self, target: SelectionTarget) {
        self.cancel_parent_pick();
        self.scn_gizmo.bind_mut().cancel_drag();
        if self.selected == Some(target) {
            self.sync_browser_selection(target);
            self.update_gizmo_target();
            self.update_selection_bbox();
            return;
        }
        if let Some(previous) = self.selected.take() {
            self.set_target_selected(previous, false);
        }
        self.set_target_selected(target, true);
        self.selected = Some(target);
        self.sync_browser_selection(target);
        self.update_gizmo_target();
        self.update_selection_bbox();
    }

    fn set_hovered(&mut self, target: Option<SelectionTarget>) {
        if self.hovered == target {
            self.update_hovered_label();
            return;
        }
        if let Some(previous) = self.hovered.take() {
            self.set_target_hovered(previous, false);
        }
        if let Some(target) = target {
            self.set_target_hovered(target, true);
            self.hovered = Some(target);
        }
        self.update_hovered_label();
    }

    fn update_hovered_label(&self) {
        let name = self.hovered.and_then(|target| {
            let chunk = self.edited_chunk.clone()?;
            let chunk = chunk.bind();
            match target {
                SelectionTarget::Object(index) => chunk.objects().get(index).map(|object| {
                    let object = object.bind();
                    let name = object.name();
                    if name.is_empty() {
                        format!("Object {index}")
                    } else {
                        name.to_string()
                    }
                }),
                SelectionTarget::Light(id) => chunk.light_by_id(id).map(|light| {
                    let light = light.bind();
                    let name = light.name();
                    if name.is_empty() {
                        let index = chunk.light_index(id).unwrap_or(0);
                        format!("Light {index}")
                    } else {
                        name.to_string()
                    }
                }),
                SelectionTarget::Material(_) => None,
            }
        });
        let mut label = self.hovered_label.clone();
        if self.parent_pick.is_some() {
            let text = match self.hovered {
                Some(SelectionTarget::Object(index)) => self
                    .object_at(index)
                    .map(|object| {
                        let name = object.bind().name().to_string();
                        if name.is_empty() {
                            format!("Object {index}")
                        } else {
                            name
                        }
                    })
                    .map(|name| format!("Parent: {name}"))
                    .unwrap_or_else(|| "Pick parent object (Esc to cancel)".to_string()),
                _ => "Pick parent object (Esc to cancel)".to_string(),
            };
            label.set_text(text.as_str());
            label.set_visible(true);
            return;
        }
        if let Some(name) = name {
            label.set_text(name.as_str());
            label.set_visible(true);
        } else {
            label.set_text("");
            label.set_visible(false);
        }
    }

    fn set_target_selected(&self, target: SelectionTarget, selected: bool) {
        let Some(chunk) = self.edited_chunk.clone() else {
            return;
        };
        match target {
            SelectionTarget::Object(index) => {
                let object = {
                    let chunk = chunk.bind();
                    chunk.objects().get(index).cloned()
                };
                if let Some(mut object) = object {
                    object.bind_mut().set_selected(selected);
                }
            }
            SelectionTarget::Light(id) => {
                let light = {
                    let chunk = chunk.bind();
                    chunk.light_by_id(id)
                };
                if let Some(mut light) = light {
                    light.bind_mut().set_selected(selected);
                }
            }
            SelectionTarget::Material(_) => {}
        }
    }

    fn set_target_hovered(&self, target: SelectionTarget, hovered: bool) {
        let Some(chunk) = self.edited_chunk.clone() else {
            return;
        };
        match target {
            SelectionTarget::Object(index) => {
                let object = {
                    let chunk = chunk.bind();
                    chunk.objects().get(index).cloned()
                };
                if let Some(mut object) = object {
                    object.bind_mut().set_hovered(hovered);
                }
            }
            SelectionTarget::Light(id) => {
                let light = {
                    let chunk = chunk.bind();
                    chunk.light_by_id(id)
                };
                if let Some(mut light) = light {
                    light.bind_mut().set_hovered(hovered);
                }
            }
            SelectionTarget::Material(_) => {}
        }
    }

    fn sync_browser_selection(&self, target: SelectionTarget) {
        let tab = match target {
            SelectionTarget::Object(_) => BrowserTab::Objects,
            SelectionTarget::Light(_) => BrowserTab::Lights,
            SelectionTarget::Material(_) => BrowserTab::Materials,
        };
        let mut ui_browser = self.ui_browser.clone();
        ui_browser.bind_mut().show_tab(tab);
        if let Some(mut browser) = self.material_browser.clone() {
            match target {
                SelectionTarget::Material(index) => browser.bind_mut().select(index),
                _ => browser.bind_mut().clear_selection(),
            }
        }
        if let Some(mut browser) = self.object_browser.clone() {
            match target {
                SelectionTarget::Object(index) => browser.bind_mut().select(index),
                _ => browser.bind_mut().clear_selection(),
            }
        }
        if let Some(mut browser) = self.light_browser.clone() {
            match target {
                SelectionTarget::Light(id) => browser.bind_mut().select(id),
                _ => browser.bind_mut().clear_selection(),
            }
        }
    }

    fn pick_target(&self, position: Vector2) -> Option<SelectionTarget> {
        self.pick_target_impl(position, false)
    }

    fn pick_object(&self, position: Vector2) -> Option<usize> {
        match self.pick_target_impl(position, true) {
            Some(SelectionTarget::Object(index)) => Some(index),
            _ => None,
        }
    }

    fn pick_target_impl(&self, position: Vector2, object_only: bool) -> Option<SelectionTarget> {
        let chunk = self.edited_chunk.clone()?;
        let camera = self.scn_camera.bind().camera.clone();
        let cull_mask = camera.get_cull_mask();

        let from = camera.project_ray_origin(position);
        let to = from + camera.project_ray_normal(position) * camera.get_far();

        let world = camera.get_world_3d()?;
        let mut space = world.get_direct_space_state()?;
        let mut query = PhysicsRayQueryParameters3D::new_gd();
        query.set_from(from);
        query.set_to(to);
        let mut pick_mask = if object_only {
            OBJECT_PICK_COLLISION_LAYER
        } else {
            OBJECT_PICK_COLLISION_LAYER | LIGHT_PICK_COLLISION_LAYER
        };
        if !camera.get_cull_mask_value(RenderLayer::Common.layer_number() as i32)
            && !camera.get_cull_mask_value(RenderLayer::Unknown.layer_number() as i32)
        {
            pick_mask &= !OBJECT_PICK_COLLISION_LAYER;
        }
        if !object_only && !camera.get_cull_mask_value(RenderLayer::Lights.layer_number() as i32) {
            pick_mask &= !LIGHT_PICK_COLLISION_LAYER;
        }
        if pick_mask == 0 {
            return None;
        }
        query.set_collision_mask(pick_mask);
        query.set_collide_with_areas(false);
        query.set_collide_with_bodies(true);

        let max_hits = {
            let chunk = chunk.bind();
            chunk
                .objects()
                .len()
                .saturating_add(chunk.lights().len())
                .saturating_add(1)
        };
        let mut excluded = Array::<Rid>::new();
        for _ in 0..max_hits {
            query.set_exclude(&excluded);
            let result = space.intersect_ray(&query);
            if result.is_empty() {
                return None;
            }
            let rid = result
                .get(&Variant::from("rid"))
                .and_then(|value| value.try_to::<Rid>().ok());
            let Some(rid) = rid else {
                return None;
            };
            let collider = result
                .get(&Variant::from("collider"))
                .and_then(|value| value.try_to::<Gd<Node>>().ok());
            if let Some(collider) = collider {
                if let Some(target) = self.selection_from_collider(&collider, &chunk, cull_mask) {
                    if !object_only || matches!(target, SelectionTarget::Object(_)) {
                        return Some(target);
                    }
                }
            }
            excluded.push(rid);
        }
        None
    }

    fn selection_from_collider(
        &self,
        collider: &Gd<Node>,
        chunk: &Gd<Chunk>,
        cull_mask: u32,
    ) -> Option<SelectionTarget> {
        let mut node = Some(collider.clone());
        while let Some(current) = node {
            if let Ok(object) = current.clone().try_cast::<Sr2Object>() {
                let id = object.instance_id();
                let index = {
                    let chunk = chunk.bind();
                    chunk
                        .objects()
                        .iter()
                        .position(|candidate| candidate.instance_id() == id)
                };
                let visible = object.bind().is_selectable_visible(cull_mask);
                return index.filter(|_| visible).map(SelectionTarget::Object);
            }
            if let Ok(light) = current.clone().try_cast::<Sr2Light>() {
                let id = light.bind().id();
                let visible = light.bind().is_selectable_visible(cull_mask);
                return visible.then_some(SelectionTarget::Light(id));
            }
            node = current.get_parent();
        }
        None
    }

    fn setup_scene(&mut self) {
        let mut scn_camera = self.scn_camera.clone();
        scn_camera
            .bind_mut()
            .camera
            .set_cull_mask(RenderLayer::DEFAULT_MASK);
        scn_camera.set_name("scn_camera");
        scn_camera.connect(
            "viewport_clicked",
            &Callable::from_object_method(&self.to_gd(), "on_viewport_clicked"),
        );
        scn_camera.connect(
            "viewport_mouse_moved",
            &Callable::from_object_method(&self.to_gd(), "on_viewport_mouse_moved"),
        );
        scn_camera.connect(
            "viewport_mouse_released",
            &Callable::from_object_method(&self.to_gd(), "on_viewport_mouse_released"),
        );

        let mut scn_grid = self.scn_grid.clone();
        scn_grid.bind_mut().follow_target = Some(scn_camera.clone().upcast());
        scn_grid.set_name("scn_grid");

        let mut scn_axis = self.scn_axis.clone();
        scn_axis.set_name("scn_axis");

        let mut scn_gizmo = self.scn_gizmo.clone();
        scn_gizmo
            .bind_mut()
            .set_camera(scn_camera.bind().camera.clone());
        scn_gizmo.set_name("scn_gizmo");

        let mut viewport = self.viewport.clone();
        viewport.add_child(&scn_camera);
        viewport.add_child(&scn_grid);
        viewport.add_child(&scn_axis);
        viewport.add_child(&scn_gizmo);
        viewport.set_name("viewport");
    }

    fn setup_ui(&mut self) {
        let mut ui_root = VBoxContainer::new_alloc();
        ui_root.set_name("ui_root");
        ui_root.set_anchors_preset(LayoutPreset::FULL_RECT);
        ui_root.set_mouse_filter(MouseFilter::IGNORE);

        let mut toolbar = PanelContainer::new_alloc();
        toolbar.set_name("top_toolbar");
        toolbar.set_h_size_flags(SizeFlags::EXPAND_FILL);
        toolbar.set_custom_minimum_size(Vector2::new(0.0, 32.0));
        let stylebox: Gd<StyleBox> = load("res://assets/ui/theme/stylebox_browser.tres");
        toolbar.add_theme_stylebox_override("panel", &stylebox);

        let mut toolbar_contents = HBoxContainer::new_alloc();
        toolbar_contents.set_name("toolbar_contents");
        toolbar_contents.add_theme_constant_override("separation", 4);

        let mut file_menu = self.file_menu.clone();
        file_menu.set_name("file_menu");
        file_menu.set_text("File");
        file_menu.set_switch_on_hover(true);
        let Some(mut popup) = file_menu.get_popup() else {
            godot_error!("File menu popup is missing");
            return;
        };
        popup.set_name("file_popup");
        popup.add_item_ex("Open...").id(FILE_OPEN_ID).done();
        popup.add_item_ex("Save As...").id(FILE_SAVE_AS_ID).done();
        popup.add_item_ex("Close").id(FILE_CLOSE_ID).done();
        popup.add_item_ex("Quit").id(FILE_QUIT_ID).done();
        popup
            .add_item_ex("Discard changes and reload")
            .id(FILE_DISCARD_ID)
            .done();
        popup.connect(
            "id_pressed",
            &Callable::from_object_method(&self.to_gd(), "on_file_menu_id_pressed"),
        );

        let mut add_light_menu = self.add_light_menu.clone();
        add_light_menu.set_name("add_light_menu");
        add_light_menu.set_text("Add");
        add_light_menu.set_switch_on_hover(true);
        let Some(mut add_popup) = add_light_menu.get_popup() else {
            godot_error!("Add light menu popup is missing");
            return;
        };
        add_popup.set_name("add_light_popup");
        add_popup
            .add_item_ex("Add light")
            .id(VIEWPORT_ADD_LIGHT_ID)
            .done();
        add_popup.connect(
            "id_pressed",
            &Callable::from_object_method(&self.to_gd(), "on_viewport_context_menu_id_pressed"),
        );

        toolbar_contents.add_child(&file_menu);
        toolbar_contents.add_child(&add_light_menu);
        toolbar.add_child(&toolbar_contents);
        ui_root.add_child(&toolbar);

        let mut ui_browser = self.ui_browser.clone();
        ui_browser.set_name("ui_browser");

        let mut ui_inspector = self.ui_inspector.clone();
        ui_inspector.set_name("ui_inspector");

        let mut viewport_cont = self.viewport_cont.clone();
        viewport_cont.add_child(&self.viewport);
        viewport_cont.set_stretch(true);
        viewport_cont.set_name("viewport_cont");
        viewport_cont.connect(
            "mouse_exited",
            &Callable::from_object_method(&self.to_gd(), "clear_hover"),
        );

        let mut viewport_ui = self.viewport_ui.clone();
        viewport_ui.set_name("viewport_ui");

        let mut viewport_margin = self.viewport_margin.clone();
        viewport_margin.add_child(&viewport_cont);
        viewport_margin.add_child(&viewport_ui);
        viewport_margin.set_h_size_flags(SizeFlags::EXPAND_FILL);
        viewport_margin.set_name("viewport_margin");

        let mut ui_hbox = self.ui_hbox.clone();
        ui_hbox.add_child(&ui_browser);
        ui_hbox.add_child(&viewport_margin);
        ui_hbox.add_child(&ui_inspector);
        ui_hbox.add_theme_constant_override("separation", 0);
        ui_hbox.set_mouse_filter(MouseFilter::IGNORE);
        ui_hbox.set_h_size_flags(SizeFlags::EXPAND_FILL);
        ui_hbox.set_v_size_flags(SizeFlags::EXPAND_FILL);
        ui_hbox.set_name("ui_hbox");
        ui_root.add_child(&ui_hbox);

        self.base_mut().add_child(&ui_root);
        self.setup_file_dialogs();
        self.update_file_menu();
    }

    fn setup_file_dialogs(&mut self) {
        let mut open_dialog = self.open_dialog.clone();
        open_dialog.set_name("open_file_dialog");
        open_dialog.set_title("Open SR2 chunk");
        open_dialog.set_access(Access::FILESYSTEM);
        open_dialog.set_file_mode(FileMode::OPEN_FILE);
        open_dialog.set_use_native_dialog(false);
        open_dialog
            .add_filter_ex("*.chunk_pc")
            .description("SR2 chunk")
            .done();
        open_dialog.connect(
            "file_selected",
            &Callable::from_object_method(&self.to_gd(), "on_open_file_selected"),
        );
        self.base_mut().add_child(&open_dialog);

        let mut save_dialog = self.save_dialog.clone();
        save_dialog.set_name("save_file_dialog");
        save_dialog.set_title("Save SR2 chunk as");
        save_dialog.set_access(Access::FILESYSTEM);
        save_dialog.set_file_mode(FileMode::SAVE_FILE);
        save_dialog.set_use_native_dialog(false);
        save_dialog
            .add_filter_ex("*.chunk_pc")
            .description("SR2 chunk")
            .done();
        save_dialog.connect(
            "file_selected",
            &Callable::from_object_method(&self.to_gd(), "on_save_file_selected"),
        );
        save_dialog.connect(
            "canceled",
            &Callable::from_object_method(&self.to_gd(), "on_save_dialog_canceled"),
        );
        self.base_mut().add_child(&save_dialog);

        let mut unsaved_dialog = self.unsaved_dialog.clone();
        unsaved_dialog.set_name("unsaved_changes_dialog");
        unsaved_dialog.set_title("Unsaved changes");
        unsaved_dialog.set_text("The current chunk has unsaved changes.");
        unsaved_dialog.set_ok_button_text("Save As...");
        unsaved_dialog.set_cancel_button_text("Cancel");
        unsaved_dialog.set_hide_on_ok(false);
        let _ = unsaved_dialog
            .add_button_ex("Discard")
            .action("discard")
            .done();
        unsaved_dialog.connect(
            "confirmed",
            &Callable::from_object_method(&self.to_gd(), "on_unsaved_save"),
        );
        unsaved_dialog.connect(
            "canceled",
            &Callable::from_object_method(&self.to_gd(), "on_unsaved_cancel"),
        );
        unsaved_dialog.connect(
            "custom_action",
            &Callable::from_object_method(&self.to_gd(), "on_unsaved_custom_action"),
        );
        self.base_mut().add_child(&unsaved_dialog);
    }

    fn setup_viewport_ui(&mut self) {
        let mut viewport_visibility_panel = ViewportVisibilityPanel::new(self.scn_camera.clone());
        viewport_visibility_panel.set_name("viewport_visibility_panel");

        let mut viewport_camera_panel = ViewportCameraPanel::new(self.scn_camera.clone());
        viewport_camera_panel.set_name("viewport_camera_panel");

        let mut spacer = Control::new_alloc();
        spacer.set_name("viewport_ui_spacer");
        spacer.set_h_size_flags(SizeFlags::EXPAND_FILL);
        spacer.set_v_size_flags(SizeFlags::EXPAND_FILL);
        spacer.set_mouse_filter(MouseFilter::IGNORE);

        let mut hovered_label = self.hovered_label.clone();
        hovered_label.set_name("hovered_name");
        hovered_label.set_mouse_filter(MouseFilter::IGNORE);
        hovered_label.set_h_size_flags(SizeFlags::SHRINK_END);
        hovered_label.set_v_size_flags(SizeFlags::SHRINK_END);
        hovered_label.add_theme_font_size_override("font_size", 14);
        hovered_label.set_visible(false);
        let hovered_label_control: Gd<Control> = hovered_label.clone().upcast();

        {
            let mut viewport = self.viewport_ui.bind_mut();
            viewport.add_ui_panel(&viewport_visibility_panel.upcast());
            viewport.add_ui_panel(&viewport_camera_panel.upcast());
            viewport.add_ui_panel(&spacer);
            viewport.add_ui_panel(&hovered_label_control);
        }

        let mut context_menu = self.viewport_context_menu.clone();
        context_menu.set_name("viewport_context_menu");
        context_menu
            .add_item_ex("Add light")
            .id(VIEWPORT_ADD_LIGHT_ID)
            .done();
        context_menu.connect(
            "id_pressed",
            &Callable::from_object_method(&self.to_gd(), "on_viewport_context_menu_id_pressed"),
        );
        self.base_mut().add_child(&context_menu);
    }

    pub fn edited_chunk(&self) -> Option<Gd<Chunk>> {
        self.edited_chunk.clone()
    }

    fn update_file_menu(&mut self) {
        let menu = self.file_menu.clone();
        let Some(mut popup) = menu.get_popup() else {
            return;
        };
        popup.set_item_disabled(SAVE_AS_ITEM_INDEX, self.edited_chunk.is_none());
        popup.set_item_disabled(CLOSE_ITEM_INDEX, self.edited_chunk.is_none());
        popup.set_item_disabled(DISCARD_ITEM_INDEX, self.edited_chunk.is_none());

        let add_menu = self.add_light_menu.clone();
        if let Some(mut popup) = add_menu.get_popup() {
            popup.set_item_disabled(VIEWPORT_ADD_LIGHT_ID, self.edited_chunk.is_none());
        }
    }

    fn quit_application_now(&self) {
        if let Some(mut tree) = self.base().get_tree_or_null() {
            tree.quit();
        }
    }

    fn chunk_is_dirty(&self) -> bool {
        self.edited_chunk
            .as_ref()
            .is_some_and(|chunk| chunk.bind().is_dirty())
    }

    fn request_action(&mut self, action: DocumentAction) {
        if self.edited_chunk.is_none() || !self.chunk_is_dirty() {
            self.perform_action(action);
            return;
        }
        self.pending_action = Some(action);
        self.show_unsaved_dialog();
    }

    fn perform_action(&mut self, action: DocumentAction) {
        self.pending_action = None;
        match action {
            DocumentAction::Close => self.unload_chunk(),
            DocumentAction::Open(path) => self.open_chunk(path),
            DocumentAction::Quit => self.quit_application_now(),
            DocumentAction::Reload => {
                let Some(path) = self
                    .edited_chunk
                    .as_ref()
                    .map(|chunk| chunk.bind().source_path().to_path_buf())
                else {
                    return;
                };
                self.open_chunk(path.to_string_lossy().into_owned());
            }
        }
    }

    fn show_unsaved_dialog(&mut self) {
        self.unsaved_dialog.clone().popup_centered();
    }

    fn show_open_dialog(&mut self) {
        let mut dialog = self.open_dialog.clone();
        if let Some(path) = self
            .edited_chunk
            .as_ref()
            .map(|chunk| chunk.bind().source_path().to_path_buf())
        {
            let current_path = path.to_string_lossy().to_string();
            dialog.set_current_path(current_path.as_str());
        }
        dialog.popup_centered();
    }

    fn show_save_dialog(&mut self) {
        if self.edited_chunk.is_none() {
            godot_warn!("Open a chunk before using Save As");
            return;
        }
        let mut dialog = self.save_dialog.clone();
        if let Some(path) = self
            .edited_chunk
            .as_ref()
            .map(|chunk| chunk.bind().source_path().to_path_buf())
        {
            let current_path = path.to_string_lossy().to_string();
            dialog.set_current_path(current_path.as_str());
        } else {
            dialog.set_current_file("chunk.chunk_pc");
        }
        dialog.popup_centered();
    }

    fn save_chunk(&mut self, filepath: String) -> Result<(), v_types::VolitionError> {
        let Some(mut chunk) = self.edited_chunk.clone() else {
            return Err(v_types::VolitionError::UnexpectedValue {
                desc: "No chunk is open",
                got: 0,
            });
        };
        let path = PathBuf::from(filepath);
        chunk.bind_mut().save(path)?;
        self.update_file_menu();
        Ok(())
    }

    fn unload_chunk(&mut self) {
        self.cancel_parent_pick();
        self.pending_action = None;
        let mut context_menu = self.viewport_context_menu.clone();
        context_menu.hide();
        self.scn_gizmo.bind_mut().cancel_drag();
        self.scn_gizmo.bind_mut().set_target(None);
        self.ui_browser.bind_mut().clear_browser();
        self.material_browser = None;
        self.object_browser = None;
        self.light_browser = None;
        self.ui_inspector.bind_mut().clear_inspector();
        if let Some(hovered) = self.hovered.take() {
            self.set_target_hovered(hovered, false);
        }
        self.update_hovered_label();
        if let Some(selected) = self.selected.take() {
            self.set_target_selected(selected, false);
        }
        self.update_selection_bbox();

        if let Some(old_chunk) = &mut self.edited_chunk {
            old_chunk.queue_free();
            self.edited_chunk = None;
        }
        self.update_file_menu();
    }

    fn request_open(&mut self, filepath: String) {
        self.request_action(DocumentAction::Open(filepath));
    }

    fn open_chunk(&mut self, filepath: String) {
        if let Err(error) = self.load_chunk(filepath) {
            godot_error!("{error}");
        }
    }

    fn load_chunk(&mut self, filepath: String) -> Result<(), v_types::VolitionError> {
        let mut chunk = Chunk::new(&filepath)?;
        chunk.connect(
            "document_changed",
            &Callable::from_object_method(&self.to_gd(), "on_chunk_changed"),
        );
        self.unload_chunk();

        self.viewport.add_child(&chunk);

        let mut mat_browser = MaterialBrowser::new(chunk.clone());
        mat_browser.connect(
            "selected",
            &Callable::from_object_method(&self.to_gd(), "inspect_material"),
        );
        let mut object_browser = ObjectBrowser::new(chunk.clone());
        object_browser.connect(
            "selected",
            &Callable::from_object_method(&self.to_gd(), "inspect_object"),
        );
        let mut light_browser = LightBrowser::new(chunk.clone());
        light_browser.connect(
            "selected",
            &Callable::from_object_method(&self.to_gd(), "inspect_light_id"),
        );
        self.material_browser = Some(mat_browser.clone());
        self.object_browser = Some(object_browser.clone());
        self.light_browser = Some(light_browser.clone());
        {
            let mut ui_browser = self.ui_browser.bind_mut();
            ui_browser.set_browser(BrowserTab::Materials, mat_browser);
            ui_browser.set_browser(BrowserTab::Objects, object_browser);
            ui_browser.set_browser(BrowserTab::Lights, light_browser);
        }
        let center = chunk.bind().bounds_center();
        self.edited_chunk = Some(chunk);

        self.scn_camera.set_global_position(center);
        self.update_file_menu();

        Ok(())
    }
}
