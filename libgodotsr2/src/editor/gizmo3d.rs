// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: 2025 sevonj
/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */

use godot::classes::{
    base_material_3d::{CullMode, DepthDrawMode, Flags, ShadingMode},
    geometry_instance_3d::ShadowCastingSetting,
    BoxMesh, BoxShape3D, Camera3D, CollisionShape3D, CylinderMesh, CylinderShape3D, INode3D, Mesh,
    MeshInstance3D, PhysicsRayQueryParameters3D, Shape3D, StandardMaterial3D, StaticBody3D,
    TorusMesh,
};
use godot::prelude::*;
use std::f32::consts::TAU;

use crate::sr2_godot::{rotate_light_data, RenderLayer, Sr2Light};

pub const GIZMO_PICK_COLLISION_LAYER: u32 = 1 << 22;

const GIZMO_DISTANCE_SCALE: f32 = 0.1;
const GIZMO_SIZE_MULTIPLIER: f32 = 2.0;
const MIN_GIZMO_SCALE: f32 = 0.05;
const MAX_GIZMO_SCALE: f32 = 100.0;
const ROD_RADIUS: f32 = 0.01;
const ROD_HEIGHT: f32 = 1.0;
const TIP_HEIGHT: f32 = 0.25;
const TIP_RADIUS: f32 = 0.06;
const PICK_RADIUS: f32 = 0.1;
const PICK_HEIGHT: f32 = 1.2;
const PLANE_SIZE: f32 = 0.2;
const PLANE_PICK_THICKNESS: f32 = 0.04;
const ROTATION_RADIUS: f32 = 1.0;
const ROTATION_TUBE_RADIUS: f32 = 0.018;
const ROTATION_RINGS: i32 = 64;
const ROTATION_RING_SEGMENTS: i32 = 8;
const ROTATION_PICK_SEGMENTS: usize = 24;
const ROTATION_PICK_THICKNESS: f32 = 0.08;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GizmoMode {
    Translate,
    Rotate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GizmoAxis {
    X,
    Y,
    Z,
    Yz,
    Xz,
    Xy,
}

impl GizmoAxis {
    const ALL: [Self; 6] = [Self::X, Self::Y, Self::Z, Self::Yz, Self::Xz, Self::Xy];
    const ROTATION_AXES: [Self; 3] = [Self::X, Self::Y, Self::Z];

    fn vector(self) -> Vector3 {
        match self {
            Self::X | Self::Yz => Vector3::RIGHT,
            Self::Y | Self::Xz => Vector3::UP,
            Self::Z | Self::Xy => Vector3::BACK,
        }
    }

    fn color(self) -> Color {
        match self {
            Self::X | Self::Yz => Color::from_rgb(0.917647, 0.196078, 0.309804),
            Self::Y | Self::Xz => Color::from_rgb(0.505882, 0.803922, 0.054902),
            Self::Z | Self::Xy => Color::from_rgb(0.156863, 0.52549, 0.917647),
        }
    }

    fn is_plane(self) -> bool {
        matches!(self, Self::Yz | Self::Xz | Self::Xy)
    }

    fn body_name(self, mode: GizmoMode) -> String {
        match (mode, self) {
            (GizmoMode::Translate, Self::X) => "body_rod_x",
            (GizmoMode::Translate, Self::Y) => "body_rod_y",
            (GizmoMode::Translate, Self::Z) => "body_rod_z",
            (GizmoMode::Translate, Self::Yz) => "body_plane_yz",
            (GizmoMode::Translate, Self::Xz) => "body_plane_xz",
            (GizmoMode::Translate, Self::Xy) => "body_plane_xy",
            (GizmoMode::Rotate, Self::X) => "body_rotate_x",
            (GizmoMode::Rotate, Self::Y) => "body_rotate_y",
            (GizmoMode::Rotate, Self::Z) => "body_rotate_z",
            _ => unreachable!(),
        }
        .to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GizmoHandleId {
    Translate(GizmoAxis),
    Rotate(GizmoAxis),
}

impl GizmoHandleId {
    fn mode(self) -> GizmoMode {
        match self {
            Self::Translate(_) => GizmoMode::Translate,
            Self::Rotate(_) => GizmoMode::Rotate,
        }
    }

    fn from_body_name(name: &str) -> Option<Self> {
        match name {
            "body_rod_x" => Some(Self::Translate(GizmoAxis::X)),
            "body_rod_y" => Some(Self::Translate(GizmoAxis::Y)),
            "body_rod_z" => Some(Self::Translate(GizmoAxis::Z)),
            "body_plane_yz" => Some(Self::Translate(GizmoAxis::Yz)),
            "body_plane_xz" => Some(Self::Translate(GizmoAxis::Xz)),
            "body_plane_xy" => Some(Self::Translate(GizmoAxis::Xy)),
            "body_rotate_x" => Some(Self::Rotate(GizmoAxis::X)),
            "body_rotate_y" => Some(Self::Rotate(GizmoAxis::Y)),
            "body_rotate_z" => Some(Self::Rotate(GizmoAxis::Z)),
            _ => None,
        }
    }
}

#[derive(Debug)]
struct GizmoHandle {
    mode: GizmoMode,
    axis: GizmoAxis,
    meshes: Vec<Gd<MeshInstance3D>>,
    body: Option<Gd<StaticBody3D>>,
    material: Gd<StandardMaterial3D>,
}

impl GizmoHandle {
    fn id(&self) -> GizmoHandleId {
        match self.mode {
            GizmoMode::Translate => GizmoHandleId::Translate(self.axis),
            GizmoMode::Rotate => GizmoHandleId::Rotate(self.axis),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct TranslateDrag {
    axis: GizmoAxis,
    original_position: Vector3,
    start_intersection: Option<Vector3>,
    current_position: Vector3,
}

#[derive(Debug, Clone)]
struct RotateDrag {
    axis: GizmoAxis,
    axis_parent: Vector3,
    origin: Vector3,
    original_data: v_types::Light,
    current_data: v_types::Light,
    last_intersection: Option<Vector3>,
    angle: f32,
}

#[derive(Debug, Clone)]
enum GizmoDrag {
    Translate(TranslateDrag),
    Rotate(RotateDrag),
}

#[derive(Debug, Clone)]
pub enum GizmoDragResult {
    Translate {
        original_position: Vector3,
        new_position: Vector3,
    },
    Rotate {
        original_data: v_types::Light,
        new_data: v_types::Light,
    },
}

/// A world-space transform gizmo for the currently selected light.
#[derive(Debug, GodotClass)]
#[class(base=Node3D)]
pub struct Gizmo3D {
    target: Option<Gd<Sr2Light>>,
    camera: Option<Gd<Camera3D>>,
    mode: GizmoMode,
    handles: Vec<GizmoHandle>,
    highlight_material: Option<Gd<StandardMaterial3D>>,
    hovered: Option<GizmoHandleId>,
    drag: Option<GizmoDrag>,

    base: Base<Node3D>,
}

#[godot_api]
impl INode3D for Gizmo3D {
    fn init(base: Base<Self::Base>) -> Self {
        Self {
            target: None,
            camera: None,
            mode: GizmoMode::Translate,
            handles: Vec::new(),
            highlight_material: None,
            hovered: None,
            drag: None,
            base,
        }
    }

    fn ready(&mut self) {
        self.setup_handles();
        self.update_visibility();
    }

    fn process(&mut self, _delta: f64) {
        let Some(target) = self.target.clone() else {
            self.base_mut().set_visible(false);
            return;
        };

        let position = target.get_global_position();
        self.base_mut().set_global_position(position);
        if let Some(camera) = self.camera.clone() {
            let distance = camera.get_global_position().distance_to(position);
            let scale = GIZMO_SIZE_MULTIPLIER
                * (distance * GIZMO_DISTANCE_SCALE).clamp(MIN_GIZMO_SCALE, MAX_GIZMO_SCALE);
            self.base_mut().set_scale(Vector3::ONE * scale);
        }
        self.update_visibility();
    }
}

impl Gizmo3D {
    pub fn set_camera(&mut self, camera: Gd<Camera3D>) {
        self.camera = Some(camera);
        self.update_visibility();
    }

    pub fn set_target(&mut self, target: Option<Gd<Sr2Light>>) {
        if self.drag.is_some() {
            self.cancel_drag();
        }
        self.target = target;
        self.hovered = None;
        if let Some(target) = self.target.clone() {
            self.base_mut()
                .set_global_position(target.get_global_position());
        }
        self.update_highlight();
        self.update_visibility();
    }

    pub fn set_mode(&mut self, mode: GizmoMode) {
        if self.mode == mode {
            return;
        }
        self.cancel_drag();
        self.mode = mode;
        self.hovered = None;
        self.update_mode_handles();
        self.update_highlight();
    }

    pub fn mode(&self) -> GizmoMode {
        self.mode
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn update_hover(&mut self, position: Vector2, camera: &Gd<Camera3D>) -> bool {
        self.update_visibility();
        if self.drag.is_some() || self.target.is_none() || !self.base().is_visible_in_tree() {
            if self.hovered.take().is_some() {
                self.update_highlight();
            }
            return false;
        }

        let hovered = self.pick_handle(position, camera);
        if hovered != self.hovered {
            self.hovered = hovered;
            self.update_highlight();
        }
        hovered.is_some()
    }

    pub fn clear_hover(&mut self) {
        if self.drag.is_some() {
            return;
        }
        if self.hovered.take().is_some() {
            self.update_highlight();
        }
    }

    pub fn begin_drag(&mut self, position: Vector2, camera: &Gd<Camera3D>) -> bool {
        self.update_visibility();
        if self.drag.is_some() || self.target.is_none() || !self.base().is_visible_in_tree() {
            return false;
        }
        let Some(handle) = self.pick_handle(position, camera) else {
            return false;
        };
        if handle.mode() != self.mode {
            return false;
        }
        match handle {
            GizmoHandleId::Translate(axis) => self.begin_translate_drag(axis, position, camera),
            GizmoHandleId::Rotate(axis) => self.begin_rotate_drag(axis, position, camera),
        }
    }

    fn begin_translate_drag(
        &mut self,
        axis: GizmoAxis,
        position: Vector2,
        camera: &Gd<Camera3D>,
    ) -> bool {
        let Some(target) = self.target.clone() else {
            return false;
        };
        let original_position = target.get_global_position();
        let plane = Self::drag_plane(axis, original_position, camera);
        let from = camera.project_ray_origin(position);
        let direction = camera.project_ray_normal(position).normalized();
        let start_intersection = Self::intersect_ray_plane(from, direction, plane);
        self.drag = Some(GizmoDrag::Translate(TranslateDrag {
            axis,
            original_position,
            start_intersection,
            current_position: original_position,
        }));
        self.hovered = Some(GizmoHandleId::Translate(axis));
        self.update_highlight();
        true
    }

    fn begin_rotate_drag(
        &mut self,
        axis: GizmoAxis,
        position: Vector2,
        camera: &Gd<Camera3D>,
    ) -> bool {
        let Some(target) = self.target.clone() else {
            return false;
        };
        let origin = target.get_global_position();
        let axis_world = axis.vector();
        let Some(axis_parent) = Self::rotation_axis_parent(&target, axis_world) else {
            return false;
        };
        let plane = Plane::from_point_normal(origin, axis_world);
        let from = camera.project_ray_origin(position);
        let direction = camera.project_ray_normal(position).normalized();
        let start_intersection = Self::intersect_ray_plane(from, direction, plane);
        let original_data = target.bind().data().clone();
        self.drag = Some(GizmoDrag::Rotate(RotateDrag {
            axis,
            axis_parent,
            origin,
            current_data: original_data.clone(),
            original_data,
            last_intersection: start_intersection,
            angle: 0.0,
        }));
        self.hovered = Some(GizmoHandleId::Rotate(axis));
        self.update_highlight();
        true
    }

    pub fn drag_to(&mut self, position: Vector2, camera: &Gd<Camera3D>) {
        let Some(drag) = self.drag.clone() else {
            return;
        };
        match drag {
            GizmoDrag::Translate(drag) => self.drag_translate(drag, position, camera),
            GizmoDrag::Rotate(drag) => self.drag_rotate(drag, position, camera),
        }
    }

    fn drag_translate(
        &mut self,
        mut drag: TranslateDrag,
        position: Vector2,
        camera: &Gd<Camera3D>,
    ) {
        let Some(mut target) = self.target.clone() else {
            self.drag = None;
            return;
        };
        let plane = Self::drag_plane(drag.axis, drag.original_position, camera);
        let from = camera.project_ray_origin(position);
        let direction = camera.project_ray_normal(position).normalized();
        let Some(intersection) = Self::intersect_ray_plane(from, direction, plane) else {
            return;
        };
        let start = drag.start_intersection.unwrap_or(intersection);
        drag.start_intersection = Some(start);

        let delta = intersection - start;
        let delta = match drag.axis {
            GizmoAxis::X => Vector3::new(delta.x, 0.0, 0.0),
            GizmoAxis::Y => Vector3::new(0.0, delta.y, 0.0),
            GizmoAxis::Z => Vector3::new(0.0, 0.0, delta.z),
            GizmoAxis::Yz => delta - Vector3::RIGHT * delta.x,
            GizmoAxis::Xz => delta - Vector3::UP * delta.y,
            GizmoAxis::Xy => delta - Vector3::BACK * delta.z,
        };
        let new_position = drag.original_position + delta;
        if !new_position.is_finite() {
            return;
        }

        target.set_global_position(new_position);
        self.base_mut().set_global_position(new_position);
        drag.current_position = new_position;
        self.drag = Some(GizmoDrag::Translate(drag));
    }

    fn drag_rotate(&mut self, mut drag: RotateDrag, position: Vector2, camera: &Gd<Camera3D>) {
        let Some(mut target) = self.target.clone() else {
            self.drag = None;
            return;
        };
        let plane = Plane::from_point_normal(drag.origin, drag.axis.vector());
        let from = camera.project_ray_origin(position);
        let direction = camera.project_ray_normal(position).normalized();
        let Some(intersection) = Self::intersect_ray_plane(from, direction, plane) else {
            return;
        };

        if let Some(last) = drag.last_intersection {
            let last_vector = last - drag.origin;
            let current_vector = intersection - drag.origin;
            if last_vector.length_squared() > f32::EPSILON
                && current_vector.length_squared() > f32::EPSILON
            {
                let delta = last_vector
                    .normalized()
                    .signed_angle_to(current_vector.normalized(), drag.axis.vector());
                let angle = drag.angle + delta;
                if angle.is_finite() {
                    drag.angle = angle;
                }
            }
        }
        drag.last_intersection = Some(intersection);

        let Some(new_data) = rotate_light_data(&drag.original_data, drag.axis_parent, drag.angle)
        else {
            return;
        };
        target.bind_mut().preview_data(&new_data);
        drag.current_data = new_data;
        self.drag = Some(GizmoDrag::Rotate(drag));
    }

    /// Finishes a drag and returns the requested transform or light data.
    pub fn finish_drag(&mut self) -> Option<GizmoDragResult> {
        let drag = self.drag.take()?;
        self.hovered = None;
        self.update_highlight();
        Some(match drag {
            GizmoDrag::Translate(drag) => GizmoDragResult::Translate {
                original_position: drag.original_position,
                new_position: drag.current_position,
            },
            GizmoDrag::Rotate(drag) => GizmoDragResult::Rotate {
                original_data: drag.original_data,
                new_data: drag.current_data,
            },
        })
    }

    pub fn restore_position(&mut self, position: Vector3) {
        if let Some(mut target) = self.target.clone() {
            target.set_global_position(position);
        }
        self.base_mut().set_global_position(position);
    }

    pub fn restore_data(&mut self, data: &v_types::Light) {
        if let Some(mut target) = self.target.clone() {
            target.bind_mut().preview_data(data);
        }
    }

    /// Cancels a drag and restores the state from before it started.
    pub fn cancel_drag(&mut self) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        match drag {
            GizmoDrag::Translate(drag) => self.restore_position(drag.original_position),
            GizmoDrag::Rotate(drag) => self.restore_data(&drag.original_data),
        }
        self.hovered = None;
        self.update_highlight();
        true
    }

    fn pick_handle(&self, position: Vector2, camera: &Gd<Camera3D>) -> Option<GizmoHandleId> {
        let from = camera.project_ray_origin(position);
        let to = from + camera.project_ray_normal(position) * camera.get_far();
        let world = camera.get_world_3d()?;
        let mut space = world.get_direct_space_state()?;
        let mut query = PhysicsRayQueryParameters3D::new_gd();
        query.set_from(from);
        query.set_to(to);
        query.set_collision_mask(GIZMO_PICK_COLLISION_LAYER);
        query.set_collide_with_areas(false);
        query.set_collide_with_bodies(true);

        let result = space.intersect_ray(&query);
        if result.is_empty() {
            return None;
        }
        let collider = result
            .get(&Variant::from("collider"))?
            .try_to::<Gd<Node>>()
            .ok()?;
        GizmoHandleId::from_body_name(&collider.get_name().to_string())
    }

    fn drag_plane(axis: GizmoAxis, origin: Vector3, camera: &Gd<Camera3D>) -> Plane {
        if axis.is_plane() {
            return Plane::from_point_normal(origin, axis.vector());
        }

        let axis_vector = axis.vector();
        let mut normal = camera.get_global_position() - origin;
        match axis {
            GizmoAxis::X => normal.x = 0.0,
            GizmoAxis::Y => normal.y = 0.0,
            GizmoAxis::Z => normal.z = 0.0,
            GizmoAxis::Yz | GizmoAxis::Xz | GizmoAxis::Xy => unreachable!(),
        }
        if normal.length_squared() <= f32::EPSILON {
            normal = axis_vector.cross(Vector3::UP);
            if normal.length_squared() <= f32::EPSILON {
                normal = axis_vector.cross(Vector3::RIGHT);
            }
        }
        Plane::from_point_normal(origin, normal.normalized())
    }

    fn rotation_axis_parent(target: &Gd<Sr2Light>, world_axis: Vector3) -> Option<Vector3> {
        let inverse_parent = target
            .get_parent_node_3d()
            .map(|parent| parent.get_global_transform().affine_inverse().basis)
            .unwrap_or(Basis::IDENTITY);
        let axis = inverse_parent * world_axis;
        if !axis.is_finite() || axis.length_squared() <= f32::EPSILON {
            return None;
        }
        Some(axis.normalized())
    }

    fn intersect_ray_plane(from: Vector3, direction: Vector3, plane: Plane) -> Option<Vector3> {
        let denominator = plane.normal.dot(direction);
        if denominator.abs() <= 1.0e-5 {
            return None;
        }
        let distance = (plane.d - plane.normal.dot(from)) / denominator;
        if distance < 0.0 || !distance.is_finite() {
            return None;
        }
        let intersection = from + direction * distance;
        intersection.is_finite().then_some(intersection)
    }

    fn update_visibility(&mut self) {
        let visible = match (self.target.clone(), self.camera.clone()) {
            (Some(target), Some(camera)) => {
                target.is_visible_in_tree()
                    && camera.get_cull_mask_value(RenderLayer::Lights.layer_number() as i32)
                    && camera.get_cull_mask_value(RenderLayer::Gizmos.layer_number() as i32)
            }
            _ => false,
        };
        self.base_mut().set_visible(visible);
    }

    fn update_highlight(&mut self) {
        let highlight = self.highlight_material.clone();
        let hovered = self.hovered;
        for handle in &mut self.handles {
            let material = if hovered == Some(handle.id()) {
                highlight.clone().unwrap_or_else(|| handle.material.clone())
            } else {
                handle.material.clone()
            };
            for mesh in &mut handle.meshes {
                mesh.set_material_override(&material);
            }
        }
    }

    fn setup_handles(&mut self) {
        if !self.handles.is_empty() {
            return;
        }
        self.highlight_material = Some(Self::make_material(Color::from_rgb(1.0, 1.0, 1.0)));
        for mode in [GizmoMode::Translate, GizmoMode::Rotate] {
            let axes: &[GizmoAxis] = match mode {
                GizmoMode::Translate => &GizmoAxis::ALL[..],
                GizmoMode::Rotate => &GizmoAxis::ROTATION_AXES[..],
            };
            for &axis in axes {
                self.handles.push(GizmoHandle {
                    mode,
                    axis,
                    meshes: Vec::new(),
                    body: None,
                    material: Self::make_material(axis.color()),
                });
            }
        }
        for index in 0..self.handles.len() {
            let (mode, axis) = {
                let handle = &self.handles[index];
                (handle.mode, handle.axis)
            };
            match mode {
                GizmoMode::Translate if axis.is_plane() => self.setup_plane_handle(index),
                GizmoMode::Translate => self.setup_axis_handle(index),
                GizmoMode::Rotate => self.setup_rotation_handle(index),
            }
        }
        self.update_mode_handles();
        self.update_highlight();
    }

    fn update_mode_handles(&mut self) {
        let mode = self.mode;
        for handle in &mut self.handles {
            let enabled = handle.mode == mode;
            for mesh in &mut handle.meshes {
                mesh.set_visible(enabled);
            }
            if let Some(mut body) = handle.body.clone() {
                body.set_collision_layer(if enabled {
                    GIZMO_PICK_COLLISION_LAYER
                } else {
                    0
                });
            }
        }
    }

    fn setup_axis_handle(&mut self, index: usize) {
        let axis = self.handles[index].axis;
        let axis_vector = axis.vector();
        let basis = Self::basis_from_y(axis_vector);
        let material = self.handles[index].material.clone();

        let mut rod = CylinderMesh::new_gd();
        rod.set_top_radius(ROD_RADIUS);
        rod.set_bottom_radius(ROD_RADIUS);
        rod.set_height(ROD_HEIGHT);
        rod.set_radial_segments(4);
        rod.set_rings(0);
        let rod: Gd<Mesh> = rod.upcast();
        self.add_mesh(
            index,
            &rod,
            Transform3D::new(basis, axis_vector * (ROD_HEIGHT * 0.5)),
            &material,
        );

        let mut tip = CylinderMesh::new_gd();
        tip.set_top_radius(0.0);
        tip.set_bottom_radius(TIP_RADIUS);
        tip.set_height(TIP_HEIGHT);
        tip.set_radial_segments(16);
        tip.set_rings(0);
        let tip: Gd<Mesh> = tip.upcast();
        self.add_mesh(
            index,
            &tip,
            Transform3D::new(basis, axis_vector * (ROD_HEIGHT + TIP_HEIGHT * 0.35)),
            &material,
        );

        let mut shape = CylinderShape3D::new_gd();
        shape.set_radius(PICK_RADIUS);
        shape.set_height(PICK_HEIGHT);
        let shape: Gd<Shape3D> = shape.upcast();
        self.add_body(
            index,
            &axis.body_name(GizmoMode::Translate),
            &shape,
            Transform3D::new(basis, axis_vector * (PICK_HEIGHT * 0.5)),
        );
    }

    fn setup_plane_handle(&mut self, index: usize) {
        let axis = self.handles[index].axis;
        let normal = axis.vector();
        let center = match axis {
            GizmoAxis::Yz => Vector3::new(0.0, 0.25, 0.25),
            GizmoAxis::Xz => Vector3::new(0.25, 0.0, 0.25),
            GizmoAxis::Xy => Vector3::new(0.25, 0.25, 0.0),
            GizmoAxis::X | GizmoAxis::Y | GizmoAxis::Z => unreachable!(),
        };
        let basis = Self::basis_from_y(normal);
        let material = self.handles[index].material.clone();

        let mut plane = BoxMesh::new_gd();
        plane.set_size(Vector3::new(PLANE_SIZE, 0.01, PLANE_SIZE));
        let plane: Gd<Mesh> = plane.upcast();
        self.add_mesh(index, &plane, Transform3D::new(basis, center), &material);

        let mut shape = BoxShape3D::new_gd();
        shape.set_size(Vector3::new(
            PLANE_SIZE * 2.0,
            PLANE_PICK_THICKNESS,
            PLANE_SIZE * 2.0,
        ));
        let shape: Gd<Shape3D> = shape.upcast();
        self.add_body(
            index,
            &axis.body_name(GizmoMode::Translate),
            &shape,
            Transform3D::new(basis, center),
        );
    }

    fn setup_rotation_handle(&mut self, index: usize) {
        let axis = self.handles[index].axis;
        let basis = Self::basis_from_y(axis.vector());
        let material = self.handles[index].material.clone();

        let mut torus = TorusMesh::new_gd();
        torus.set_inner_radius(ROTATION_RADIUS - ROTATION_TUBE_RADIUS);
        torus.set_outer_radius(ROTATION_RADIUS + ROTATION_TUBE_RADIUS);
        torus.set_rings(ROTATION_RINGS);
        torus.set_ring_segments(ROTATION_RING_SEGMENTS);
        let torus: Gd<Mesh> = torus.upcast();
        self.add_mesh(
            index,
            &torus,
            Transform3D::new(basis, Vector3::ZERO),
            &material,
        );
        self.add_rotation_body(index, &axis.body_name(GizmoMode::Rotate), basis);
    }

    fn add_mesh(
        &mut self,
        handle: usize,
        mesh: &Gd<Mesh>,
        transform: Transform3D,
        material: &Gd<StandardMaterial3D>,
    ) {
        let mut instance = MeshInstance3D::new_alloc();
        instance.set_mesh(mesh);
        instance.set_transform(transform);
        instance.set_material_override(material);
        instance.set_layer_mask(RenderLayer::Gizmos.mask());
        instance.set_cast_shadows_setting(ShadowCastingSetting::OFF);
        self.base_mut().add_child(&instance);
        self.handles[handle].meshes.push(instance);
    }

    fn add_body(&mut self, handle: usize, name: &str, shape: &Gd<Shape3D>, transform: Transform3D) {
        let mut collision = CollisionShape3D::new_alloc();
        collision.set_shape(shape);
        collision.set_transform(transform);

        let mut body = StaticBody3D::new_alloc();
        body.set_name(name);
        body.set_collision_layer(GIZMO_PICK_COLLISION_LAYER);
        body.set_collision_mask(0);
        body.add_child(&collision);
        self.base_mut().add_child(&body);
        self.handles[handle].body = Some(body);
    }

    fn add_rotation_body(&mut self, handle: usize, name: &str, ring_basis: Basis) {
        let mut body = StaticBody3D::new_alloc();
        body.set_name(name);
        body.set_collision_layer(GIZMO_PICK_COLLISION_LAYER);
        body.set_collision_mask(0);

        let segment_length = TAU * ROTATION_RADIUS / ROTATION_PICK_SEGMENTS as f32 * 1.3;
        for segment in 0..ROTATION_PICK_SEGMENTS {
            let angle = TAU * (segment as f32 + 0.5) / ROTATION_PICK_SEGMENTS as f32;
            let point = Vector3::new(
                ROTATION_RADIUS * angle.cos(),
                0.0,
                ROTATION_RADIUS * angle.sin(),
            );
            let tangent = Vector3::new(-angle.sin(), 0.0, angle.cos()).normalized();
            let normal = Vector3::UP;
            let binormal = tangent.cross(normal).normalized();
            let segment_basis = Basis::from_cols(tangent, normal, binormal);
            let transform = Transform3D::new(ring_basis * segment_basis, ring_basis * point);

            let mut shape = BoxShape3D::new_gd();
            shape.set_size(Vector3::new(
                segment_length,
                ROTATION_PICK_THICKNESS,
                ROTATION_PICK_THICKNESS,
            ));
            let shape: Gd<Shape3D> = shape.upcast();
            let mut collision = CollisionShape3D::new_alloc();
            collision.set_shape(&shape);
            collision.set_transform(transform);
            body.add_child(&collision);
        }

        self.base_mut().add_child(&body);
        self.handles[handle].body = Some(body);
    }

    fn make_material(color: Color) -> Gd<StandardMaterial3D> {
        let mut material = StandardMaterial3D::new_gd();
        material.set_shading_mode(ShadingMode::UNSHADED);
        material.set_albedo(color);
        material.set_flag(Flags::DISABLE_DEPTH_TEST, true);
        material.set_depth_draw_mode(DepthDrawMode::DISABLED);
        material.set_cull_mode(CullMode::DISABLED);
        material.set_render_priority(127);
        material
    }

    fn basis_from_y(y: Vector3) -> Basis {
        let y = y.normalized();
        let reference = if y.dot(Vector3::UP).abs() > 0.99 {
            Vector3::RIGHT
        } else {
            Vector3::UP
        };
        let x = reference.cross(y).normalized();
        let z = x.cross(y).normalized();
        Basis::from_cols(x, y, z)
    }
}
