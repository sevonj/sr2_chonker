/// Shared selectability rule for scene objects and lights.
/// `node_visible` comes from `is_visible_in_tree`; `layer_mask` is the visual
/// node's render layer and `camera_mask` is the camera's cull mask.
pub const fn selectable_visibility(node_visible: bool, layer_mask: u32, camera_mask: u32) -> bool {
    node_visible && layer_mask & camera_mask != 0
}

#[cfg(test)]
mod tests {
    use super::selectable_visibility;

    #[test]
    fn visibility_requires_node_and_render_layer() {
        assert!(selectable_visibility(true, 0b01, 0b01));
        assert!(!selectable_visibility(false, 0b01, 0b01));
        assert!(!selectable_visibility(true, 0b01, 0b10));
        assert!(!selectable_visibility(true, 0, 0b01));
        assert!(!selectable_visibility(true, 0b01, 0));
    }
}
