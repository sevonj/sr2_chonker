// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: 2025 sevonj
/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */

//! This module contains Godot-instanceable types that correspond to the bare SR2 types.
//! Lossless conversion between the two should eventually be implemented.
//! This depends on `v_types`, but shouldn't depend on the editor.

mod aabb;
mod chunk;
mod chunk_save;
mod document;
mod light;
mod light_model;
mod mesh;
mod object;
mod render_layers;
mod transform;
mod visibility;
mod world_collision;

pub use aabb::*;
pub use chunk::*;
pub use document::*;
pub use light::*;
pub use light_model::*;
pub use mesh::*;
pub use object::*;
pub use render_layers::*;
pub use transform::*;
pub use visibility::*;
pub use world_collision::*;
