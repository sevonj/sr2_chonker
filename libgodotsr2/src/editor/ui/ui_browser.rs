// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: 2025 sevonj
/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */

use godot::prelude::*;

use godot::classes::{
    control::SizeFlags, Control, IPanelContainer, PanelContainer, ScrollContainer, StyleBox,
    TabContainer,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserTab {
    Materials,
    Objects,
    Lights,
}

impl BrowserTab {
    const fn index(self) -> usize {
        match self {
            Self::Objects => 0,
            Self::Lights => 1,
            Self::Materials => 2,
        }
    }
}

/// The left sidebar
#[derive(Debug, GodotClass)]
#[class(base=PanelContainer)]
pub struct UiBrowser {
    ui_tabs: Gd<TabContainer>,
    ui_pages: [Gd<ScrollContainer>; 3],

    base: Base<PanelContainer>,
}

#[godot_api]
impl IPanelContainer for UiBrowser {
    fn init(base: Base<Self::Base>) -> Self {
        Self {
            ui_tabs: TabContainer::new_alloc(),
            ui_pages: [
                ScrollContainer::new_alloc(),
                ScrollContainer::new_alloc(),
                ScrollContainer::new_alloc(),
            ],

            base,
        }
    }

    fn ready(&mut self) {
        self.setup_ui();
    }
}

impl UiBrowser {
    fn setup_ui(&mut self) {
        let mut ui_tabs = self.ui_tabs.clone();
        ui_tabs.set_name("ui_tabs");
        ui_tabs.set_h_size_flags(SizeFlags::EXPAND_FILL);
        ui_tabs.set_v_size_flags(SizeFlags::EXPAND_FILL);

        for (index, title) in ["Objects", "Lights", "Materials"].into_iter().enumerate() {
            let mut page = self.ui_pages[index].clone();
            page.set_name(title);
            ui_tabs.add_child(&page);
            ui_tabs.set_tab_title(index as i32, title);
        }

        let stylebox: Gd<StyleBox> = load("res://assets/ui/theme/stylebox_browser.tres");

        self.base_mut().add_child(&ui_tabs);
        self.base_mut()
            .set_custom_minimum_size(Vector2::ONE * 256.0);
        self.base_mut()
            .add_theme_stylebox_override("panel", &stylebox);
    }

    pub fn set_browser<T: Inherits<Control>>(&mut self, tab: BrowserTab, content: Gd<T>) {
        let content: Gd<Control> = content.upcast();
        let mut page = self.ui_pages[tab.index()].clone();
        Self::clear_page(&mut page);
        page.add_child(&content);
    }

    pub fn show_tab(&mut self, tab: BrowserTab) {
        let mut tabs = self.ui_tabs.clone();
        tabs.set_current_tab(tab.index() as i32);
    }

    pub fn clear_browser(&mut self) {
        for page in &mut self.ui_pages {
            Self::clear_page(page);
        }
    }

    fn clear_page(page: &mut Gd<ScrollContainer>) {
        let children = page.get_children();
        for mut child in children.iter_shared() {
            page.remove_child(&child);
            child.queue_free();
        }
    }
}
