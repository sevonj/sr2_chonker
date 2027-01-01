// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: 2025 sevonj
/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */

use godot::builtin::{Basis, Vector3};
use v_types::ChunkPlacement;

fn vector_to_row(vector: &v_types::Vector) -> Vector3 {
    Vector3 {
        x: vector.x,
        y: vector.y,
        z: vector.z,
    }
}

pub fn sr2_xform_to_godot(xform: &ChunkPlacement) -> Basis {
    Basis {
        rows: [
            vector_to_row(&xform.right),
            vector_to_row(&xform.up),
            vector_to_row(&xform.forward),
        ],
    }
}
