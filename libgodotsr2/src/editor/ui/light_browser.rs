use godot::classes::control::SizeFlags;
use godot::prelude::*;

use godot::classes::{ButtonGroup, IVBoxContainer, VBoxContainer};

use crate::editor::ui::UiListButton;
use crate::sr2_godot::{Chunk, LightId};

#[derive(Debug, GodotClass)]
#[class(no_init, base=VBoxContainer)]
pub struct LightBrowser {
    chunk: Gd<Chunk>,
    button_group: Gd<ButtonGroup>,
    selected: Option<LightId>,

    base: Base<VBoxContainer>,
}

#[godot_api]
impl IVBoxContainer for LightBrowser {
    fn ready(&mut self) {
        self.base_mut().set_h_size_flags(SizeFlags::EXPAND_FILL);
        let mut chunk = self.chunk.clone();
        chunk.connect(
            "lights_changed",
            &Callable::from_object_method(&self.to_gd(), "on_lights_changed"),
        );
        self.refresh();
    }
}

#[godot_api]
impl LightBrowser {
    #[signal]
    fn selected(id: i64);

    #[func]
    fn on_lights_changed(&mut self) {
        self.refresh();
    }
}

impl LightBrowser {
    pub fn new(chunk: Gd<Chunk>) -> Gd<Self> {
        Gd::from_init_fn(|base| Self {
            chunk,
            button_group: ButtonGroup::new_gd(),
            selected: None,
            base,
        })
    }

    pub fn select(&mut self, id: LightId) {
        self.set_selection(Some(id));
    }

    pub fn clear_selection(&mut self) {
        self.set_selection(None);
    }

    fn set_selection(&mut self, selected: Option<LightId>) {
        self.selected = selected;
        let ids: Vec<LightId> = self
            .chunk
            .bind()
            .light_entries()
            .iter()
            .map(|entry| entry.id())
            .collect();
        let children = self.base().get_children();
        for (child_index, child) in children.iter_shared().enumerate() {
            let Ok(mut button) = child.try_cast::<UiListButton>() else {
                continue;
            };
            let id = ids.get(child_index).copied();
            button.set_pressed_no_signal(selected == id);
        }
    }

    pub fn refresh(&mut self) {
        let entries = self.chunk.bind().light_entries().to_vec();
        if self
            .selected
            .is_some_and(|selected| !entries.iter().any(|entry| entry.id() == selected))
        {
            self.selected = None;
        }
        let selected = self.selected;
        let children = self.base().get_children();
        for mut child in children.iter_shared() {
            self.base_mut().remove_child(&child);
            child.queue_free();
        }

        let lights: Vec<(LightId, String, bool)> = entries
            .iter()
            .map(|entry| {
                let data = entry.data();
                (
                    entry.id(),
                    data.name.clone(),
                    data.data.parent_object_idx >= 0,
                )
            })
            .collect();

        let button_group = self.button_group.clone();
        for (index, (id, name, parented)) in lights.iter().enumerate() {
            let mut label = if name.is_empty() {
                format!("Light {index}")
            } else {
                name.clone()
            };
            if *parented {
                label.push_str(" [parented]");
            }
            let button_name = format!("light_{index}");
            let mut button = UiListButton::new(button_name.as_str());
            button.set_text(label.as_str());
            button.set_toggle_mode(true);
            button.set_button_group(&button_group);
            button.set_pressed_no_signal(selected == Some(*id));
            button.connect(
                "pressed",
                &Callable::from_object_method(&self.to_gd(), "emit_signal")
                    .bind(&[Variant::from("selected"), Variant::from(*id as i64)]),
            );
            self.base_mut().add_child(&button);
        }
    }
}
