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

use crate::editor::RenderLayer;

use super::{godot_vec_to_sr2, selectable_visibility, sr2_vec_to_godot};

pub const LIGHT_PICK_COLLISION_LAYER: u32 = 1 << 21;
const LIGHT_PICK_RADIUS: f32 = 1.0;
const LIGHT_CONE_SIDES: usize = 32;
const LIGHT_OMNI_SIDES: usize = 64;
const LIGHT_CONE_ARROW_LENGTH: f32 = 1.0;
const LIGHT_CONE_ARROW_HEAD_LENGTH: f32 = 0.25;
const LIGHT_CONE_ARROW_HEAD_WIDTH: f32 = 0.15;

#[derive(Debug, Clone)]
pub struct Sr2LightData {
    pub data: v_types::Light,
    pub name: String,
    pub brightness_keyframes: Vec<f32>,
    pub unkshorts: Vec<u16>,
    pub num_unkshorts_neg: bool,
    pub included_in_unknown_array: bool,
}

impl Sr2LightData {
    pub fn new(position: Vector3) -> Self {
        let direction = godot_vec_to_sr2(&Vector3::DOWN);
        Self {
            data: v_types::Light {
                flags: v_types::Light::FLAG_LIGHT_WORLD
                    | v_types::Light::FLAG_LIGHT_CHARACTERS
                    | v_types::Light::FLAG_CAST_WORLD_SHADOWS
                    | v_types::Light::FLAG_CAST_CHARACTER_SHADOWS
                    | v_types::Light::FLAG_0X80,
                color: v_types::Vector::ONE,
                ptr_0x24: -1,
                ptr_0x2c: -1,
                unk_0x30: direction.x,
                unk_0x34: direction.y,
                unk_0x38: direction.z,
                position: godot_vec_to_sr2(&position),
                rotation: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
                inner_radius: 1.0,
                outer_radius: 5.0,
                ptr_0x80: -1,
                parent_object_idx: -1,
                ..Default::default()
            },
            name: "New light".to_string(),
            brightness_keyframes: Vec::new(),
            unkshorts: Vec::new(),
            num_unkshorts_neg: false,
            included_in_unknown_array: false,
        }
    }
}

#[derive(Debug, GodotClass)]
#[class(no_init, base=Node3D)]
pub struct Sr2Light {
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

impl Sr2Light {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn parent_object_idx(&self) -> i32 {
        self.parent_object_idx
    }

    pub fn data(&self) -> &v_types::Light {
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

    pub fn preview_data(&mut self, data: &v_types::Light) {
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

    pub fn apply_data(&mut self, data: &Sr2LightData) {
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

    pub fn from_sr2(data: &v_types::Light, name: &str, texture: &Gd<Texture2D>) -> Gd<Self> {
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

/// Converts parent-frame basis rows and spotlight direction to another parent frame.
pub fn transform_light_data_to_parent(
    data: &v_types::Light,
    relative_basis: Basis,
) -> Option<v_types::Light> {
    if !relative_basis.is_finite() {
        return None;
    }
    let mut transformed = data.clone();

    for row in 0..3 {
        let source = v_types::Vector {
            x: data.rotation[row * 3],
            y: data.rotation[row * 3 + 1],
            z: data.rotation[row * 3 + 2],
        };
        let vector = transform_parent_vector(&source, relative_basis)?;
        transformed.rotation[row * 3] = vector.x;
        transformed.rotation[row * 3 + 1] = vector.y;
        transformed.rotation[row * 3 + 2] = vector.z;
    }

    let direction = v_types::Vector {
        x: data.unk_0x30,
        y: data.unk_0x34,
        z: data.unk_0x38,
    };
    let direction = transform_parent_vector(&direction, relative_basis)?;
    transformed.unk_0x30 = direction.x;
    transformed.unk_0x34 = direction.y;
    transformed.unk_0x38 = direction.z;
    Some(transformed)
}

fn transform_parent_vector(vector: &v_types::Vector, basis: Basis) -> Option<v_types::Vector> {
    let transformed = basis * sr2_vec_to_godot(vector);
    if !transformed.is_finite() {
        return None;
    }
    Some(godot_vec_to_sr2(&transformed))
}

/// Rotates the stored basis rows and spotlight direction in the light's parent frame.
pub fn rotate_light_data(
    data: &v_types::Light,
    axis_parent: Vector3,
    angle: f32,
) -> Option<v_types::Light> {
    if !axis_parent.is_finite()
        || !angle.is_finite()
        || axis_parent.length_squared() <= f32::EPSILON
    {
        return None;
    }
    let axis = axis_parent.normalized();
    let mut rotated = data.clone();

    for row in 0..3 {
        let source = v_types::Vector {
            x: data.rotation[row * 3],
            y: data.rotation[row * 3 + 1],
            z: data.rotation[row * 3 + 2],
        };
        let vector = sr2_vec_to_godot(&source).rotated(axis, angle);
        if !vector.is_finite() {
            return None;
        }
        let vector = godot_vec_to_sr2(&vector);
        rotated.rotation[row * 3] = vector.x;
        rotated.rotation[row * 3 + 1] = vector.y;
        rotated.rotation[row * 3 + 2] = vector.z;
    }

    let direction = sr2_vec_to_godot(&v_types::Vector {
        x: data.unk_0x30,
        y: data.unk_0x34,
        z: data.unk_0x38,
    })
    .rotated(axis, angle);
    if !direction.is_finite() {
        return None;
    }
    let direction = godot_vec_to_sr2(&direction);
    rotated.unk_0x30 = direction.x;
    rotated.unk_0x34 = direction.y;
    rotated.unk_0x38 = direction.z;
    Some(rotated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    fn assert_vector(actual: v_types::Vector, expected: [f32; 3]) {
        const EPSILON: f32 = 1e-5;
        assert!(
            (actual.x - expected[0]).abs() < EPSILON,
            "x: {} != {}",
            actual.x,
            expected[0]
        );
        assert!(
            (actual.y - expected[1]).abs() < EPSILON,
            "y: {} != {}",
            actual.y,
            expected[1]
        );
        assert!(
            (actual.z - expected[2]).abs() < EPSILON,
            "z: {} != {}",
            actual.z,
            expected[2]
        );
    }

    fn row(light: &v_types::Light, index: usize) -> v_types::Vector {
        v_types::Vector {
            x: light.rotation[index * 3],
            y: light.rotation[index * 3 + 1],
            z: light.rotation[index * 3 + 2],
        }
    }

    fn direction(light: &v_types::Light) -> v_types::Vector {
        v_types::Vector {
            x: light.unk_0x30,
            y: light.unk_0x34,
            z: light.unk_0x38,
        }
    }

    fn identity_light() -> v_types::Light {
        v_types::Light {
            rotation: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            // Godot +X in SR2 coordinates.
            unk_0x30: -1.0,
            unk_0x34: 0.0,
            unk_0x38: 0.0,
            ..Default::default()
        }
    }

    #[test]
    fn sr2_godot_vector_round_trip() {
        let sr2 = v_types::Vector {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let godot = sr2_vec_to_godot(&sr2);
        assert_eq!(godot, Vector3::new(-1.0, 2.0, 3.0));
        assert_vector(godot_vec_to_sr2(&godot), [1.0, 2.0, 3.0]);
    }

    #[test]
    fn parent_transform_identity_preserves_orientation() {
        let light = identity_light();
        let transformed = transform_light_data_to_parent(&light, Basis::IDENTITY).unwrap();
        assert_eq!(transformed.rotation, light.rotation);
        assert_vector(direction(&transformed), [-1.0, 0.0, 0.0]);
    }

    #[test]
    fn parent_transform_known_quarter_turn() {
        // Godot +X maps to +Y and +Y maps to -X.
        let relative = Basis {
            rows: [
                Vector3::new(0.0, -1.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(0.0, 0.0, 1.0),
            ],
        };
        let transformed = transform_light_data_to_parent(&identity_light(), relative).unwrap();

        // SR2 +X is Godot -X, which maps to Godot -Y (SR2 -Y).
        assert_vector(row(&transformed, 0), [0.0, -1.0, 0.0]);
        // SR2 +Y is Godot +Y, which maps to Godot -X (SR2 +X).
        assert_vector(row(&transformed, 1), [1.0, 0.0, 0.0]);
        assert_vector(row(&transformed, 2), [0.0, 0.0, 1.0]);
        // The spotlight direction starts at Godot +X (SR2 -X), which maps to Godot +Y.
        assert_vector(direction(&transformed), [0.0, 1.0, 0.0]);
    }

    #[test]
    fn rotate_light_data_known_quarter_turn() {
        let rotated =
            rotate_light_data(&identity_light(), Vector3::new(0.0, 0.0, 1.0), FRAC_PI_2).unwrap();

        // Godot +X (SR2 -X) rotates to Godot +Y (SR2 +Y).
        assert_vector(direction(&rotated), [0.0, 1.0, 0.0]);
        // Godot -X (SR2 +X) rotates to Godot -Y (SR2 -Y).
        assert_vector(row(&rotated, 0), [0.0, -1.0, 0.0]);
        assert_vector(row(&rotated, 2), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn invalid_transform_inputs_are_rejected() {
        let light = identity_light();
        assert!(rotate_light_data(&light, Vector3::ZERO, 1.0).is_none());
        assert!(rotate_light_data(&light, Vector3::BACK, f32::NAN).is_none());

        let non_finite = Basis {
            rows: [
                Vector3::new(f32::NAN, 0.0, 0.0),
                Vector3::new(0.0, 1.0, 0.0),
                Vector3::new(0.0, 0.0, 1.0),
            ],
        };
        assert!(transform_light_data_to_parent(&light, non_finite).is_none());
    }
}
