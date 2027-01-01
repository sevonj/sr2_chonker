// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: 2025 sevonj
/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */

use godot::prelude::*;

use godot::classes::{
    base_material_3d::BillboardMode, mesh::PrimitiveType, ArrayMesh, CollisionShape3D, INode3D,
    Label3D, Material, MeshInstance3D, SphereShape3D, Sprite3D, StaticBody3D, SurfaceTool,
    Texture2D,
};
use std::f32::consts::{PI, TAU};

use super::RenderLayer;

use super::light_model::{LightId, Sr2LightData};
use super::{selectable_visibility, sr2_vec_to_godot};

pub const LIGHT_PICK_COLLISION_LAYER: u32 = 1 << 21;
const LIGHT_PICK_RADIUS: f32 = 1.0;
const LIGHT_CONE_SIDES: usize = 32;
const LIGHT_OMNI_SIDES: usize = 64;
const LIGHT_CONE_ARROW_LENGTH: f32 = 1.0;
const LIGHT_CONE_ARROW_HEAD_LENGTH: f32 = 0.25;
const LIGHT_CONE_ARROW_HEAD_WIDTH: f32 = 0.15;

#[derive(Debug, GodotClass)]
#[class(no_init, base=Node3D)]
pub struct Sr2Light {
    id: LightId,
    name: String,
    parent_object_idx: i32,
    data: v_types::Light,
    sprite: Gd<Sprite3D>,
    name_label: Gd<Label3D>,
    cone: Gd<MeshInstance3D>,
    cone_enabled: bool,
    omni: Gd<MeshInstance3D>,
    omni_enabled: bool,
    selected_material: Gd<Material>,
    hover_material: Gd<Material>,
    selected: bool,
    hovered: bool,

    base: Base<Node3D>,
}

#[godot_api]
impl INode3D for Sr2Light {
    fn ready(&mut self) {
        let sprite = self.sprite.clone();
        self.base_mut().add_child(&sprite);

        let name_label = self.name_label.clone();
        self.base_mut().add_child(&name_label);

        let cone = self.cone.clone();
        self.base_mut().add_child(&cone);

        let omni = self.omni.clone();
        self.base_mut().add_child(&omni);

        self.setup_picker();
        self.update_overlay();
        self.update_visualization_visibility();
    }
}

#[godot_api]
impl Sr2Light {
    #[func]
    fn get_light_id(&self) -> i64 {
        self.id as i64
    }
}

impl Sr2Light {
    pub fn id(&self) -> LightId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn parent_object_idx(&self) -> i32 {
        self.parent_object_idx
    }

    pub(crate) fn data(&self) -> &v_types::Light {
        &self.data
    }

    pub fn is_selectable_visible(&self, camera_mask: u32) -> bool {
        let sprite = self.sprite.clone();
        selectable_visibility(
            self.base().is_visible_in_tree() && sprite.is_visible_in_tree(),
            sprite.get_layer_mask(),
            camera_mask,
        )
    }

    pub(crate) fn preview_data(&mut self, data: &v_types::Light) {
        self.update_visualization(data);
    }

    pub fn focus_position(&self) -> Vector3 {
        self.base().get_global_position()
    }

    pub fn set_selected(&mut self, selected: bool) {
        self.selected = selected;
        self.update_overlay();
        self.refresh_visualization();
    }

    pub fn set_hovered(&mut self, hovered: bool) {
        self.hovered = hovered;
        self.update_overlay();
    }

    fn update_overlay(&mut self) {
        let overlay = if self.selected {
            Some(self.selected_material.clone())
        } else if self.hovered {
            Some(self.hover_material.clone())
        } else {
            None
        };
        let mut sprite = self.sprite.clone();
        sprite.set_material_overlay(overlay.as_ref());
    }

    pub(crate) fn apply_data(&mut self, data: &Sr2LightData) {
        self.name = data.name.clone();
        self.parent_object_idx = data.data.parent_object_idx;
        self.data = data.data.clone();

        let color = Color::from_rgb(data.data.color.x, data.data.color.y, data.data.color.z);
        let mut sprite = self.sprite.clone();
        sprite.set_modulate(color);
        let mut name_label = self.name_label.clone();
        name_label.set_text(self.name.as_str());
        name_label.set_modulate(color);

        self.update_visualization(&data.data);
    }

    pub fn refresh_visualization(&mut self) {
        let data = self.data.clone();
        self.update_visualization(&data);
    }

    pub fn from_sr2(
        id: LightId,
        data: &v_types::Light,
        name: &str,
        texture: &Gd<Texture2D>,
    ) -> Gd<Self> {
        let mut sprite = Sprite3D::new_alloc();
        sprite.set_name("sprite");
        sprite.set_texture(texture);
        sprite.set_billboard_mode(BillboardMode::ENABLED);
        sprite.set_pixel_size(0.03);
        sprite.set_layer_mask(RenderLayer::Lights.mask());

        let mut name_label = Label3D::new_alloc();
        name_label.set_name("name");
        name_label.set_text(name);
        name_label.set_position(Vector3::new(0.0, -0.75, 0.0));
        name_label.set_pixel_size(0.005);
        name_label.set_billboard_mode(BillboardMode::ENABLED);
        name_label.set_layer_mask(RenderLayer::Lights.mask());

        let color = Color::from_rgb(data.color.x, data.color.y, data.color.z);
        sprite.set_modulate(color);
        name_label.set_modulate(color);

        let selected_material: Gd<Material> =
            load("res://assets/materials/mat_selected_overlay.tres");
        let hover_material: Gd<Material> = load("res://assets/materials/mat_hover_overlay.tres");

        let mut cone = MeshInstance3D::new_alloc();
        cone.set_name("cone");
        cone.set_layer_mask(RenderLayer::LightShapes.mask());
        let cone_enabled = Self::configure_cone(&mut cone, data, Basis::IDENTITY, false);
        cone.set_visible(cone_enabled);

        let mut omni = MeshInstance3D::new_alloc();
        omni.set_name("omni");
        omni.set_layer_mask(RenderLayer::LightShapes.mask());
        let omni_enabled = Self::configure_omni(&mut omni, data, false);
        omni.set_visible(omni_enabled);

        let mut this = Gd::from_init_fn(|base| Self {
            id,
            name: name.to_string(),
            parent_object_idx: data.parent_object_idx,
            data: data.clone(),
            sprite,
            name_label,
            selected_material,
            hover_material,
            cone,
            cone_enabled,
            omni,
            omni_enabled,
            selected: false,
            hovered: false,
            base,
        });
        this.set_position(sr2_vec_to_godot(&data.position));
        this
    }

    fn configure_cone(
        cone: &mut Gd<MeshInstance3D>,
        data: &v_types::Light,
        node_basis: Basis,
        selected: bool,
    ) -> bool {
        if data.flags & v_types::Light::FLAG_IS_SPOTLIGHT == 0 {
            return false;
        }
        // The direction at 0x30 is already oriented in the light's parent frame.
        // Do not use the third row of the orientation at 0x48 as the cone axis.
        let direction = sr2_vec_to_godot(&v_types::Vector {
            x: data.unk_0x30,
            y: data.unk_0x34,
            z: data.unk_0x38,
        });
        if !direction.is_finite() || direction.length_squared() <= f32::EPSILON {
            return false;
        }
        let inverse_node_basis = node_basis.inverse();
        if !inverse_node_basis.is_finite() {
            return false;
        }
        cone.set_basis(inverse_node_basis * Self::basis_from_forward(direction));
        let Some(mesh) = Self::build_cone_mesh(data, selected) else {
            return false;
        };
        cone.set_mesh(&mesh);
        true
    }

    fn basis_from_forward(forward: Vector3) -> Basis {
        let forward = forward.normalized();
        let reference = if forward.dot(Vector3::UP).abs() > 0.99 {
            Vector3::RIGHT
        } else {
            Vector3::UP
        };
        let right = reference.cross(forward).normalized();
        let up = forward.cross(right).normalized();
        Basis::from_cols(right, up, forward)
    }

    fn configure_omni(
        omni: &mut Gd<MeshInstance3D>,
        data: &v_types::Light,
        selected: bool,
    ) -> bool {
        if data.flags & v_types::Light::FLAG_IS_SPOTLIGHT != 0 {
            return false;
        }
        let Some(mesh) = Self::build_omni_mesh(data, selected) else {
            return false;
        };
        omni.set_mesh(&mesh);
        true
    }

    fn update_visualization(&mut self, data: &v_types::Light) {
        let mut cone = self.cone.clone();
        let node_basis = self.base().get_basis();
        self.cone_enabled = Self::configure_cone(&mut cone, data, node_basis, self.selected);
        let mut omni = self.omni.clone();
        self.omni_enabled = Self::configure_omni(&mut omni, data, self.selected);
        self.update_visualization_visibility();
    }

    fn update_visualization_visibility(&mut self) {
        let mut cone = self.cone.clone();
        cone.set_visible(self.cone_enabled);
        let mut omni = self.omni.clone();
        omni.set_visible(self.omni_enabled);
    }

    fn visualization_colors(data: &v_types::Light, selected: bool) -> (Color, Color) {
        let light_color = Color::from_rgb(data.color.x, data.color.y, data.color.z);
        let color = if selected {
            Color::from_rgb(1.0, 0.5, 0.0)
        } else {
            light_color
        };
        let outer = Self::scale_color(color.clone(), 0.55);
        (color, outer)
    }

    fn scale_color(color: Color, factor: f32) -> Color {
        Color::from_rgb(
            (color.r * factor).clamp(0.0, 1.0),
            (color.g * factor).clamp(0.0, 1.0),
            (color.b * factor).clamp(0.0, 1.0),
        )
    }

    fn build_cone_mesh(data: &v_types::Light, selected: bool) -> Option<Gd<ArrayMesh>> {
        let mut st = SurfaceTool::new_gd();
        st.begin(PrimitiveType::LINES);

        let (inner_color, outer_color) = Self::visualization_colors(data, selected);
        let mut added = Self::add_cone_lines(
            &mut st,
            data.inner_radius,
            data.inner_cone_half_angle,
            inner_color.clone(),
        );
        added |= Self::add_cone_lines(
            &mut st,
            data.outer_radius,
            data.outer_cone_half_angle,
            outer_color,
        );
        if !added {
            return None;
        }
        Self::add_direction_arrow(&mut st, inner_color);

        let material: Gd<Material> = load("res://assets/materials/mat_scene_axis.tres");
        st.set_material(&material);
        st.commit()
    }

    fn build_omni_mesh(data: &v_types::Light, selected: bool) -> Option<Gd<ArrayMesh>> {
        let mut st = SurfaceTool::new_gd();
        st.begin(PrimitiveType::LINES);

        let (inner_color, outer_color) = Self::visualization_colors(data, selected);
        let mut added = Self::add_circle(&mut st, data.inner_radius, inner_color);
        added |= Self::add_circle(&mut st, data.outer_radius, outer_color);
        if !added {
            return None;
        }

        let material: Gd<Material> = load("res://assets/materials/mat_omni_wireframe.tres");
        st.set_material(&material);
        st.commit()
    }

    fn add_circle(st: &mut Gd<SurfaceTool>, radius: f32, color: Color) -> bool {
        if !radius.is_finite() || radius <= 0.0 {
            return false;
        }

        st.set_color(color);
        for side in 0..LIGHT_OMNI_SIDES {
            let angle_a = TAU * side as f32 / LIGHT_OMNI_SIDES as f32;
            let angle_b = TAU * (side + 1) as f32 / LIGHT_OMNI_SIDES as f32;
            let point_a = Vector3::new(radius * angle_a.cos(), radius * angle_a.sin(), 0.0);
            let point_b = Vector3::new(radius * angle_b.cos(), radius * angle_b.sin(), 0.0);
            st.add_vertex(point_a);
            st.add_vertex(point_b);
        }
        true
    }

    fn add_cone_lines(
        st: &mut Gd<SurfaceTool>,
        slant_length: f32,
        half_angle: f32,
        color: Color,
    ) -> bool {
        if !slant_length.is_finite()
            || slant_length <= 0.0
            || !half_angle.is_finite()
            || half_angle <= 0.0
            || half_angle > PI
        {
            return false;
        }
        let axial_length = slant_length * half_angle.cos();
        let end_radius = (slant_length * half_angle.sin()).max(0.0);
        if !axial_length.is_finite() || !end_radius.is_finite() {
            return false;
        }

        st.set_color(color);
        for side in 0..LIGHT_CONE_SIDES {
            let angle_a = TAU * side as f32 / LIGHT_CONE_SIDES as f32;
            let angle_b = TAU * (side + 1) as f32 / LIGHT_CONE_SIDES as f32;
            let point_a = Vector3::new(
                end_radius * angle_a.cos(),
                end_radius * angle_a.sin(),
                axial_length,
            );
            let point_b = Vector3::new(
                end_radius * angle_b.cos(),
                end_radius * angle_b.sin(),
                axial_length,
            );

            st.add_vertex(Vector3::ZERO);
            st.add_vertex(point_a);
            st.add_vertex(point_a);
            st.add_vertex(point_b);
        }
        true
    }

    fn add_direction_arrow(st: &mut Gd<SurfaceTool>, color: Color) {
        let tip = Vector3::new(0.0, 0.0, LIGHT_CONE_ARROW_LENGTH);
        let left = Vector3::new(
            -LIGHT_CONE_ARROW_HEAD_WIDTH,
            0.0,
            LIGHT_CONE_ARROW_LENGTH - LIGHT_CONE_ARROW_HEAD_LENGTH,
        );
        let right = Vector3::new(
            LIGHT_CONE_ARROW_HEAD_WIDTH,
            0.0,
            LIGHT_CONE_ARROW_LENGTH - LIGHT_CONE_ARROW_HEAD_LENGTH,
        );

        st.set_color(color);
        st.add_vertex(Vector3::ZERO);
        st.add_vertex(tip);
        st.add_vertex(tip);
        st.add_vertex(left);
        st.add_vertex(tip);
        st.add_vertex(right);
    }

    fn setup_picker(&mut self) {
        let mut shape = SphereShape3D::new_gd();
        shape.set_radius(LIGHT_PICK_RADIUS);

        let mut collision = CollisionShape3D::new_alloc();
        collision.set_name("collision");
        collision.set_shape(&shape);

        let mut body = StaticBody3D::new_alloc();
        body.set_name("light_picker");
        body.set_collision_layer(LIGHT_PICK_COLLISION_LAYER);
        body.set_collision_mask(0);
        body.add_child(&collision);
        self.base_mut().add_child(&body);
    }
}
