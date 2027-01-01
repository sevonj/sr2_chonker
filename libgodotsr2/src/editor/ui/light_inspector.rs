use godot::builtin::EulerOrder;
use godot::classes::control::SizeFlags;
use godot::prelude::*;

use std::f32::consts::PI;

use godot::classes::{
    Button, CheckBox, ColorPicker, GridContainer, HBoxContainer, IMarginContainer, Label, LineEdit,
    MarginContainer, OptionButton, SpinBox, VBoxContainer,
};

use crate::sr2_godot::{Chunk, Sr2LightData};

const FIELD_POSITION_X: u32 = 0;
const FIELD_POSITION_Y: u32 = 1;
const FIELD_POSITION_Z: u32 = 2;
const FIELD_INNER_RADIUS: u32 = 3;
const FIELD_OUTER_RADIUS: u32 = 4;
const FIELD_FADE_DISTANCE: u32 = 5;
const FIELD_UNK_0X14: u32 = 6;
const FIELD_UNK_0X30: u32 = 7;
const FIELD_UNK_0X34: u32 = 8;
const FIELD_UNK_0X38: u32 = 9;
const FIELD_UNK_0X88: u32 = 10;
const FIELD_INNER_CONE_HALF_ANGLE: u32 = 11;
const FIELD_OUTER_CONE_HALF_ANGLE: u32 = 12;
const FIELD_ROTATION_START: u32 = 13;

const FIELD_UNK_0X18: u32 = 0;
const FIELD_UNK_0X1C: u32 = 1;
const FIELD_UNK_0X8C: u32 = 2;
const FIELD_UNK_0X90: u32 = 3;

#[derive(Debug, GodotClass)]
#[class(no_init, base=MarginContainer)]
pub struct LightInspector {
    chunk: Gd<Chunk>,
    light_index: usize,
    rotation_euler: [f32; 3],
    keyframe_status: Option<Gd<Label>>,

    base: Base<MarginContainer>,
}

#[godot_api]
impl IMarginContainer for LightInspector {
    fn ready(&mut self) {
        self.base_mut().set_h_size_flags(SizeFlags::EXPAND_FILL);
        self.setup_ui();
    }
}

#[godot_api]
impl LightInspector {
    #[signal]
    fn parent_changed(idx: u32);

    #[signal]
    fn parent_selected(idx: u32);

    #[signal]
    fn edit_started();

    #[func]
    fn set_number(&mut self, value: f64, field: u32) {
        let Some(mut data) = self.chunk.bind().light_data(self.light_index) else {
            return;
        };
        let value = value as f32;
        if let Err(message) = validate_number(field, value) {
            godot_warn!("{message}");
            return;
        }
        match field {
            FIELD_POSITION_X => data.data.position.x = value,
            FIELD_POSITION_Y => data.data.position.y = value,
            FIELD_POSITION_Z => data.data.position.z = value,
            FIELD_INNER_RADIUS => data.data.inner_radius = value,
            FIELD_OUTER_RADIUS => data.data.outer_radius = value,
            FIELD_FADE_DISTANCE => data.data.fade_distance = value,
            FIELD_UNK_0X14 => data.data.unk_0x14 = value,
            FIELD_UNK_0X30 => data.data.unk_0x30 = value,
            FIELD_UNK_0X34 => data.data.unk_0x34 = value,
            FIELD_UNK_0X38 => data.data.unk_0x38 = value,
            FIELD_UNK_0X88 => data.data.unk_0x88 = value,
            FIELD_INNER_CONE_HALF_ANGLE => {
                data.data.inner_cone_half_angle = value.clamp(0.0, PI);
            }
            FIELD_OUTER_CONE_HALF_ANGLE => {
                data.data.outer_cone_half_angle = value.clamp(0.0, PI);
            }
            field if (FIELD_ROTATION_START..FIELD_ROTATION_START + 3).contains(&field) => {
                if !value.is_finite() {
                    return;
                }
                let axis = (field - FIELD_ROTATION_START) as usize;
                let mut euler = self.rotation_euler;
                euler[axis] = value;
                let rotation = rotation_from_euler(euler);
                if rotation.iter().any(|value| !value.is_finite()) {
                    return;
                }
                data.data.rotation = rotation;
                if self.update(data) {
                    self.rotation_euler = euler;
                }
                return;
            }
            _ => return,
        }
        self.update(data);
    }

    #[func]
    fn set_integer(&mut self, value: f64, field: u32) {
        let Some(mut data) = self.chunk.bind().light_data(self.light_index) else {
            return;
        };
        let Some(value) = finite_i64(value) else {
            godot_warn!("Light integer values must be finite and fit in i64");
            return;
        };
        match field {
            FIELD_UNK_0X18 => {
                let Ok(value) = u32::try_from(value) else {
                    godot_warn!("Value does not fit in u32");
                    return;
                };
                data.data.unk_0x18 = value;
            }
            FIELD_UNK_0X1C => {
                let Ok(value) = u32::try_from(value) else {
                    godot_warn!("Value does not fit in u32");
                    return;
                };
                data.data.unk_0x1c = value;
            }
            FIELD_UNK_0X8C => {
                let Ok(value) = i32::try_from(value) else {
                    godot_warn!("Value does not fit in i32");
                    return;
                };
                data.data.unk_0x8c = value;
            }
            FIELD_UNK_0X90 => {
                let Ok(value) = i32::try_from(value) else {
                    godot_warn!("Value does not fit in i32");
                    return;
                };
                data.data.unk_0x90 = value;
            }
            _ => return,
        }
        self.update(data);
    }

    #[func]
    fn set_color(&mut self, color: Color) {
        if ![color.r, color.g, color.b]
            .into_iter()
            .all(|component| component.is_finite())
        {
            godot_warn!("Light color components must be finite");
            return;
        }
        let Some(mut data) = self.chunk.bind().light_data(self.light_index) else {
            return;
        };
        data.data.color.x = color.r;
        data.data.color.y = color.g;
        data.data.color.z = color.b;
        self.update(data);
    }

    #[func]
    fn set_flag(&mut self, value: bool, flag: i32) {
        let Some(mut data) = self.chunk.bind().light_data(self.light_index) else {
            return;
        };
        if value {
            data.data.flags |= flag;
        } else {
            data.data.flags &= !flag;
        }
        self.update(data);
    }

    #[func]
    fn set_light_name(&mut self, value: GString) {
        let Some(mut data) = self.chunk.bind().light_data(self.light_index) else {
            return;
        };
        data.name = value.to_string();
        self.update(data);
    }

    #[func]
    fn set_parent(&mut self, selected: i64) {
        let object_count = self.chunk.bind().objects.len();
        let parent = if selected <= 0 {
            -1
        } else if selected as usize <= object_count {
            selected as i32 - 1
        } else {
            return;
        };
        let Some(mut data) = self.chunk.bind().light_data(self.light_index) else {
            return;
        };
        let parent_changed = data.data.parent_object_idx != parent;
        data.data.parent_object_idx = parent;
        if self.update(data) && parent_changed {
            let index = self.light_index as u32;
            self.base_mut()
                .emit_signal("parent_changed", &[Variant::from(index)]);
        }
    }

    #[func]
    fn select_parent(&mut self) {
        let Some(data) = self.chunk.bind().light_data(self.light_index) else {
            return;
        };
        let Ok(parent) = u32::try_from(data.data.parent_object_idx) else {
            return;
        };
        self.base_mut()
            .emit_signal("parent_selected", &[Variant::from(parent)]);
    }

    #[func]
    fn set_unknown_array(&mut self, value: bool) {
        let Some(mut data) = self.chunk.bind().light_data(self.light_index) else {
            return;
        };
        data.included_in_unknown_array = value;
        self.update(data);
    }

    #[func]
    fn set_unkshort_sign(&mut self, value: bool) {
        let Some(mut data) = self.chunk.bind().light_data(self.light_index) else {
            return;
        };
        data.num_unkshorts_neg = value;
        self.update(data);
    }

    #[func]
    fn set_keyframes(&mut self, value: GString) {
        let Some(mut data) = self.chunk.bind().light_data(self.light_index) else {
            return;
        };
        let text = value.to_string();
        let Some(values) = parse_float_list(&text) else {
            self.set_keyframe_hint_visible(true);
            godot_warn!("Brightness keyframes must be comma-separated numbers");
            return;
        };
        data.brightness_keyframes = values;
        let updated = self.update(data);
        self.set_keyframe_hint_visible(!updated);
    }

    #[func]
    fn on_keyframes_edited(&mut self, _value: GString) {
        self.set_keyframe_hint_visible(true);
    }

    #[func]
    fn set_unkshorts(&mut self, value: GString) {
        let Some(mut data) = self.chunk.bind().light_data(self.light_index) else {
            return;
        };
        let Some(values) = parse_u16_list(&value.to_string()) else {
            godot_warn!("Unknown shorts must be comma-separated integers from 0 to 65535");
            return;
        };
        data.unkshorts = values;
        self.update(data);
    }
}

impl LightInspector {
    pub fn new(chunk: Gd<Chunk>, light_index: usize) -> Gd<Self> {
        Gd::from_init_fn(|base| Self {
            chunk,
            light_index,
            rotation_euler: [0.0; 3],
            keyframe_status: None,
            base,
        })
    }

    fn set_keyframe_hint_visible(&mut self, visible: bool) {
        let Some(mut label) = self.keyframe_status.clone() else {
            return;
        };
        label.set_visible(visible);
    }

    fn update(&mut self, data: Sr2LightData) -> bool {
        self.base_mut().emit_signal("edit_started", &[]);
        if !self.chunk.bind_mut().update_light(self.light_index, data) {
            godot_warn!("Could not update light {}", self.light_index);
            return false;
        }
        true
    }

    fn setup_ui(&mut self) {
        let Some(data) = self.chunk.bind().light_data(self.light_index) else {
            godot_error!("Invalid light index: {}", self.light_index);
            return;
        };
        self.rotation_euler = rotation_to_euler(data.data.rotation);

        let mut main_vbox = VBoxContainer::new_alloc();
        main_vbox.set_name("main_vbox");
        main_vbox.set_h_size_flags(SizeFlags::EXPAND_FILL);
        self.base_mut().add_child(&main_vbox);

        let mut grid = GridContainer::new_alloc();
        grid.set_name("properties");
        grid.set_columns(2);
        grid.set_h_size_flags(SizeFlags::EXPAND_FILL);
        main_vbox.add_child(&grid);

        add_text_edit_row(
            &mut grid,
            "Name",
            &data.name,
            &self.to_gd(),
            "text_changed",
            "set_light_name",
        );
        add_parent_row(&mut grid, &data, &self.chunk, &self.to_gd());

        add_vector3_row(
            &mut grid,
            "Position",
            [
                data.data.position.x,
                data.data.position.y,
                data.data.position.z,
            ],
            FIELD_POSITION_X,
            &self.to_gd(),
        );
        add_vector3_row(
            &mut grid,
            "Rotation (SR2, rad)",
            self.rotation_euler,
            FIELD_ROTATION_START,
            &self.to_gd(),
        );

        let float_fields = [
            (
                "Inner cone half angle (rad)",
                data.data.inner_cone_half_angle,
                FIELD_INNER_CONE_HALF_ANGLE,
            ),
            (
                "Outer cone half angle (rad)",
                data.data.outer_cone_half_angle,
                FIELD_OUTER_CONE_HALF_ANGLE,
            ),
            ("Inner radius", data.data.inner_radius, FIELD_INNER_RADIUS),
            ("Outer radius", data.data.outer_radius, FIELD_OUTER_RADIUS),
            (
                "Fade distance",
                data.data.fade_distance,
                FIELD_FADE_DISTANCE,
            ),
            ("Unknown 0x14", data.data.unk_0x14, FIELD_UNK_0X14),
            ("Unknown 0x30", data.data.unk_0x30, FIELD_UNK_0X30),
            ("Unknown 0x34", data.data.unk_0x34, FIELD_UNK_0X34),
            ("Unknown 0x38", data.data.unk_0x38, FIELD_UNK_0X38),
            ("Unknown 0x88", data.data.unk_0x88, FIELD_UNK_0X88),
        ];
        for (title, value, field) in float_fields {
            add_number_row(&mut grid, title, value, field, &self.to_gd());
        }

        add_integer_row(
            &mut grid,
            "Unknown 0x18",
            data.data.unk_0x18 as i64,
            FIELD_UNK_0X18,
            false,
            &self.to_gd(),
        );
        add_integer_row(
            &mut grid,
            "Unknown 0x1C",
            data.data.unk_0x1c as i64,
            FIELD_UNK_0X1C,
            false,
            &self.to_gd(),
        );
        add_integer_row(
            &mut grid,
            "Unknown 0x8C",
            data.data.unk_0x8c as i64,
            FIELD_UNK_0X8C,
            true,
            &self.to_gd(),
        );
        add_integer_row(
            &mut grid,
            "Unknown 0x90",
            data.data.unk_0x90 as i64,
            FIELD_UNK_0X90,
            true,
            &self.to_gd(),
        );

        let mut color_section = VBoxContainer::new_alloc();
        color_section.set_name("color_section");
        color_section.set_h_size_flags(SizeFlags::EXPAND_FILL);

        let mut color_title = Label::new_alloc();
        color_title.set_text("Color");
        color_section.add_child(&color_title);

        let mut color_picker = ColorPicker::new_alloc();
        color_picker.set_edit_alpha(false);
        color_picker.set_pick_color(Color::from_rgb(
            data.data.color.x,
            data.data.color.y,
            data.data.color.z,
        ));
        color_picker.connect(
            "color_changed",
            &Callable::from_object_method(&self.to_gd(), "set_color"),
        );
        color_section.add_child(&color_picker);
        main_vbox.add_child(&color_section);

        let mut list_grid = GridContainer::new_alloc();
        list_grid.set_name("list_properties");
        list_grid.set_columns(2);
        list_grid.set_h_size_flags(SizeFlags::EXPAND_FILL);
        main_vbox.add_child(&list_grid);

        let keyframe_status = add_keyframe_row(
            &mut list_grid,
            &format_list(&data.brightness_keyframes),
            &self.to_gd(),
        );
        self.keyframe_status = Some(keyframe_status);
        add_text_edit_row(
            &mut list_grid,
            "Unknown shorts",
            &format_list(&data.unkshorts),
            &self.to_gd(),
            "text_submitted",
            "set_unkshorts",
        );

        let mut flags_title = Label::new_alloc();
        flags_title.set_text("Flags");
        main_vbox.add_child(&flags_title);

        let flags = [
            (
                "Invert draw distance",
                v_types::Light::FLAG_INVERT_DRAW_DIST,
            ),
            ("Fade enabled", v_types::Light::FLAG_FADE_ENABLED),
            (
                "Disable at daytime",
                v_types::Light::FLAG_DISABLE_AT_DAYTIME,
            ),
            ("Flag 0x40", v_types::Light::FLAG_0X40),
            ("Flag 0x80", v_types::Light::FLAG_0X80),
            ("Light world", v_types::Light::FLAG_LIGHT_WORLD),
            ("Light characters", v_types::Light::FLAG_LIGHT_CHARACTERS),
            (
                "Cast world shadows",
                v_types::Light::FLAG_CAST_WORLD_SHADOWS,
            ),
            (
                "Cast character shadows",
                v_types::Light::FLAG_CAST_CHARACTER_SHADOWS,
            ),
            ("Flag 0x2000", v_types::Light::FLAG_0X2000),
            ("Flag 0x8000", v_types::Light::FLAG_0X8000),
            ("Spotlight", v_types::Light::FLAG_IS_SPOTLIGHT),
        ];
        for (title, flag) in flags {
            let mut checkbox = CheckBox::new_alloc();
            checkbox.set_text(title);
            checkbox.set_pressed_no_signal(data.data.flags & flag != 0);
            checkbox.connect(
                "toggled",
                &Callable::from_object_method(&self.to_gd(), "set_flag")
                    .bind(&[Variant::from(flag)]),
            );
            main_vbox.add_child(&checkbox);
        }

        let mut block_title = Label::new_alloc();
        block_title.set_text("Block data");
        main_vbox.add_child(&block_title);

        let mut unknown_array = CheckBox::new_alloc();
        unknown_array.set_text("Included in unknown array");
        unknown_array.set_pressed_no_signal(data.included_in_unknown_array);
        unknown_array.connect(
            "toggled",
            &Callable::from_object_method(&self.to_gd(), "set_unknown_array"),
        );
        main_vbox.add_child(&unknown_array);

        let mut unkshort_sign = CheckBox::new_alloc();
        unkshort_sign.set_text("Negative unknown-short count");
        unkshort_sign.set_pressed_no_signal(data.num_unkshorts_neg);
        unkshort_sign.connect(
            "toggled",
            &Callable::from_object_method(&self.to_gd(), "set_unkshort_sign"),
        );
        main_vbox.add_child(&unkshort_sign);
    }
}

fn add_text_edit_row(
    grid: &mut Gd<GridContainer>,
    title: &str,
    value: &str,
    inspector: &Gd<LightInspector>,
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
    input.connect(signal, &Callable::from_object_method(inspector, method));
    grid.add_child(&input);
}

fn add_keyframe_row(
    grid: &mut Gd<GridContainer>,
    value: &str,
    inspector: &Gd<LightInspector>,
) -> Gd<Label> {
    let mut title_label = Label::new_alloc();
    title_label.set_text("Brightness keyframes");
    grid.add_child(&title_label);

    let mut input = LineEdit::new_alloc();
    input.set_name("set_keyframes");
    input.set_text(value);
    input.set_h_size_flags(SizeFlags::EXPAND_FILL);
    input.connect(
        "text_changed",
        &Callable::from_object_method(inspector, "on_keyframes_edited"),
    );
    input.connect(
        "text_submitted",
        &Callable::from_object_method(inspector, "set_keyframes"),
    );

    let mut status = Label::new_alloc();
    status.set_name("keyframe_status");
    status.set_text("Press Enter to apply");
    status.set_visible(false);

    let mut controls = VBoxContainer::new_alloc();
    controls.set_h_size_flags(SizeFlags::EXPAND_FILL);
    controls.add_child(&input);
    controls.add_child(&status);
    grid.add_child(&controls);
    status
}

fn add_parent_row(
    grid: &mut Gd<GridContainer>,
    data: &Sr2LightData,
    chunk: &Gd<Chunk>,
    inspector: &Gd<LightInspector>,
) {
    let mut title_label = Label::new_alloc();
    title_label.set_text("Parent");
    grid.add_child(&title_label);

    let objects: Vec<String> = chunk
        .bind()
        .objects
        .iter()
        .map(|object| object.bind().name().to_string())
        .collect();
    let mut button = OptionButton::new_alloc();
    button.set_fit_to_longest_item(false);
    button.set_clip_text(true);
    button.add_item("None");
    let mut selected = 0;
    let mut valid_parent = data.data.parent_object_idx < 0;
    for (index, name) in objects.iter().enumerate() {
        button.add_item(format!("{index}: {name}").as_str());
        if data.data.parent_object_idx == index as i32 {
            selected = index as i32 + 1;
            valid_parent = true;
        }
    }
    if !valid_parent {
        button.add_item(format!("Invalid ({})", data.data.parent_object_idx).as_str());
        selected = objects.len() as i32 + 1;
    }
    button.select(selected);
    button.set_h_size_flags(SizeFlags::EXPAND_FILL);
    button.connect(
        "item_selected",
        &Callable::from_object_method(inspector, "set_parent"),
    );

    let mut select_button = Button::new_alloc();
    select_button.set_name("select_parent");
    select_button.set_text("Select");
    select_button.set_tooltip_text("Select parent object");
    select_button.set_disabled(
        data.data.parent_object_idx < 0 || data.data.parent_object_idx as usize >= objects.len(),
    );
    select_button.connect(
        "pressed",
        &Callable::from_object_method(inspector, "select_parent"),
    );

    let mut parent_controls = HBoxContainer::new_alloc();
    parent_controls.set_h_size_flags(SizeFlags::EXPAND_FILL);
    parent_controls.add_child(&button);
    parent_controls.add_child(&select_button);
    grid.add_child(&parent_controls);
}

fn add_number_row(
    grid: &mut Gd<GridContainer>,
    title: &str,
    value: f32,
    field: u32,
    inspector: &Gd<LightInspector>,
) {
    let mut title_label = Label::new_alloc();
    title_label.set_text(title);
    grid.add_child(&title_label);
    grid.add_child(&make_number_input(value, field, inspector));
}

fn add_integer_row(
    grid: &mut Gd<GridContainer>,
    title: &str,
    value: i64,
    field: u32,
    signed: bool,
    inspector: &Gd<LightInspector>,
) {
    let mut title_label = Label::new_alloc();
    title_label.set_text(title);
    grid.add_child(&title_label);

    let mut input = SpinBox::new_alloc();
    if signed {
        input.set_min(i32::MIN as f64);
        input.set_max(i32::MAX as f64);
    } else {
        input.set_min(0.0);
        input.set_max(u32::MAX as f64);
    }
    input.set_step(1.0);
    input.set_value_no_signal(value as f64);
    input.set_h_size_flags(SizeFlags::EXPAND_FILL);
    input.connect(
        "value_changed",
        &Callable::from_object_method(inspector, "set_integer").bind(&[Variant::from(field)]),
    );
    grid.add_child(&input);
}

fn make_number_input(value: f32, field: u32, inspector: &Gd<LightInspector>) -> Gd<SpinBox> {
    let mut input = SpinBox::new_alloc();
    input.set_min(-1_000_000_000.0);
    input.set_max(1_000_000_000.0);
    if (FIELD_ROTATION_START..FIELD_ROTATION_START + 3).contains(&field) {
        input.set_tooltip_text("SR2 Euler angle in radians (YXZ)");
    } else if field == FIELD_INNER_CONE_HALF_ANGLE || field == FIELD_OUTER_CONE_HALF_ANGLE {
        input.set_min(0.0);
        input.set_max(PI as f64);
        input.set_tooltip_text("Half-angle in radians (0 to PI)");
    }
    input.set_step(0.0001);
    input.set_value_no_signal(value as f64);
    input.set_h_size_flags(SizeFlags::EXPAND_FILL);
    input.connect(
        "value_changed",
        &Callable::from_object_method(inspector, "set_number").bind(&[Variant::from(field)]),
    );
    input
}

fn add_vector3_row(
    grid: &mut Gd<GridContainer>,
    title: &str,
    values: [f32; 3],
    start_field: u32,
    inspector: &Gd<LightInspector>,
) {
    let mut title_label = Label::new_alloc();
    title_label.set_text(title);
    grid.add_child(&title_label);

    let mut axes = GridContainer::new_alloc();
    axes.set_name(title);
    axes.set_columns(2);
    axes.set_h_size_flags(SizeFlags::EXPAND_FILL);
    let axis_names = ["X", "Y", "Z"];
    for (i, value) in values.iter().enumerate() {
        let mut axis_label = Label::new_alloc();
        axis_label.set_text(axis_names[i]);
        axes.add_child(&axis_label);
        axes.add_child(&make_number_input(
            *value,
            start_field + i as u32,
            inspector,
        ));
    }
    grid.add_child(&axes);
}

fn rotation_to_euler(rotation: [f32; 9]) -> [f32; 3] {
    // Keep the stored SR2 rows intact; converting through Godot vectors would flip X.
    let basis = Basis {
        rows: [
            Vector3::new(rotation[0], rotation[1], rotation[2]),
            Vector3::new(rotation[3], rotation[4], rotation[5]),
            Vector3::new(rotation[6], rotation[7], rotation[8]),
        ],
    };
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

fn rotation_from_euler(euler: [f32; 3]) -> [f32; 9] {
    let basis = Basis::from_euler(EulerOrder::YXZ, Vector3::new(euler[0], euler[1], euler[2]));
    let rows = basis.rows;
    [
        rows[0].x, rows[0].y, rows[0].z, rows[1].x, rows[1].y, rows[1].z, rows[2].x, rows[2].y,
        rows[2].z,
    ]
}

fn validate_number(field: u32, value: f32) -> Result<(), &'static str> {
    if !value.is_finite() {
        return Err("Light numeric values must be finite");
    }
    if matches!(
        field,
        FIELD_INNER_RADIUS | FIELD_OUTER_RADIUS | FIELD_FADE_DISTANCE
    ) && value < 0.0
    {
        return Err("Light radii and fade distance must be nonnegative");
    }
    Ok(())
}

fn finite_i64(value: f64) -> Option<i64> {
    const UPPER_BOUND: f64 = 9_223_372_036_854_775_808.0;
    if !value.is_finite() || value < -UPPER_BOUND || value >= UPPER_BOUND {
        return None;
    }
    Some(value as i64)
}

fn format_list<T: ToString>(values: &[T]) -> String {
    values
        .iter()
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn parse_float_list(text: &str) -> Option<Vec<f32>> {
    if text.trim().is_empty() {
        return Some(Vec::new());
    }
    text.split(',')
        .map(|value| {
            value
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|value| value.is_finite())
        })
        .collect()
}

fn parse_u16_list(text: &str) -> Option<Vec<u16>> {
    if text.trim().is_empty() {
        return Some(Vec::new());
    }
    text.split(',')
        .map(|value| value.trim().parse::<u16>().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_validation_rejects_non_finite_and_negative_spatial_values() {
        assert!(validate_number(FIELD_POSITION_X, f32::NAN).is_err());
        assert!(validate_number(FIELD_POSITION_X, f32::INFINITY).is_err());
        assert!(validate_number(FIELD_INNER_RADIUS, -1.0).is_err());
        assert!(validate_number(FIELD_OUTER_RADIUS, -1.0).is_err());
        assert!(validate_number(FIELD_FADE_DISTANCE, -1.0).is_err());
        assert!(validate_number(FIELD_POSITION_X, -1.0).is_ok());
        assert!(validate_number(FIELD_INNER_RADIUS, 0.0).is_ok());
    }

    #[test]
    fn integer_conversion_rejects_non_finite_and_out_of_range_values() {
        assert_eq!(finite_i64(42.0), Some(42));
        assert!(finite_i64(f64::NAN).is_none());
        assert!(finite_i64(f64::INFINITY).is_none());
        assert!(finite_i64(9_223_372_036_854_775_808.0).is_none());
    }

    #[test]
    fn float_lists_require_finite_numbers() {
        assert_eq!(
            parse_float_list("1, -2.5, 3").unwrap(),
            vec![1.0, -2.5, 3.0]
        );
        assert!(parse_float_list("1, NaN, 3").is_none());
        assert!(parse_float_list("1, inf, 3").is_none());
        assert!(parse_float_list("1, -inf, 3").is_none());
    }
}
