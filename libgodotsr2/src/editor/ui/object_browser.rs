use godot::classes::control::SizeFlags;
use godot::prelude::*;

use godot::classes::{ButtonGroup, IVBoxContainer, VBoxContainer};

use crate::editor::ui::UiListButton;
use crate::sr2_godot::Chunk;

#[derive(Debug, GodotClass)]
#[class(no_init, base=VBoxContainer)]
pub struct ObjectBrowser {
    chunk: Gd<Chunk>,
    button_group: Gd<ButtonGroup>,
    selected: Option<usize>,

    base: Base<VBoxContainer>,
}

#[godot_api]
impl IVBoxContainer for ObjectBrowser {
    fn ready(&mut self) {
        self.base_mut().set_h_size_flags(SizeFlags::EXPAND_FILL);
        self.refresh();
    }
}

#[godot_api]
impl ObjectBrowser {
    #[signal]
    fn selected(idx: u32);
}

impl ObjectBrowser {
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
        let selected = self.selected;
        let children = self.base().get_children();
        for mut child in children.iter_shared() {
            self.base_mut().remove_child(&child);
            child.queue_free();
        }

        let names: Vec<String> = self
            .chunk
            .bind()
            .objects()
            .iter()
            .map(|object| object.bind().name().to_string())
            .collect();

        let button_group = self.button_group.clone();
        for (index, name) in names.iter().enumerate() {
            let node_name = format!("object_{index}");
            let label = if name.is_empty() {
                format!("Object {index}")
            } else {
                name.clone()
            };
            let mut button = UiListButton::new(&node_name);
            button.set_text(label.as_str());
            button.set_toggle_mode(true);
            button.set_button_group(&button_group);
            button.set_pressed_no_signal(selected == Some(index));
            button.connect(
                "pressed",
                &Callable::from_object_method(&self.to_gd(), "emit_signal")
                    .bind(&[Variant::from("selected"), Variant::from(index as u32)]),
            );
            self.base_mut().add_child(&button);
        }
    }
}
