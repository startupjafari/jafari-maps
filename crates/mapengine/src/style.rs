//! The Jafari map style as data: one table per kind of drawing, a row per
//! class, a column per theme. Everything the renderer needs for a zoom is
//! evaluated here into [`Row`]s, so a theme switch touches no geometry.

use crate::icons::Icon;
use geocore::schema::{CLASSES, Class, Layer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Dark = 0,
    Light = 1,
}

/// `[dark, light]`, `0xRRGGBB`.
type Ink = [u32; 2];
/// (zoom, CSS pixels). Between stops the value grows geometrically.
type Stops = &'static [(f32, f32)];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Poi = 0,
    Buildings = 1,
    Labels = 2,
    Transit = 3,
    Landcover = 4,
}

/// Which groups are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Visible(pub [bool; 5]);

impl Visible {
    pub fn has(&self, g: Group) -> bool {
        self.0[g as usize]
    }
}

/// Everything about the picture that an application may choose.
#[derive(Clone, Debug)]
pub struct Look {
    pub theme: Theme,
    pub visible: Visible,
    /// Of the groups, 0..=1.
    pub opacity: [f32; 5],
    /// Colours of the application, one set per theme.
    pub palettes: [Palette; 2],
    /// Opacity of single classes other than 1; there are few of them.
    pub classes: Vec<(Class, f32)>,
    /// Borders that the data calls disputed are dashed instead of solid.
    pub disputed_dashed: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            visible: Visible([true; 5]),
            opacity: [1.0; 5],
            palettes: Default::default(),
            classes: Vec::new(),
            disputed_dashed: false,
        }
    }
}

impl Look {
    pub fn has(&self, g: Group) -> bool {
        self.visible.has(g) && self.opacity[g as usize] > 0.0
    }

    pub fn alpha(&self, g: Group) -> f32 {
        self.opacity[g as usize]
    }

    pub fn class_alpha(&self, class: Class) -> f32 {
        let own = self.classes.iter().find(|c| c.0 == class);
        own.map_or(1.0, |c| c.1)
    }

    /// 1 forgets the class.
    pub fn set_class_alpha(&mut self, class: Class, alpha: f32) {
        self.classes.retain(|c| c.0 != class);
        if alpha < 1.0 {
            self.classes.push((class, alpha.max(0.0)));
        }
    }

    fn find(&self, name: Name, part: Part) -> Option<u32> {
        let all = &self.palettes[self.theme as usize].0;
        // A palette is short, and most maps have none.
        all.iter().find(|e| e.0 == name && e.1 == part).map(|e| e.2)
    }

    fn class(&self, class: Class, part: Part, i: Ink) -> u32 {
        self.find(Name::Class(class), part)
            .unwrap_or(i[self.theme as usize])
    }

    /// A colour of [`SCENE`].
    pub fn scene(&self, what: Surface, i: Ink) -> [f32; 4] {
        let own = self.find(Name::Surface(what), Part::Color);
        let own = own.or_else(|| match what {
            Surface::Land => self.find(Name::Class(Class::LAND), Part::Color),
            // Walls follow buildings, a little darker.
            Surface::BuildingWall => self
                .find(Name::Class(Class::BUILDING), Part::Color)
                .map(|c| mix_hex(c, 0, [0.3, 0.1][self.theme as usize])),
            _ => None,
        });
        rgba(own.unwrap_or(i[self.theme as usize]), 1.0)
    }

    pub fn label(&self, style: &LabelStyle) -> [f32; 4] {
        rgba(self.class(style.class, Part::Label, style.ink), 1.0)
    }
}

/// What a colour of a palette belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Name {
    Class(Class),
    Surface(Surface),
}

/// Colours of [`SCENE`] that a palette may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    /// The same as the class `land`.
    Land,
    Sky,
    Space,
    Halo,
    BuildingWall,
    Contour,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Area, line, or the mark of a place that is only a label.
    Color = 0,
    /// Edge of a road or of a building.
    Outline = 1,
    /// Text and icon.
    Label = 2,
}

/// Colours that replace those of the style.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Palette(Vec<(Name, Part, u32)>);

impl Palette {
    /// `name` is a class of the schema or one of `sky`, `space`, `halo`,
    /// `building_wall`, `contour`. False when the map draws nothing such.
    pub fn set(&mut self, name: &str, part: Part, rgb: u32) -> bool {
        let surface = match name {
            "sky" => Some(Surface::Sky),
            "space" => Some(Surface::Space),
            "halo" => Some(Surface::Halo),
            "building_wall" => Some(Surface::BuildingWall),
            "contour" => Some(Surface::Contour),
            _ => None,
        };
        let (name, part) = if let Some(s) = surface {
            if part != Part::Color {
                return false;
            }
            (Name::Surface(s), part)
        } else {
            let Some(class) = Class::by_name(name) else {
                return false;
            };
            let [color, outline, label] = parts(class);
            // For a class that is only a label its one colour is meant.
            let part = if part == Part::Color && !color {
                Part::Label
            } else {
                part
            };
            if ![color, outline, label][part as usize] {
                return false;
            }
            (Name::Class(class), part)
        };
        self.0.retain(|e| (e.0, e.1) != (name, part));
        self.0.push((name, part, rgb & 0xff_ffff));
        true
    }
}

/// Which colours a class has, by [`Part`].
pub fn parts(class: Class) -> [bool; 3] {
    let line = LINES.iter().find(|l| l.class == class);
    [
        line.is_some() || FILLS.iter().any(|f| f.class == class),
        line.is_some_and(|l| l.casing_zoom != NONE)
            || class == Class::BUILDING
            || class == Class::BUILDING_PART,
        LABELS.iter().any(|l| l.class == class),
    ]
}

fn mix_hex(a: u32, b: u32, t: f32) -> u32 {
    [16, 8, 0].iter().fold(0, |out, s| {
        let v = |c: u32| ((c >> s) & 255) as f32;
        out << 8 | (v(a) + (v(b) - v(a)) * t).round() as u32
    })
}

// ---------------------------------------------------------------- surfaces --

pub struct Scene {
    pub land: Ink,
    /// The ground of other bodies, and slopes there: dust without a colour.
    pub dust: Ink,
    pub dust_shade: Ink,
    pub dust_gleam: Ink,
    pub sky: Ink,
    pub space: Ink,
    pub glow: Ink,
    pub graticule: Ink,
    pub halo: Ink,
    pub building_wall: Ink,
    /// Slopes away from the light and towards it, and how strong they are.
    pub shade: Ink,
    pub gleam: Ink,
    pub shade_alpha: [f32; 2],
    pub gleam_alpha: [f32; 2],
    pub contour: Ink,
    pub contour_major: Ink,
}

pub const SCENE: Scene = Scene {
    land: [0x0f1622, 0xf3f5f9],
    dust: [0x7a7876, 0xc6c4c1],
    dust_shade: [0x050505, 0x3c3b3a],
    dust_gleam: [0xd8d7d5, 0xffffff],
    sky: [0x1a2740, 0xdfe9f7],
    space: [0x080b12, 0xdde6f3],
    glow: [0x6ca8ff, 0x6f9fe6],
    graticule: [0x1b2738, 0xdfe5ee],
    halo: [0x0b111b, 0xffffff],
    building_wall: [0x18233a, 0xd3dae6],
    shade: [0x03060c, 0x4d5f7d],
    gleam: [0x8fb0dc, 0xffffff],
    shade_alpha: [0.62, 0.5],
    gleam_alpha: [0.38, 0.75],
    contour: [0x2b3850, 0xcfc6b6],
    contour_major: [0x41526f, 0xb5a78f],
};

struct FillStyle {
    class: Class,
    ink: Ink,
}

const fn fill(class: Class, dark: u32, light: u32) -> FillStyle {
    FillStyle {
        class,
        ink: [dark, light],
    }
}

const FILLS: &[FillStyle] = &[
    fill(Class::LAND, 0x0f1622, 0xf3f5f9),
    fill(Class::FOREST, 0x11231f, 0xd3e6d6),
    fill(Class::GRASS, 0x12211f, 0xe0eedd),
    fill(Class::SCRUB, 0x131f20, 0xe4eddc),
    fill(Class::FARMLAND, 0x131b23, 0xf0f1e6),
    fill(Class::WETLAND, 0x10242b, 0xd6e8e4),
    fill(Class::SAND, 0x1a1c24, 0xf4eedd),
    fill(Class::ROCK, 0x161d2a, 0xe6e9ee),
    fill(Class::GLACIER, 0x24364d, 0xe9f4fd),
    fill(Class::PARK, 0x122a24, 0xc8e4cd),
    fill(Class::NATURE_RESERVE, 0x10201f, 0xe2efe0),
    fill(Class::GARDEN, 0x142a25, 0xcfe7d1),
    fill(Class::PITCH, 0x17322c, 0xbcdfc6),
    fill(Class::CEMETERY, 0x15231f, 0xd9e6d8),
    fill(Class::RESIDENTIAL, 0x131b2a, 0xebeef4),
    fill(Class::COMMERCIAL, 0x161e31, 0xecebf6),
    fill(Class::INDUSTRIAL, 0x171c28, 0xe6e8ee),
    fill(Class::MILITARY, 0x1f1c27, 0xefe5e6),
    fill(Class::EDUCATION, 0x191f34, 0xeae7f6),
    fill(Class::HOSPITAL_AREA, 0x221c2b, 0xf7e6e9),
    fill(Class::PARKING_AREA, 0x172032, 0xe3e8f1),
    fill(Class::PEDESTRIAN_AREA, 0x1a2436, 0xf9fafc),
    fill(Class::OCEAN, 0x0e2543, 0xb3d1f1),
    fill(Class::LAKE, 0x102a4c, 0xb3d1f1),
    fill(Class::RIVER_AREA, 0x102a4c, 0xb3d1f1),
    fill(Class::RESERVOIR, 0x102a4c, 0xb3d1f1),
    fill(Class::POOL, 0x17406b, 0x9cc8f2),
    fill(Class::BUILDING, 0x24344f, 0xdfe4ed),
    fill(Class::BUILDING_PART, 0x24344f, 0xdfe4ed),
    fill(Class::APRON, 0x182234, 0xe1e6ef),
    fill(Class::AERODROME, 0x141d2d, 0xe8ecf3),
];

// ------------------------------------------------------------------- lines --

struct LineStyle {
    class: Class,
    /// Larger is drawn above.
    rank: u8,
    width: Stops,
    ink: Ink,
    /// Edge on each side, fading in between the two zooms.
    casing: Ink,
    casing_zoom: (f32, f32),
    /// Dash and gap in line widths; zeros mean a solid line.
    dash: [f32; 2],
    /// The casing is a solid line and the fill a dashed one on top (rails).
    rail: bool,
}

const NONE: (f32, f32) = (90.0, 91.0);

const fn line(class: Class, rank: u8, width: Stops, ink: Ink) -> LineStyle {
    LineStyle {
        class,
        rank,
        width,
        ink,
        casing: [0, 0],
        casing_zoom: NONE,
        dash: [0.0, 0.0],
        rail: false,
    }
}

const fn road(class: Class, rank: u8, width: Stops, ink: Ink, casing: Ink, from: f32) -> LineStyle {
    LineStyle {
        class,
        rank,
        width,
        ink,
        casing,
        casing_zoom: (from, from + 2.0),
        dash: [0.0, 0.0],
        rail: false,
    }
}

const fn dashed(class: Class, rank: u8, width: Stops, ink: Ink, dash: [f32; 2]) -> LineStyle {
    LineStyle {
        class,
        rank,
        width,
        ink,
        casing: [0, 0],
        casing_zoom: NONE,
        dash,
        rail: false,
    }
}

const fn rail(class: Class, rank: u8, width: Stops, ink: Ink, under: Ink) -> LineStyle {
    LineStyle {
        class,
        rank,
        width,
        ink,
        casing: under,
        casing_zoom: (12.5, 13.5),
        dash: [4.0, 4.0],
        rail: true,
    }
}

const W_MOTORWAY: Stops = &[
    (4.0, 0.6),
    (6.0, 1.1),
    (9.0, 2.0),
    (12.0, 3.6),
    (14.0, 6.5),
    (16.0, 14.0),
    (18.0, 38.0),
    (20.0, 150.0),
];
const W_TRUNK: Stops = &[
    (5.0, 0.5),
    (7.0, 1.0),
    (9.0, 1.7),
    (12.0, 3.2),
    (14.0, 6.0),
    (16.0, 13.0),
    (18.0, 36.0),
    (20.0, 140.0),
];
const W_PRIMARY: Stops = &[
    (7.0, 0.5),
    (9.0, 1.2),
    (12.0, 2.6),
    (14.0, 5.2),
    (16.0, 12.0),
    (18.0, 34.0),
    (20.0, 130.0),
];
const W_SECONDARY: Stops = &[
    (8.0, 0.4),
    (10.0, 1.0),
    (12.0, 1.9),
    (14.0, 4.4),
    (16.0, 10.5),
    (18.0, 31.0),
    (20.0, 120.0),
];
const W_TERTIARY: Stops = &[
    (10.0, 0.4),
    (12.0, 1.2),
    (14.0, 3.5),
    (16.0, 9.0),
    (18.0, 28.0),
    (20.0, 110.0),
];
const W_STREET: Stops = &[
    (11.5, 0.2),
    (13.0, 0.9),
    (14.0, 1.9),
    (15.0, 4.0),
    (16.0, 7.0),
    (18.0, 24.0),
    (20.0, 96.0),
];
const W_SERVICE: Stops = &[
    (13.0, 0.3),
    (14.0, 0.7),
    (15.0, 1.7),
    (16.0, 3.4),
    (18.0, 12.0),
    (20.0, 48.0),
];
const W_LINK: Stops = &[
    (9.0, 0.3),
    (12.0, 1.4),
    (14.0, 3.6),
    (16.0, 8.5),
    (18.0, 24.0),
    (20.0, 96.0),
];
const W_PATH: Stops = &[
    (13.0, 0.4),
    (15.0, 0.9),
    (16.0, 1.3),
    (18.0, 3.0),
    (20.0, 9.0),
];
const W_RAIL: Stops = &[
    (7.0, 0.4),
    (10.0, 0.8),
    (13.0, 1.4),
    (16.0, 2.6),
    (18.0, 4.0),
    (20.0, 8.0),
];

const EDGE: Ink = [0x0a0f18, 0xc6d0df];
const STREET: Ink = [0x26344c, 0xffffff];
const MINOR: Ink = [0x202c41, 0xfbfcfe];

const LINES: &[LineStyle] = &[
    road(
        Class::MOTORWAY,
        90,
        W_MOTORWAY,
        [0x6f9fe8, 0x7ba6e6],
        [0x12203a, 0x4f7fc6],
        8.0,
    ),
    road(
        Class::TRUNK,
        80,
        W_TRUNK,
        [0x5681c2, 0x98bbee],
        [0x101c33, 0x6b98d8],
        9.0,
    ),
    road(
        Class::PRIMARY,
        70,
        W_PRIMARY,
        [0x446899, 0xbdd3f4],
        [0x0e1829, 0x8badde],
        10.0,
    ),
    road(
        Class::SECONDARY,
        60,
        W_SECONDARY,
        [0x385377, 0xdce8fa],
        [0x0c1422, 0xa5bddf],
        11.0,
    ),
    road(
        Class::TERTIARY,
        50,
        W_TERTIARY,
        [0x304461, 0xffffff],
        [0x0b121d, 0xb4c3d9],
        12.0,
    ),
    road(Class::UNCLASSIFIED, 40, W_STREET, STREET, EDGE, 13.0),
    road(Class::RESIDENTIAL_ROAD, 39, W_STREET, STREET, EDGE, 13.0),
    road(Class::LIVING_STREET, 38, W_STREET, MINOR, EDGE, 13.0),
    road(
        Class::PEDESTRIAN,
        37,
        W_STREET,
        [0x223149, 0xf6f3fb],
        EDGE,
        14.0,
    ),
    road(Class::SERVICE, 30, W_SERVICE, MINOR, EDGE, 15.0),
    dashed(Class::TRACK, 20, W_PATH, [0x34435a, 0xb7ab93], [5.0, 2.5]),
    dashed(Class::FOOTWAY, 12, W_PATH, [0x3a4a64, 0xb3a9c4], [3.0, 2.2]),
    dashed(Class::PATH, 11, W_PATH, [0x33425a, 0xbcb09a], [3.0, 2.2]),
    dashed(
        Class::CYCLEWAY,
        13,
        W_PATH,
        [0x2f5a68, 0x8cc0b4],
        [5.0, 2.0],
    ),
    dashed(
        Class::STEPS,
        14,
        &[(14.0, 0.8), (16.0, 2.4), (18.0, 6.0), (20.0, 20.0)],
        [0x3f506c, 0xa79dbb],
        [0.45, 0.4],
    ),
    road(
        Class::MOTORWAY_LINK,
        65,
        W_LINK,
        [0x6593da, 0x8db2ea],
        [0x12203a, 0x5a88cc],
        11.0,
    ),
    road(
        Class::TRUNK_LINK,
        64,
        W_LINK,
        [0x4f77b4, 0xa6c4f0],
        [0x101c33, 0x7ba3dc],
        11.0,
    ),
    road(
        Class::PRIMARY_LINK,
        63,
        W_LINK,
        [0x3f608d, 0xc7daf6],
        [0x0e1829, 0x97b5e0],
        12.0,
    ),
    road(
        Class::SECONDARY_LINK,
        55,
        W_LINK,
        [0x354e70, 0xe1ebfa],
        [0x0c1422, 0xabc1e0],
        12.0,
    ),
    road(
        Class::TERTIARY_LINK,
        45,
        W_LINK,
        [0x2e415d, 0xffffff],
        [0x0b121d, 0xb9c7db],
        13.0,
    ),
    dashed(
        Class::ROAD_CONSTRUCTION,
        25,
        W_SERVICE,
        [0x5b4d3a, 0xe0c79c],
        [2.5, 1.6],
    ),
    dashed(
        Class::FERRY,
        5,
        &[(8.0, 0.8), (14.0, 1.4), (18.0, 2.0)],
        [0x3f6ba6, 0x6c9bd6],
        [6.0, 4.0],
    ),
    rail(
        Class::RAILWAY,
        35,
        W_RAIL,
        [0x1a2334, 0xf3f5f9],
        [0x4e5d77, 0x98a3b5],
    ),
    rail(
        Class::RAILWAY_YARD,
        31,
        &[(13.0, 0.4), (16.0, 1.4), (18.0, 2.4), (20.0, 5.0)],
        [0x1a2334, 0xf3f5f9],
        [0x3a475d, 0xb5bdca],
    ),
    rail(
        Class::LIGHT_RAIL,
        34,
        W_RAIL,
        [0x1a2334, 0xf3f5f9],
        [0x56688a, 0x8a9bb8],
    ),
    dashed(
        Class::SUBWAY,
        33,
        &[(12.0, 0.9), (14.0, 1.6), (18.0, 3.0)],
        [0x7b6bd0, 0x8d7bdc],
        [4.0, 2.0],
    ),
    line(
        Class::TRAM,
        33,
        &[(13.0, 0.5), (16.0, 1.3), (18.0, 2.2)],
        [0x56688a, 0x9aa6ba],
    ),
    dashed(
        Class::AERIALWAY,
        95,
        &[(13.0, 0.8), (18.0, 2.0)],
        [0x6b7c98, 0x8592a8],
        [8.0, 2.0],
    ),
    line(
        Class::RIVER,
        20,
        &[
            (6.0, 0.4),
            (9.0, 1.1),
            (12.0, 2.0),
            (15.0, 4.5),
            (18.0, 16.0),
            (20.0, 60.0),
        ],
        [0x14345c, 0xa6c8ee],
    ),
    line(
        Class::CANAL,
        15,
        &[
            (9.0, 0.4),
            (12.0, 1.1),
            (15.0, 2.6),
            (18.0, 9.0),
            (20.0, 32.0),
        ],
        [0x14345c, 0xa6c8ee],
    ),
    line(
        Class::STREAM,
        10,
        &[
            (12.0, 0.4),
            (14.0, 0.9),
            (16.0, 1.6),
            (18.0, 4.0),
            (20.0, 12.0),
        ],
        [0x14345c, 0xa6c8ee],
    ),
    line(
        Class::DITCH,
        5,
        &[(14.0, 0.4), (16.0, 1.0), (18.0, 2.2)],
        [0x14345c, 0xa6c8ee],
    ),
    line(
        Class::DAM,
        25,
        &[(13.0, 0.8), (16.0, 2.5), (18.0, 6.0)],
        [0x33425a, 0xb8c1cf],
    ),
    line(
        Class::RUNWAY,
        10,
        &[
            (10.0, 1.4),
            (12.0, 4.0),
            (14.0, 12.0),
            (16.0, 48.0),
            (18.0, 190.0),
        ],
        [0x2b3b56, 0xcdd6e4],
    ),
    line(
        Class::TAXIWAY,
        5,
        &[(12.0, 0.8), (14.0, 3.2), (16.0, 12.0), (18.0, 46.0)],
        [0x233149, 0xd6dee9],
    ),
    dashed(
        Class::COUNTRY_BORDER,
        30,
        &[(0.0, 0.8), (5.0, 1.4), (10.0, 2.2), (18.0, 4.0)],
        [0x7187ad, 0x7c8fb0],
        [0.0, 0.0],
    ),
    dashed(
        Class::REGION_BORDER,
        20,
        &[(4.0, 0.5), (8.0, 1.0), (14.0, 1.8)],
        [0x41526f, 0xa9b5c9],
        [5.0, 3.0],
    ),
    dashed(
        Class::DISTRICT_BORDER,
        10,
        &[(9.0, 0.5), (14.0, 1.2)],
        [0x2f3d55, 0xc0c9d8],
        [3.0, 3.0],
    ),
    line(
        Class::ROVER_TRACK,
        40,
        &[(9.0, 1.2), (14.0, 2.2), (18.0, 3.5)],
        [0xffb454, 0xb35c00],
    ),
];

/// Dash and gap of disputed borders in widths of the line.
const DISPUTED: [f32; 2] = [4.0, 3.0];

/// Buildings that the application has selected.
pub const SELECTED: Ink = [0x4d8dff, 0x2f6fe0];

const BUILDING_OUTLINE: Ink = [0x33476a, 0xc7cfdc];

/// Styled classes are the first ones of the schema, up to the borders.
const BASE_ROWS: usize = {
    let mut n = 0;
    while CLASSES[n].class.0 < 900 {
        n += 1;
    }
    n
};
/// Tunnels use a second, paler copy of the table.
pub const TUNNEL: u16 = BASE_ROWS as u16;
pub const ROWS: usize = BASE_ROWS * 2 + 3;
/// Rows of contour lines, after all classes of the schema.
pub const CONTOUR: u16 = TUNNEL * 2;
pub const CONTOUR_MAJOR: u16 = CONTOUR + 1;
/// The only line whose number is above those of the names.
const ROVER: u16 = CONTOUR_MAJOR + 1;
/// Labels of contour lines need a class; no object of the map has this one.
pub const CONTOUR_CLASS: Class = Class(u16::MAX);

/// Row of the style table for a class that is drawn as an area or a line.
pub fn row_of(class: Class) -> Option<u16> {
    if class == Class::ROVER_TRACK {
        return Some(ROVER);
    }
    let i = CLASSES.binary_search_by_key(&class, |c| c.class).ok()?;
    (i < BASE_ROWS).then_some(i as u16)
}

pub fn line_rank(class: Class) -> u8 {
    LINES
        .iter()
        .find(|l| l.class == class)
        .map_or(0, |l| l.rank)
}

/// Uniform row; the layout is shared with `common.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Row {
    pub ink: [f32; 4],
    pub casing: [f32; 4],
    /// Width, casing on each side, dash, gap (CSS pixels).
    pub size: [f32; 4],
}

pub fn rgb(hex: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| ((hex >> s) & 255) as f32 / 255.0)
}

fn rgba(hex: u32, a: f32) -> [f32; 4] {
    let [r, g, b] = rgb(hex);
    [r, g, b, a]
}

fn mix(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn ramp(a: f32, b: f32, v: f32) -> f32 {
    ((v - a) / (b - a)).clamp(0.0, 1.0)
}

pub fn at(stops: Stops, zoom: f32) -> f32 {
    let last = stops.len() - 1;
    if zoom <= stops[0].0 {
        return stops[0].1;
    }
    if zoom >= stops[last].0 {
        return stops[last].1;
    }
    let i = stops.partition_point(|s| s.0 <= zoom);
    let ((z0, a), (z1, b)) = (stops[i - 1], stops[i]);
    a * (b / a).powf((zoom - z0) / (z1 - z0))
}

/// Gap of a line without dashes: its pieces must not overlap at the joints.
const TRANSLUCENT: f32 = 1.0;

/// The whole table for one zoom.
pub fn rows(look: &Look, zoom: f32) -> Vec<Row> {
    let mut rows = vec![Row::default(); ROWS];
    let start = |c: Class| f32::from(c.info().map_or(0, |i| i.min_zoom));
    for f in FILLS {
        let Some(i) = row_of(f.class) else { continue };
        let group = match f.class.layer() {
            Some(Layer::Land) if f.class != Class::LAND => Some(Group::Landcover),
            Some(Layer::Building) => Some(Group::Buildings),
            _ => None,
        };
        if group.is_some_and(|g| !look.has(g)) {
            continue;
        }
        let z = start(f.class);
        // Areas dissolve in instead of popping up at their first zoom.
        let fade = if z == 0.0 {
            1.0
        } else {
            ramp(z - 0.2, z + 0.8, zoom)
        };
        rows[usize::from(i)] = Row {
            ink: rgba(
                look.class(f.class, Part::Color, f.ink),
                fade * group.map_or(1.0, |g| look.alpha(g)) * look.class_alpha(f.class),
            ),
            ..Row::default()
        };
    }
    if look.has(Group::Buildings) {
        for c in [Class::BUILDING, Class::BUILDING_PART] {
            let r = &mut rows[usize::from(row_of(c).unwrap_or(0))];
            let edge = look.class(c, Part::Outline, BUILDING_OUTLINE);
            let alpha = look.alpha(Group::Buildings) * look.class_alpha(c);
            r.casing = rgba(edge, ramp(14.5, 15.5, zoom) * alpha);
            r.size = [0.0, 0.45, 0.0, 0.0];
        }
    }
    let land = look.scene(Surface::Land, SCENE.land);
    for l in LINES {
        let Some(i) = row_of(l.class) else { continue };
        let transit = l.class.layer() == Some(Layer::Rail);
        if transit && !look.has(Group::Transit) {
            continue;
        }
        let from = start(l.class);
        if zoom < from - 0.5 {
            continue;
        }
        let ink = look.class(l.class, Part::Color, l.ink);
        let casing = look.class(l.class, Part::Outline, l.casing);
        let width = at(l.width, zoom);
        let edge = ramp(l.casing_zoom.0, l.casing_zoom.1, zoom);
        let mut row = Row {
            ink: rgba(ink, ramp(from - 0.5, from + 0.3, zoom)),
            casing: rgba(casing, edge),
            size: [
                width,
                edge * (0.5 + width * 0.05).min(1.4),
                l.dash[0] * width,
                l.dash[1] * width,
            ],
        };
        if l.rail {
            // Below the first casing zoom a railway is a plain line.
            row.ink = mix(row.casing, row.ink, edge);
            row.ink[3] = ramp(from - 0.5, from + 0.3, zoom);
            row.casing[3] = row.ink[3];
            row.size[1] = 0.8 * edge;
        }
        let own = look.class_alpha(l.class)
            * if transit {
                look.alpha(Group::Transit)
            } else {
                1.0
            };
        if own < 1.0 {
            row.ink[3] *= own;
            row.casing[3] *= own;
            if row.size[2] == 0.0 {
                row.size[3] = TRANSLUCENT;
            }
        }
        rows[usize::from(i)] = row;
        if i >= TUNNEL {
            continue;
        }
        if l.casing_zoom != NONE {
            let mut under = row;
            under.ink = mix(row.ink, land, 0.62);
            under.ink[3] = row.ink[3];
            under.casing = mix(rgba(ink, 1.0), land, 0.35);
            under.casing[3] = row.casing[3];
            rows[usize::from(i + TUNNEL)] = under;
        } else {
            rows[usize::from(i + TUNNEL)] = row;
            if l.class == Class::COUNTRY_BORDER && look.disputed_dashed {
                let r = &mut rows[usize::from(i + TUNNEL)];
                r.size[2] = DISPUTED[0] * width;
                r.size[3] = DISPUTED[1] * width;
            }
        }
    }
    for (i, ink, width) in [
        (CONTOUR, SCENE.contour, 0.9),
        (CONTOUR_MAJOR, SCENE.contour_major, 1.5),
    ] {
        rows[usize::from(i)] = Row {
            ink: look.scene(Surface::Contour, ink),
            size: [width * ramp(8.6, 11.0, zoom).max(0.6), 0.0, 0.0, 0.0],
            ..Row::default()
        };
    }
    rows
}

// ------------------------------------------------------------------ labels --

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Medium = 0,
    SemiBold = 1,
}

#[derive(Clone, Copy, Debug)]
pub struct LabelStyle {
    pub class: Class,
    pub min_zoom: f32,
    pub max_zoom: f32,
    pub size: Stops,
    pub weight: Weight,
    pub ink: Ink,
    /// Smaller is placed first.
    pub order: u16,
    pub upper: bool,
    /// Extra space between letters, em.
    pub tracking: f32,
    pub icon: Option<Icon>,
    pub group: Group,
}

const INK_CITY: Ink = [0xe9f0fb, 0x16233a];
const INK_TOWN: Ink = [0xc3cfe2, 0x2b3a54];
const INK_AREA: Ink = [0x8797b3, 0x5d6c86];
const INK_ROAD: Ink = [0xa9b8d0, 0x43526b];
const INK_WATER: Ink = [0x6fa3e0, 0x3a71b4];
const INK_GREEN: Ink = [0x6fb59a, 0x39795a];

const fn place(
    class: Class,
    min: f32,
    max: f32,
    size: Stops,
    weight: Weight,
    ink: Ink,
    order: u16,
) -> LabelStyle {
    LabelStyle {
        class,
        min_zoom: min,
        max_zoom: max,
        size,
        weight,
        ink,
        order,
        upper: false,
        tracking: 0.0,
        icon: None,
        group: Group::Labels,
    }
}

const fn area(class: Class, min: f32, max: f32, size: Stops, ink: Ink, order: u16) -> LabelStyle {
    LabelStyle {
        class,
        min_zoom: min,
        max_zoom: max,
        size,
        weight: Weight::SemiBold,
        ink,
        order,
        upper: true,
        tracking: 0.09,
        icon: None,
        group: Group::Labels,
    }
}

const FOOD: Ink = [0xe39a57, 0xc2702a];
const SHOP: Ink = [0x6ca8ff, 0x2f6fd0];
const CARE: Ink = [0xf07f86, 0xcf4650];
const STUDY: Ink = [0xa58cf2, 0x6d51c9];
const MONEY: Ink = [0x5fb9c9, 0x1f8296];
const CIVIC: Ink = [0x93a3bf, 0x5b6b87];
const CULTURE: Ink = [0xd48bd0, 0xa3509f];
const NATURE: Ink = [0x5cc09a, 0x2c8a62];
const TRANSIT: Ink = [0x7b93f5, 0x4660d2];
const STAY: Ink = [0xc9a26a, 0x97702f];

const POI_SIZE: Stops = &[(13.0, 11.0), (18.0, 12.5)];

const fn poi(class: Class, min: f32, ink: Ink, icon: Icon, order: u16) -> LabelStyle {
    LabelStyle {
        class,
        min_zoom: min,
        max_zoom: 30.0,
        size: POI_SIZE,
        weight: Weight::Medium,
        ink,
        order,
        upper: false,
        tracking: 0.0,
        icon: Some(icon),
        group: Group::Poi,
    }
}

const fn transit(class: Class, min: f32, icon: Icon, order: u16) -> LabelStyle {
    let mut s = poi(class, min, TRANSIT, icon, order);
    s.group = Group::Transit;
    s
}

const S_ROAD: Stops = &[(11.0, 10.0), (14.0, 11.0), (16.0, 12.0), (18.0, 13.5)];
const S_ROAD_MINOR: Stops = &[(14.0, 10.0), (16.0, 11.0), (18.0, 13.0)];
const S_WATER: Stops = &[(6.0, 10.5), (12.0, 12.0), (18.0, 14.0)];
const S_PARK: Stops = &[(10.0, 10.5), (18.0, 13.0)];

pub const LABELS: &[LabelStyle] = &[
    area(
        Class::COUNTRY,
        1.0,
        6.5,
        &[(1.0, 11.0), (4.0, 15.0), (6.0, 18.0)],
        [0xb9c7e0, 0x3b4b68],
        10,
    ),
    area(
        Class::REGION,
        5.2,
        8.5,
        &[(5.0, 9.5), (8.0, 13.0)],
        [0x6f80a0, 0x7686a2],
        80,
    ),
    area(
        Class::DISTRICT,
        9.0,
        11.5,
        &[(9.0, 9.5), (11.0, 11.0)],
        [0x64748f, 0x8391aa],
        150,
    ),
    place(
        Class::CITY,
        3.5,
        14.0,
        &[(3.0, 11.0), (6.0, 13.0), (10.0, 19.0), (13.0, 23.0)],
        Weight::SemiBold,
        INK_CITY,
        20,
    ),
    place(
        Class::TOWN,
        7.0,
        15.0,
        &[(7.0, 10.5), (10.0, 13.0), (14.0, 18.0)],
        Weight::SemiBold,
        INK_TOWN,
        40,
    ),
    place(
        Class::VILLAGE,
        9.8,
        16.0,
        &[(10.0, 10.5), (13.0, 13.0), (15.0, 15.0)],
        Weight::Medium,
        INK_TOWN,
        60,
    ),
    place(
        Class::HAMLET,
        12.0,
        17.0,
        &[(12.0, 10.0), (15.0, 13.0)],
        Weight::Medium,
        INK_AREA,
        90,
    ),
    area(
        Class::SUBURB,
        11.0,
        15.5,
        &[(11.0, 10.0), (14.0, 12.5)],
        INK_AREA,
        70,
    ),
    area(
        Class::NEIGHBOURHOOD,
        13.4,
        17.0,
        &[(13.0, 9.5), (16.0, 11.5)],
        INK_AREA,
        110,
    ),
    place(
        Class::LOCALITY,
        14.0,
        18.0,
        &[(14.0, 10.5), (17.0, 12.0)],
        Weight::Medium,
        INK_AREA,
        160,
    ),
    poi(Class::PEAK, 10.5, STAY, Icon::Peak, 100),
    poi(Class::MOUNTAIN_PASS, 12.0, STAY, Icon::Pass, 170),
    // Water and green areas.
    place(
        Class::OCEAN,
        2.0,
        12.0,
        S_WATER,
        Weight::Medium,
        INK_WATER,
        30,
    ),
    place(
        Class::LAKE,
        5.0,
        18.0,
        S_WATER,
        Weight::Medium,
        INK_WATER,
        50,
    ),
    place(
        Class::RESERVOIR,
        6.0,
        18.0,
        S_WATER,
        Weight::Medium,
        INK_WATER,
        52,
    ),
    place(
        Class::RIVER,
        8.0,
        19.0,
        S_WATER,
        Weight::Medium,
        INK_WATER,
        95,
    ),
    place(
        Class::CANAL,
        12.0,
        19.0,
        S_WATER,
        Weight::Medium,
        INK_WATER,
        130,
    ),
    place(
        Class::STREAM,
        13.5,
        19.0,
        S_WATER,
        Weight::Medium,
        INK_WATER,
        140,
    ),
    place(
        Class::PARK,
        12.0,
        19.0,
        S_PARK,
        Weight::Medium,
        INK_GREEN,
        105,
    ),
    place(
        Class::NATURE_RESERVE,
        8.0,
        14.0,
        S_PARK,
        Weight::Medium,
        INK_GREEN,
        106,
    ),
    place(
        Class::FOREST,
        11.0,
        17.0,
        S_PARK,
        Weight::Medium,
        INK_GREEN,
        155,
    ),
    place(
        Class::GLACIER,
        11.0,
        17.0,
        S_PARK,
        Weight::Medium,
        INK_WATER,
        156,
    ),
    place(
        Class::CEMETERY,
        14.0,
        19.0,
        S_PARK,
        Weight::Medium,
        INK_AREA,
        180,
    ),
    place(
        Class::MILITARY,
        13.0,
        19.0,
        S_PARK,
        Weight::Medium,
        INK_AREA,
        181,
    ),
    // Roads.
    place(
        Class::MOTORWAY,
        10.0,
        30.0,
        S_ROAD,
        Weight::Medium,
        INK_ROAD,
        65,
    ),
    place(
        Class::TRUNK,
        11.0,
        30.0,
        S_ROAD,
        Weight::Medium,
        INK_ROAD,
        66,
    ),
    place(
        Class::PRIMARY,
        12.0,
        30.0,
        S_ROAD,
        Weight::Medium,
        INK_ROAD,
        67,
    ),
    place(
        Class::SECONDARY,
        12.7,
        30.0,
        S_ROAD,
        Weight::Medium,
        INK_ROAD,
        68,
    ),
    place(
        Class::TERTIARY,
        13.5,
        30.0,
        S_ROAD,
        Weight::Medium,
        INK_ROAD,
        112,
    ),
    place(
        Class::UNCLASSIFIED,
        14.7,
        30.0,
        S_ROAD_MINOR,
        Weight::Medium,
        INK_ROAD,
        118,
    ),
    place(
        Class::RESIDENTIAL_ROAD,
        14.7,
        30.0,
        S_ROAD_MINOR,
        Weight::Medium,
        INK_ROAD,
        119,
    ),
    place(
        Class::LIVING_STREET,
        15.2,
        30.0,
        S_ROAD_MINOR,
        Weight::Medium,
        INK_ROAD,
        120,
    ),
    place(
        Class::PEDESTRIAN,
        14.7,
        30.0,
        S_ROAD_MINOR,
        Weight::Medium,
        INK_ROAD,
        117,
    ),
    place(
        Class::SERVICE,
        16.5,
        30.0,
        S_ROAD_MINOR,
        Weight::Medium,
        INK_ROAD,
        300,
    ),
    place(
        Class::FOOTWAY,
        16.5,
        30.0,
        S_ROAD_MINOR,
        Weight::Medium,
        INK_ROAD,
        301,
    ),
    // Transport.
    transit(Class::AIRPORT, 9.0, Icon::Plane, 45),
    transit(Class::TRAIN_STATION, 12.0, Icon::Train, 75),
    transit(Class::SUBWAY_STATION, 12.5, Icon::Metro, 74),
    transit(Class::BUS_STATION, 13.5, Icon::Bus, 116),
    transit(Class::BUS_STOP, 16.3, Icon::Bus, 250),
    // Organisations.
    poi(Class::MALL, 13.7, SHOP, Icon::Bag, 121),
    poi(Class::MARKET, 14.5, SHOP, Icon::Bag, 122),
    poi(Class::SUPERMARKET, 15.5, SHOP, Icon::Cart, 210),
    poi(Class::SHOP, 16.7, SHOP, Icon::Bag, 240),
    poi(Class::FOOD, 15.7, FOOD, Icon::Fork, 215),
    poi(Class::CAFE, 15.7, FOOD, Icon::Cup, 216),
    poi(Class::BAR, 16.3, FOOD, Icon::Glass, 235),
    poi(Class::HOSPITAL, 13.5, CARE, Icon::Hospital, 115),
    poi(Class::CLINIC, 15.5, CARE, Icon::Cross, 212),
    poi(Class::PHARMACY, 15.7, CARE, Icon::Pill, 214),
    poi(Class::UNIVERSITY, 13.7, STUDY, Icon::Cap, 123),
    poi(Class::SCHOOL, 15.0, STUDY, Icon::Book, 200),
    poi(Class::KINDERGARTEN, 15.7, STUDY, Icon::Blocks, 220),
    poi(Class::LIBRARY, 15.3, STUDY, Icon::Book, 205),
    poi(Class::BANK, 15.7, MONEY, Icon::Coin, 217),
    poi(Class::ATM, 17.0, MONEY, Icon::Coin, 260),
    poi(Class::POST, 15.5, CIVIC, Icon::Letter, 218),
    poi(Class::GOVERNMENT, 14.5, CIVIC, Icon::Columns, 190),
    poi(Class::POLICE, 14.7, CIVIC, Icon::Shield, 192),
    poi(Class::FIRE_STATION, 14.7, CARE, Icon::Flame, 193),
    poi(Class::EMBASSY, 15.3, CIVIC, Icon::Flag, 206),
    poi(Class::OFFICE, 16.7, CIVIC, Icon::Case, 245),
    poi(Class::HOTEL, 15.3, STAY, Icon::Bed, 207),
    poi(Class::ATTRACTION, 13.5, CULTURE, Icon::Star, 113),
    poi(Class::MUSEUM, 14.3, CULTURE, Icon::Columns, 125),
    poi(Class::MONUMENT, 15.3, CULTURE, Icon::Obelisk, 208),
    poi(Class::VIEWPOINT, 14.3, NATURE, Icon::Eye, 185),
    poi(Class::THEATRE, 14.3, CULTURE, Icon::Mask, 126),
    poi(Class::CINEMA, 14.5, CULTURE, Icon::Film, 127),
    poi(Class::STADIUM, 13.5, NATURE, Icon::Ball, 114),
    poi(Class::SPORT, 15.7, NATURE, Icon::Ball, 219),
    poi(Class::PARK_POI, 13.7, NATURE, Icon::Tree, 111),
    poi(Class::MOSQUE, 14.5, CULTURE, Icon::Crescent, 128),
    poi(Class::CHURCH, 14.5, CULTURE, Icon::Christian, 129),
    poi(Class::WORSHIP, 14.7, CULTURE, Icon::Obelisk, 131),
    poi(Class::FUEL, 14.3, CIVIC, Icon::Fuel, 195),
    poi(Class::CHARGING, 15.0, NATURE, Icon::Bolt, 211),
    poi(Class::PARKING, 16.4, CIVIC, Icon::Parking, 248),
    poi(Class::CAR_SERVICE, 16.5, CIVIC, Icon::Wrench, 242),
    poi(Class::TOILETS, 16.5, CIVIC, Icon::Dot, 255),
    poi(Class::DRINKING_WATER, 16.5, MONEY, Icon::Drop, 256),
    poi(Class::CAMP, 14.3, NATURE, Icon::Tent, 186),
    poi(Class::POI_OTHER, 17.3, CIVIC, Icon::Dot, 270),
    // House numbers come from buildings and address points.
    place(
        Class::HOUSE_NUMBER,
        16.7,
        30.0,
        &[(16.0, 9.5), (19.0, 12.0)],
        Weight::Medium,
        [0x7385a3, 0x7f8da5],
        400,
    ),
    // Other bodies. Zooms are only limits: see `Labels::candidates`.
    landform(Class::OCEANUS, S_SEA, INK_WATER, true),
    landform(Class::MARE, S_SEA, INK_WATER, true),
    landform(Class::SINUS, S_FORM, INK_WATER, false),
    landform(Class::LACUS, S_FORM, INK_WATER, false),
    landform(Class::PALUS, S_FORM, INK_WATER, false),
    landform(Class::PLANITIA, S_FORM, INK_AREA, true),
    landform(Class::CRATER, S_FORM, INK_TOWN, false),
    landform(Class::MONS, S_FORM, STAY, false),
    landform(Class::PROMONTORIUM, S_FORM, STAY, false),
    landform(Class::VALLIS, S_FORM, INK_AREA, false),
    landform(Class::RIMA, S_FORM, INK_AREA, false),
    landform(Class::RUPES, S_FORM, INK_AREA, false),
    landform(Class::DORSUM, S_FORM, INK_AREA, false),
    landform(Class::CATENA, S_FORM, INK_AREA, false),
    landform(Class::PLANET_FEATURE, S_FORM, INK_AREA, false),
    poi(Class::LANDING_SITE, 1.5, CULTURE, Icon::Flag, 8),
    place(
        Class::ROVER_TRACK,
        12.0,
        30.0,
        S_ROAD,
        Weight::Medium,
        FOOD,
        66,
    ),
];

const S_SEA: Stops = &[(0.0, 10.0), (3.0, 13.0), (6.0, 17.0)];
const S_FORM: Stops = &[(0.0, 10.0), (4.0, 11.5), (10.0, 14.0)];

/// All landforms share one order: among them only the size counts.
const fn landform(class: Class, size: Stops, ink: Ink, upper: bool) -> LabelStyle {
    let mut s = place(class, 0.0, 30.0, size, Weight::Medium, ink, 20);
    if upper {
        s.upper = true;
        s.tracking = 0.09;
        s.weight = Weight::SemiBold;
    }
    s
}

const CONTOUR_LABEL: LabelStyle = LabelStyle {
    class: CONTOUR_CLASS,
    min_zoom: 10.0,
    max_zoom: 23.0,
    size: &[(10.0, 9.0), (15.0, 10.5)],
    weight: Weight::Medium,
    ink: [0x8d9cb8, 0x7c6b51],
    order: 900,
    upper: false,
    tracking: 0.0,
    icon: None,
    group: Group::Labels,
};

pub fn label_style(class: Class) -> Option<&'static LabelStyle> {
    if class == CONTOUR_CLASS {
        return Some(&CONTOUR_LABEL);
    }
    LABELS.iter().find(|l| l.class == class)
}

/// Road number plate: text, plate and edge.
pub fn shield(theme: Theme, class: Class) -> [[f32; 4]; 3] {
    let (plate, edge): (Ink, Ink) = if class == Class::MOTORWAY || class == Class::TRUNK {
        ([0x2a4f8c, 0x3f73c4], [0x5f93dc, 0xffffff])
    } else {
        ([0x1b2a42, 0xffffff], [0x4a6590, 0x8fa9cf])
    };
    let text: Ink = if plate[1] == 0xffffff {
        [0xc8d8f2, 0x2f4a75]
    } else {
        [0xeaf2ff, 0xffffff]
    };
    let t = theme as usize;
    [rgba(text[t], 1.0), rgba(plate[t], 1.0), rgba(edge[t], 1.0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(theme: Theme) -> Look {
        Look {
            theme,
            ..Look::default()
        }
    }

    #[test]
    fn every_drawn_class_has_a_style() {
        for c in CLASSES {
            use Layer::*;
            let (f, l) = (
                FILLS.iter().any(|s| s.class == c.class),
                LINES.iter().any(|s| s.class == c.class),
            );
            match c.layer {
                Land | Water | Building => assert!(f, "{}", c.name),
                Waterway | Road | Rail | Boundary => assert!(l, "{}", c.name),
                Aeroway => assert!(f || l, "{}", c.name),
                Place | Poi | Address => assert!(label_style(c.class).is_some(), "{}", c.name),
            }
        }
    }

    #[test]
    fn stops_and_rows_are_sane() {
        for l in LINES {
            assert!(
                l.width
                    .windows(2)
                    .all(|w| w[0].0 < w[1].0 && w[0].1 <= w[1].1)
            );
        }
        assert!((at(&[(10.0, 1.0), (12.0, 4.0)], 11.0) - 2.0).abs() < 1e-6);
        for theme in [Theme::Dark, Theme::Light] {
            for z in 0..=44 {
                for r in rows(&look(theme), z as f32 / 2.0) {
                    assert!(
                        r.ink
                            .iter()
                            .chain(&r.casing)
                            .all(|v| (0.0..=1.0).contains(v))
                    );
                    assert!(r.size.iter().all(|v| v.is_finite() && *v >= 0.0));
                }
            }
        }
        // Fits a WebGL2 uniform block.
        assert!(ROWS * size_of::<Row>() <= 16 * 1024);
    }

    #[test]
    fn hidden_groups_disappear() {
        let mut l = look(Theme::Dark);
        l.visible.0[Group::Landcover as usize] = false;
        let alpha = |l: &Look, c| rows(l, 14.0)[usize::from(row_of(c).unwrap())].ink[3];
        assert_eq!(alpha(&l, Class::FOREST), 0.0);
        assert_eq!(alpha(&l, Class::LAND), 1.0);
        l.visible.0[Group::Landcover as usize] = true;
        l.opacity = [0.5; 5];
        assert_eq!(alpha(&l, Class::FOREST), 0.5);
        assert_eq!(alpha(&l, Class::BUILDING), 0.5);
        assert_eq!(alpha(&l, Class::RAILWAY), 0.5);
        assert_eq!(alpha(&l, Class::LAND), 1.0);
        assert_eq!(alpha(&l, Class::PRIMARY), 1.0);
    }

    #[test]
    fn classes_have_their_own_opacity() {
        let mut l = look(Theme::Dark);
        let before = rows(&l, 14.0);
        l.set_class_alpha(Class::RIVER, 0.5);
        l.set_class_alpha(Class::FOREST, 0.0);
        l.opacity[Group::Landcover as usize] = 0.5;
        l.set_class_alpha(Class::PARK, 0.5);
        let after = rows(&l, 14.0);
        let row = |c| usize::from(row_of(c).unwrap());
        assert_eq!(
            after[row(Class::RIVER)].ink[3],
            before[row(Class::RIVER)].ink[3] * 0.5
        );
        assert_eq!(after[row(Class::FOREST)].ink[3], 0.0);
        assert_eq!(after[row(Class::PARK)].ink[3], 0.25);
        assert_eq!(after[row(Class::PRIMARY)], before[row(Class::PRIMARY)]);
        l.opacity = [1.0; 5];
        for c in [Class::RIVER, Class::FOREST, Class::PARK] {
            l.set_class_alpha(c, 1.0);
        }
        assert_eq!(rows(&l, 14.0), before);
    }

    #[test]
    fn a_palette_changes_only_what_it_names() {
        let mut l = look(Theme::Light);
        let before = rows(&l, 15.0);
        let p = &mut l.palettes[Theme::Light as usize];
        assert!(p.set("motorway", Part::Color, 0xff0000));
        assert!(p.set("motorway", Part::Outline, 0x00ff00));
        assert!(p.set("cafe", Part::Color, 0x0000ff));
        assert!(p.set("halo", Part::Color, 0x123456));
        assert!(p.set("building", Part::Color, 0x646464));
        for (name, part) in [
            ("motorwey", Part::Color),
            ("cafe", Part::Outline),
            ("forest", Part::Outline),
            ("sky", Part::Label),
            ("", Part::Color),
        ] {
            assert!(!p.set(name, part, 0), "{name}");
        }
        let after = rows(&l, 15.0);
        let row = |c| usize::from(row_of(c).unwrap());
        assert_eq!(after[row(Class::MOTORWAY)].ink[..3], [1.0, 0.0, 0.0]);
        assert_eq!(after[row(Class::MOTORWAY)].casing[..3], [0.0, 1.0, 0.0]);
        assert_eq!(after[row(Class::PRIMARY)], before[row(Class::PRIMARY)]);
        let cafe = label_style(Class::CAFE).unwrap();
        assert_eq!(l.label(cafe)[..3], [0.0, 0.0, 1.0]);
        assert_eq!(l.scene(Surface::Halo, SCENE.halo)[..3], rgb(0x123456));
        let wall = l.scene(Surface::BuildingWall, SCENE.building_wall);
        assert_eq!(wall[..3], rgb(0x5a5a5a));
        l.theme = Theme::Dark;
        assert_eq!(rows(&l, 15.0), rows(&look(Theme::Dark), 15.0));
    }

    #[test]
    fn the_sdk_knows_the_same_names() {
        let ts = include_str!("../../../packages/maps-sdk/src/palette.ts");
        let mut known: Vec<(&str, String)> = ts
            .lines()
            .filter_map(|l| l.trim().strip_suffix("',")?.split_once(": '"))
            .map(|(n, p)| (n, p.to_owned()))
            .collect();
        let mut want: Vec<(&str, String)> = CLASSES
            .iter()
            .filter_map(|c| {
                let p = parts(c.class);
                let text: String = ["c", "o", "l"]
                    .iter()
                    .zip(p)
                    .filter(|x| x.1)
                    .map(|x| *x.0)
                    .collect();
                (!text.is_empty()).then_some((c.name, text))
            })
            .chain(
                ["sky", "space", "halo", "building_wall", "contour"].map(|n| (n, "c".to_owned())),
            )
            .collect();
        known.sort();
        want.sort();
        assert_eq!(known, want);
    }
}
