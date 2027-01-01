// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: 2025 sevonj
/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */

/// Godot render layers used by the editor and its scene instances.
///
/// Layer numbers are Godot's 1-based numbers; masks use the corresponding
/// zero-based bit. Keeping both representations here avoids scattering casts
/// through editor and scene code.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderLayer {
    Common = 1,
    Gizmos = 2,
    Collisions = 3,
    BBox = 4,
    Unknown = 5,
    Markers = 6,
    Lights = 7,
    LightShapes = 8,
    SelectedBBox = 9,
    WaveKiller = 10,
}

impl RenderLayer {
    pub const DEFAULT_MASK: u32 = Self::Common.mask()
        | Self::Gizmos.mask()
        | Self::Collisions.mask()
        // | Self::BBox.mask()
        // | Self::Unknown.mask()
        | Self::Markers.mask()
        | Self::Lights.mask()
        | Self::LightShapes.mask()
        | Self::SelectedBBox.mask();

    /// Render layers whose objects can be picked in the viewport.
    pub const OBJECT_MASK: u32 =
        Self::Common.mask() | Self::Unknown.mask() | Self::WaveKiller.mask();

    pub const ALL: [Self; 10] = [
        Self::Common,
        Self::Gizmos,
        Self::Collisions,
        Self::BBox,
        Self::Unknown,
        Self::Markers,
        Self::Lights,
        Self::LightShapes,
        Self::SelectedBBox,
        Self::WaveKiller,
    ];

    /// Returns the 1-based Godot layer number.
    pub const fn layer_number(self) -> u32 {
        self as u32
    }

    /// Returns the bit mask for this render layer.
    pub const fn mask(self) -> u32 {
        1 << (self.layer_number() - 1)
    }

    pub const fn from_layer_number(number: u32) -> Option<Self> {
        match number {
            1 => Some(Self::Common),
            2 => Some(Self::Gizmos),
            3 => Some(Self::Collisions),
            4 => Some(Self::BBox),
            5 => Some(Self::Unknown),
            6 => Some(Self::Markers),
            7 => Some(Self::Lights),
            8 => Some(Self::LightShapes),
            9 => Some(Self::SelectedBBox),
            10 => Some(Self::WaveKiller),
            _ => None,
        }
    }

    pub const fn mask_for_layer_number(number: u32) -> Option<u32> {
        match Self::from_layer_number(number) {
            Some(layer) => Some(layer.mask()),
            None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RenderLayer;

    #[test]
    fn layer_numbers_and_masks_round_trip() {
        for layer in RenderLayer::ALL {
            let number = layer.layer_number();
            assert_eq!(RenderLayer::from_layer_number(number), Some(layer));
            assert_eq!(
                RenderLayer::mask_for_layer_number(number),
                Some(layer.mask())
            );
            assert_eq!(layer.mask(), 1 << (number - 1));
        }
        assert_eq!(RenderLayer::DEFAULT_MASK, 0x1e7);
        assert_eq!(RenderLayer::OBJECT_MASK, 0x211);
        assert_eq!(
            RenderLayer::DEFAULT_MASK & RenderLayer::WaveKiller.mask(),
            0
        );
        assert_eq!(RenderLayer::from_layer_number(0), None);
        assert_eq!(RenderLayer::from_layer_number(11), None);
        assert_eq!(RenderLayer::from_layer_number(32), None);
        assert_eq!(RenderLayer::mask_for_layer_number(0), None);
        assert_eq!(RenderLayer::mask_for_layer_number(32), None);
    }
}
