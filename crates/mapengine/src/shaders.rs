//! Texts of the shaders. `common.wgsl` holds what all of them share; every
//! effect is a module of its own, see [`with_common`].

use crate::style::ROWS;

const COMMON: &str = include_str!("shaders/common.wgsl");

const MAP: &str = concat!(
    include_str!("shaders/back.wgsl"),
    "\n",
    include_str!("shaders/area.wgsl"),
    "\n",
    include_str!("shaders/line.wgsl"),
    "\n",
    include_str!("shaders/stroke.wgsl"),
    "\n",
    include_str!("shaders/solid.wgsl"),
    "\n",
    include_str!("shaders/relief.wgsl"),
    "\n",
    include_str!("shaders/draped.wgsl"),
    "\n",
    include_str!("shaders/picture.wgsl"),
    "\n",
    include_str!("shaders/quad.wgsl"),
);

/// Shadows need the buildings and the raised ground of the map.
pub const SHADOW: &str = concat!(
    include_str!("shaders/solid.wgsl"),
    "\n",
    include_str!("shaders/relief.wgsl"),
    "\n",
    include_str!("shaders/shadow.wgsl"),
);

/// Light of the Sun on a body without air.
pub const SUNLIGHT: &str = concat!(
    include_str!("shaders/relief.wgsl"),
    "\n",
    include_str!("shaders/sunlight.wgsl"),
);

/// The shader of the map itself.
pub fn source() -> String {
    with_common(MAP)
}

/// `text` after everything of `common.wgsl`: the uniforms of the frame, the
/// projection, the haze.
pub fn with_common(text: &str) -> String {
    let common = COMMON.replace("ROW_COUNT", &format!("{ROWS}u"));
    format!("{common}\n{text}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::ATLAS;

    #[test]
    fn shader_constants_match() {
        assert_eq!(COMMON.matches("ROW_COUNT").count(), 1);
        let s = source();
        assert!(!s.contains("ROW_COUNT"));
        assert!(s.contains(&format!("ATLAS = vec2f({}.0, {}.0)", ATLAS[0], ATLAS[1])));
        assert!(s.contains(&format!("const FAR: f32 = {:.1};", crate::camera::FAR)));
    }

    #[test]
    fn the_shader_is_valid() {
        for source in [source(), with_common(SHADOW), with_common(SUNLIGHT)] {
            if let Err(e) = wgpu::naga::front::wgsl::parse_str(&source) {
                panic!("{}", e.emit_to_string(&source));
            }
        }
    }
}
