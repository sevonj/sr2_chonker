// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: 2025 sevonj
/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */

use godot::prelude::*;

use godot::classes::control::SizeFlags;
use godot::classes::{GridContainer, Label, LineEdit, SpinBox};

/// Construction options shared by numeric inspector controls. The inspector
/// remains responsible for validating the value and interpreting the field ID.
#[derive(Debug, Clone, Copy)]
pub struct NumberInputOptions {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub tooltip: Option<&'static str>,
}

impl NumberInputOptions {
    pub const fn new(min: f64, max: f64, step: f64) -> Self {
        Self {
            min,
            max,
            step,
            tooltip: None,
        }
    }
}

pub fn add_text_edit_row<T: GodotClass>(
    grid: &mut Gd<GridContainer>,
    title: &str,
    value: &str,
    receiver: &Gd<T>,
    signal: &str,
    method: &str,
) {
    let mut title_label = Label::new_alloc();
    title_label.set_text(title);
    grid.add_child(&title_label);

    let mut input = LineEdit::new_alloc();
    input.set_name(method);
    input.set_text(value);
    input.set_h_size_flags(SizeFlags::EXPAND_FILL);
    input.connect(signal, &Callable::from_object_method(receiver, method));
    grid.add_child(&input);
}

pub fn make_spin_input<T: GodotClass>(
    value: f64,
    options: NumberInputOptions,
    receiver: &Gd<T>,
    method: &str,
    field: u32,
) -> Gd<SpinBox> {
    let mut input = SpinBox::new_alloc();
    input.set_min(options.min);
    input.set_max(options.max);
    input.set_step(options.step);
    input.set_value_no_signal(value);
    input.set_h_size_flags(SizeFlags::EXPAND_FILL);
    if let Some(tooltip) = options.tooltip {
        input.set_tooltip_text(tooltip);
    }
    input.connect(
        "value_changed",
        &Callable::from_object_method(receiver, method).bind(&[Variant::from(field)]),
    );
    input
}

pub fn add_spin_row<T: GodotClass>(
    grid: &mut Gd<GridContainer>,
    title: &str,
    value: f64,
    options: NumberInputOptions,
    receiver: &Gd<T>,
    method: &str,
    field: u32,
) {
    let mut title_label = Label::new_alloc();
    title_label.set_text(title);
    grid.add_child(&title_label);
    grid.add_child(&make_spin_input(value, options, receiver, method, field));
}

pub fn add_vector3_row<T: GodotClass>(
    grid: &mut Gd<GridContainer>,
    title: &str,
    values: [f32; 3],
    start_field: u32,
    options: NumberInputOptions,
    receiver: &Gd<T>,
    method: &str,
) {
    let mut title_label = Label::new_alloc();
    title_label.set_text(title);
    grid.add_child(&title_label);

    let mut axes = GridContainer::new_alloc();
    axes.set_name(title);
    axes.set_columns(2);
    axes.set_h_size_flags(SizeFlags::EXPAND_FILL);
    let axis_names = ["X", "Y", "Z"];
    for (index, value) in values.iter().enumerate() {
        let mut axis_label = Label::new_alloc();
        axis_label.set_text(axis_names[index]);
        axes.add_child(&axis_label);
        axes.add_child(&make_spin_input(
            *value as f64,
            options,
            receiver,
            method,
            start_field + index as u32,
        ));
    }
    grid.add_child(&axes);
}
