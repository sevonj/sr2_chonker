// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: 2025 sevonj
/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */

use godot::builtin::{Basis, EulerOrder, Vector3};
use v_types::{ChunkPlacement, Vector};

/// The SR2 axes of an object placement, kept separate from the other placement
/// fields so basis conversion does not require synthesizing a whole record.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sr2Basis {
    pub right: Vector,
    pub up: Vector,
    pub forward: Vector,
}

impl Sr2Basis {
    pub fn from_placement(placement: &ChunkPlacement) -> Self {
        Self {
            right: placement.right,
            up: placement.up,
            forward: placement.forward,
        }
    }
}

pub fn sr2_vec_to_godot(vector: &Vector) -> Vector3 {
    Vector3 {
        x: -vector.x,
        y: vector.y,
        z: vector.z,
    }
}

pub fn godot_vec_to_sr2(vector: &Vector3) -> Vector {
    Vector {
        x: -vector.x,
        y: vector.y,
        z: vector.z,
    }
}

/// Converts placement axes using the editor's current row convention.
///
/// The orientation ground truth for object rotations is still being
/// characterized. Keep this conversion lossless and explicit until that
/// convention is established; positions and vertices use the mirror above.
pub fn sr2_basis_to_godot(basis: &Sr2Basis) -> Basis {
    Basis {
        rows: [
            vector_to_row(&basis.right),
            vector_to_row(&basis.up),
            vector_to_row(&basis.forward),
        ],
    }
}

pub fn godot_basis_to_sr2(basis: &Basis) -> Sr2Basis {
    Sr2Basis {
        right: row_to_vector(&basis.rows[0]),
        up: row_to_vector(&basis.rows[1]),
        forward: row_to_vector(&basis.rows[2]),
    }
}

pub fn sr2_xform_to_godot(placement: &ChunkPlacement) -> Basis {
    sr2_basis_to_godot(&Sr2Basis::from_placement(placement))
}

pub fn godot_xform_to_sr2(basis: &Basis) -> Sr2Basis {
    godot_basis_to_sr2(basis)
}

fn vector_to_row(vector: &Vector) -> Vector3 {
    Vector3 {
        x: vector.x,
        y: vector.y,
        z: vector.z,
    }
}

fn row_to_vector(row: &Vector3) -> Vector {
    Vector {
        x: row.x,
        y: row.y,
        z: row.z,
    }
}

/// Raw SR2 light rotation rows to a Godot basis. Light Euler editing uses
/// SR2 coordinates directly and therefore does not apply the position mirror.
pub fn rotation_to_basis(rotation: [f32; 9]) -> Basis {
    Basis {
        rows: [
            Vector3::new(rotation[0], rotation[1], rotation[2]),
            Vector3::new(rotation[3], rotation[4], rotation[5]),
            Vector3::new(rotation[6], rotation[7], rotation[8]),
        ],
    }
}

pub fn basis_to_rotation(basis: &Basis) -> [f32; 9] {
    let rows = basis.rows;
    [
        rows[0].x, rows[0].y, rows[0].z, rows[1].x, rows[1].y, rows[1].z, rows[2].x, rows[2].y,
        rows[2].z,
    ]
}

pub fn rotation_to_euler(rotation: [f32; 9]) -> [f32; 3] {
    let basis = rotation_to_basis(rotation);
    if !basis.is_finite() {
        return [0.0; 3];
    }
    let euler = basis.orthonormalized().get_euler_with(EulerOrder::YXZ);
    if euler.is_finite() {
        [euler.x, euler.y, euler.z]
    } else {
        [0.0; 3]
    }
}

pub fn rotation_from_euler(euler: [f32; 3]) -> Option<[f32; 9]> {
    if euler.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let basis = Basis::from_euler(EulerOrder::YXZ, Vector3::new(euler[0], euler[1], euler[2]));
    if !basis.is_finite() {
        return None;
    }
    Some(basis_to_rotation(&basis))
}

/// Converts parent-frame basis rows and spotlight direction to another parent
/// frame. The relative basis maps source-parent Godot vectors into the target
/// parent's frame.
pub fn transform_light_data_to_parent(
    data: &v_types::Light,
    relative_basis: Basis,
) -> Option<v_types::Light> {
    if !relative_basis.is_finite() {
        return None;
    }
    let mut transformed = data.clone();

    for row in 0..3 {
        let source = Vector {
            x: data.rotation[row * 3],
            y: data.rotation[row * 3 + 1],
            z: data.rotation[row * 3 + 2],
        };
        let vector = transform_parent_vector(&source, relative_basis)?;
        transformed.rotation[row * 3] = vector.x;
        transformed.rotation[row * 3 + 1] = vector.y;
        transformed.rotation[row * 3 + 2] = vector.z;
    }

    let direction = Vector {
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

/// Re-expresses light orientation and spotlight direction from one world-space
/// parent frame to another. Position and parent fields are left untouched.
pub fn transform_light_data_between_parents(
    data: &v_types::Light,
    source_parent: Basis,
    target_parent: Basis,
) -> Option<v_types::Light> {
    if !source_parent.is_finite()
        || !target_parent.is_finite()
        || source_parent.determinant().abs() <= f32::EPSILON
        || target_parent.determinant().abs() <= f32::EPSILON
    {
        return None;
    }
    let relative = target_parent.inverse() * source_parent;
    transform_light_data_to_parent(data, relative)
}

/// Applies copied light parameters to a target while retaining the target's
/// position and parent. Orientation and spotlight direction are converted from
/// the source parent's frame into the target parent's frame.
pub fn copy_light_params_to_target(
    source: &v_types::Light,
    source_parent: Basis,
    target: &v_types::Light,
    target_parent: Basis,
) -> Option<v_types::Light> {
    let mut copied = source.clone();
    copied.position = target.position;
    copied.parent_object_idx = target.parent_object_idx;
    transform_light_data_between_parents(&copied, source_parent, target_parent)
}

fn transform_parent_vector(vector: &Vector, basis: Basis) -> Option<Vector> {
    let transformed = basis * sr2_vec_to_godot(vector);
    if !transformed.is_finite() {
        return None;
    }
    Some(godot_vec_to_sr2(&transformed))
}

/// Rotates the stored basis rows and spotlight direction in the light's parent
/// frame. `axis_parent` is expressed in Godot parent-frame coordinates.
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
        let source = Vector {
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

    let direction = sr2_vec_to_godot(&Vector {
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

    fn assert_vector(actual: Vector, expected: [f32; 3]) {
        const EPSILON: f32 = 1e-5;
        assert!((actual.x - expected[0]).abs() < EPSILON);
        assert!((actual.y - expected[1]).abs() < EPSILON);
        assert!((actual.z - expected[2]).abs() < EPSILON);
    }

    fn assert_euler(actual: [f32; 3], expected: [f32; 3]) {
        for (actual, expected) in actual.into_iter().zip(expected) {
            assert!((actual - expected).abs() < 1e-4, "{actual} != {expected}");
        }
    }

    fn row(light: &v_types::Light, index: usize) -> Vector {
        Vector {
            x: light.rotation[index * 3],
            y: light.rotation[index * 3 + 1],
            z: light.rotation[index * 3 + 2],
        }
    }

    fn direction(light: &v_types::Light) -> Vector {
        Vector {
            x: light.unk_0x30,
            y: light.unk_0x34,
            z: light.unk_0x38,
        }
    }

    fn identity_light() -> v_types::Light {
        v_types::Light {
            rotation: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            unk_0x30: -1.0,
            unk_0x34: 0.0,
            unk_0x38: 0.0,
            ..Default::default()
        }
    }

    #[test]
    fn sr2_godot_vector_round_trip() {
        let sr2 = Vector {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let godot = sr2_vec_to_godot(&sr2);
        assert_eq!(godot, Vector3::new(-1.0, 2.0, 3.0));
        assert_vector(godot_vec_to_sr2(&godot), [1.0, 2.0, 3.0]);
    }

    #[test]
    fn object_basis_conversion_is_lossless_for_nonsymmetric_axes() {
        let sr2 = Sr2Basis {
            right: Vector {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            up: Vector {
                x: 4.0,
                y: 5.0,
                z: 6.0,
            },
            forward: Vector {
                x: 7.0,
                y: 8.0,
                z: 10.0,
            },
        };
        let godot = sr2_basis_to_godot(&sr2);
        assert!(godot.is_finite());
        assert_eq!(godot_basis_to_sr2(&godot), sr2);
    }

    #[test]
    fn euler_round_trip_and_invalid_input() {
        let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        assert_eq!(rotation_to_euler(identity), [0.0; 3]);
        for euler in [[0.0, 0.0, 0.0], [0.2, -0.4, 0.3], [FRAC_PI_2, 0.0, 0.0]] {
            let rotation = rotation_from_euler(euler).unwrap();
            assert_euler(rotation_to_euler(rotation), euler);
        }
        assert!(rotation_from_euler([f32::NAN, 0.0, 0.0]).is_none());
        assert_eq!(rotation_to_euler([f32::NAN; 9]), [0.0; 3]);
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
        let relative = Basis {
            rows: [
                Vector3::new(0.0, -1.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(0.0, 0.0, 1.0),
            ],
        };
        let transformed = transform_light_data_to_parent(&identity_light(), relative).unwrap();
        assert_vector(row(&transformed, 0), [0.0, -1.0, 0.0]);
        assert_vector(row(&transformed, 1), [1.0, 0.0, 0.0]);
        assert_vector(row(&transformed, 2), [0.0, 0.0, 1.0]);
        assert_vector(direction(&transformed), [0.0, 1.0, 0.0]);
    }

    #[test]
    fn between_parents_preserves_world_direction() {
        let light = identity_light();
        let source = Basis::IDENTITY;
        let target = Basis {
            rows: [
                Vector3::new(0.0, -1.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(0.0, 0.0, 1.0),
            ],
        };
        let transformed = transform_light_data_between_parents(&light, source, target).unwrap();
        let source_world = source * sr2_vec_to_godot(&direction(&light));
        let target_world = target * sr2_vec_to_godot(&direction(&transformed));
        assert!((source_world - target_world).length() < 1e-4);
        assert!(transform_light_data_between_parents(
            &light,
            source,
            Basis {
                rows: [Vector3::ZERO, Vector3::ZERO, Vector3::ZERO],
            }
        )
        .is_none());
    }

    #[test]
    fn copy_params_preserves_target_position_and_parent() {
        let source = identity_light();
        let mut target = identity_light();
        target.position = Vector {
            x: 9.0,
            y: 8.0,
            z: 7.0,
        };
        target.parent_object_idx = 4;
        let target_parent = Basis {
            rows: [
                Vector3::new(0.0, -1.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(0.0, 0.0, 1.0),
            ],
        };

        let copied =
            copy_light_params_to_target(&source, Basis::IDENTITY, &target, target_parent).unwrap();
        assert_vector(copied.position, [9.0, 8.0, 7.0]);
        assert_eq!(copied.parent_object_idx, 4);
        assert_vector(direction(&copied), [0.0, -1.0, 0.0]);

        let source_world = Basis::IDENTITY * sr2_vec_to_godot(&direction(&source));
        let target_world = target_parent * sr2_vec_to_godot(&direction(&copied));
        assert!((source_world - target_world).length() < 1e-4);
    }

    #[test]
    fn rotate_light_data_known_quarter_turn() {
        let rotated =
            rotate_light_data(&identity_light(), Vector3::new(0.0, 0.0, 1.0), FRAC_PI_2).unwrap();
        assert_vector(direction(&rotated), [0.0, 1.0, 0.0]);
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
