//! Liveries: pictures printed on a vehicle's paint (2026-12-18).
//!
//! The game's own liveries (the golf caddies', `caddy_*_livery(_hi/_mid).zft`, the only ones in levels.rpf) are
//! models of their own in the kit slot `livery` (joaat 0x805D8F10), drawn by shader 0x4D2B05E7 whose parameters
//! 0x346394EA, 0x7D4F12E2, 0x84C69350 and 0x58B6E707 all name the livery's picture. That shader does not take a
//! picture's colours on a car: on the shocks those parameters hold packed normal maps (red and green, blue 0, a mask in
//! alpha), and a test chart drawn through it showed only as grey patches of other gloss, no red, green or blue (runs
//! lv2, lv3). A car's colours come from its finishes (the last byte of stream 24), not from textures.
//!
//! The shader that does show a picture's colours is the stickers' (0x412DA645: the labels under the bonnet and in
//! the cabin, a full-colour BC7 sheet with alpha in DiffuseTex 0xC8E8C282). So a livery is made inside the car's own
//! models, which the game is known to load: the painted triangles (body shaders, `is_paint`) that the picture covers
//! are copied a few millimetres out along their normals into a geometry of the sticker shader, with UVs of the
//! picture. The shader's DiffuseTex is pointed at a texture of a store that only props no map places use
//! (`map::texture_donors`), which takes the picture; the entry lists it with a `VCSDEP` tag, as own models do. The
//! stock triangles of that shader (the car's own labels) look at a clear patch of the picture, so they are no longer
//! drawn. The farthest model has no sticker shader: no livery there.
//!
//! The picture is one square image in five views of the car, seen from the left, the right, above, in front and
//! behind (`VIEWS`), each fitted into its own place at one scale. `guide` draws the whole car from those sides for the app to
//! lay pictures on (`Layout`, its own arrangement), and makes the skin that shows the livery on the car in 3D.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::mesh_store::{self as ms, Mesh};
use crate::parts::{BODY, Model, colours_of};
use crate::toc::Reader;

/// The shader the livery is drawn with: the stickers'.
pub(crate) const DECAL: u32 = 0x412D_A645;
/// Its parameter that names the picture: DiffuseTex.
const PICTURE_PARAMS: [&str; 1] = ["c8e8c282"];
/// Its BumpTex (0x1E77BF4C) is the dash icons' on one of futo's two sticker shaders; the plain stickers' is this
/// texture (held in no store: the game's own), which the livery takes so as not to be embossed with icons.
const BUMP_PARAM: &str = "1e77bf4c";
const PLAIN_BUMP: u64 = 0xad54_f974_b44d_d962;
/// Finishes (the last byte of a vertex's colour) that are not paint: the Part Editor's black plastic, metals, chrome,
/// cloth and rubber. The paint itself has a number for each panel (bogan_hi: 00 body shell, 01 bonnet, 02 and 03 bumpers, 05
/// boot, 3b to 40 doors and wings, 4a to 4d the doors' edges); 0x28 and up are mostly the inside.
const NOT_PAINT: [u8; 21] =
    [0x07, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10, 0x11, 0x12, 0x13, 0x16, 0x17, 0x18, 0x1d, 0x1e, 0x1f, 0x23, 0x25, 0x27];
/// Bones whose surfaces are not the outside's paint.
const INSIDE: [&str; 20] = [
    "interior", "seat", "doorcard", "dial", "steering", "engine", "exhaust", "strut", "shock", "suspension", "radiator", "archliner", "wiper",
    "mirror", "light", "window", "windscreen", "handbrake", "shifter", "driveshaft",
];

fn is_paint(finish: u8, bone: &str) -> bool {
    let panel = (0x3b..=0x4d).contains(&finish) || finish == 0x69;
    (finish < 0x28 || panel) && !NOT_PAINT.contains(&finish) && !INSIDE.iter().any(|w| bone.contains(w))
}

/// What a surface that isn't the car's paint looks like on the layout, linear (the app's `CarSurface` has them finer); none for the paint.
fn trim(finish: u8) -> Option<[f32; 3]> {
    Some(match finish {
        0x00..=0x06 | 0x08 | 0x24 | 0x26 | 0x3b..=0x42 | 0x4a..=0x4d | 0x71 | 0x72 | 0x84 | 0x89 | 0xde => return None,
        0x0b | 0x0c | 0x11 | 0x22 | 0x39 | 0x95 | 0xa0 | 0xab | 0xcb => [0.6, 0.62, 0.66],
        0x0f | 0x16 | 0x17 | 0x1d | 0x21 | 0x27 | 0x57 | 0x5b | 0x63 | 0x6d | 0x70 | 0x7a | 0x81..=0x83 | 0x8b | 0x91 | 0x92 | 0x98..=0x9a | 0xa6 | 0xd0 | 0xd1 | 0xf3 | 0xf9 | 0xfa => [0.27, 0.28, 0.3],
        0x0d | 0x0e | 0x10 | 0x18 | 0x1f | 0x20 | 0x59 | 0x5a | 0x65 | 0x66 | 0x88 | 0x9b | 0xa1 | 0xa2 | 0xca | 0xdd | 0xfd | 0xfe => [0.04, 0.042, 0.047],
        _ => [0.009, 0.009, 0.009],
    })
}

/// The numbers of the windows' panes (see `panes`).
const PANES: std::ops::RangeInclusive<u8> = 93..=108;

/// The five views: name and place in the picture (u0, v0, u1, v1), v down.
pub const VIEWS: [(&str, [f32; 4]); 5] = [
    ("left", [0.0, 0.0, 1.0, 0.3]),
    ("right", [0.0, 0.3, 1.0, 0.6]),
    ("top", [0.0, 0.6, 0.6, 0.97]),
    ("front", [0.6, 0.6, 0.8, 0.97]),
    ("back", [0.8, 0.6, 1.0, 0.97]),
];
/// Where the stock triangles of the shader look: a clear patch below the views.
const PATCH: [f32; 4] = [0.9, 0.975, 1.0, 1.0];
const PATCH_UV: [f32; 2] = [0.95, 0.9875];
const PATCH_COLOUR: [u8; 4] = [0, 0, 0, 0];
/// A view's margin, of the picture.
const MARGIN: f32 = 0.01;

/// The car in the axes the views use: `r` to its right, `s` forward, `z` up (the game's x, y, z, turned when the car
/// faces -y), and the box of its paint.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// -1 when the front is at -y
    pub front: f32,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Frame {
    fn rsz(&self, p: [f32; 3]) -> [f32; 3] {
        [self.front * p[0], self.front * p[1], p[2]]
    }
    fn rsz_dir(&self, n: [f32; 3]) -> [f32; 3] {
        [self.front * n[0], self.front * n[1], n[2]]
    }
    /// The size of what view `k` sees across and down, in metres.
    fn extent(&self, k: usize) -> [f32; 2] {
        let d = [self.max[0] - self.min[0], self.max[1] - self.min[1], self.max[2] - self.min[2]];
        match k {
            0 | 1 => [d[1], d[2]],
            2 => [d[1], d[0]],
            _ => [d[0], d[2]],
        }
    }
    /// Metres from view `k`'s left and top edge to `q` (in r, s, z).
    fn across_down(&self, k: usize, q: [f32; 3]) -> [f32; 2] {
        let (mn, mx) = (self.min, self.max);
        match k {
            0 => [mx[1] - q[1], mx[2] - q[2]], // left: the front on the left
            1 => [q[1] - mn[1], mx[2] - q[2]], // right: the front on the right
            2 => [mx[1] - q[1], mx[0] - q[0]], // above: the front on the left, the right side up
            3 => [mx[0] - q[0], mx[2] - q[2]], // in front: the car's left on the right
            _ => [q[0] - mn[0], mx[2] - q[2]], // behind
        }
    }
    /// The picture's scale in view `k` (of the picture a metre, the same across and down: the views are square
    /// pixels of a square picture) and where the car starts in it.
    fn fit(&self, k: usize) -> (f32, [f32; 2]) {
        let [u0, v0, u1, v1] = VIEWS[k].1;
        let (w, h) = (u1 - u0 - 2.0 * MARGIN, v1 - v0 - 2.0 * MARGIN);
        let e = self.extent(k);
        let scale = (w / e[0].max(0.01)).min(h / e[1].max(0.01));
        (scale, [u0 + MARGIN + (w - e[0] * scale) / 2.0, v0 + MARGIN + (h - e[1] * scale) / 2.0])
    }
    /// The picture's UV of point `p` (game axes) in view `k`.
    pub fn uv(&self, k: usize, p: [f32; 3]) -> [f32; 2] {
        let (scale, at) = self.fit(k);
        let a = self.across_down(k, self.rsz(p));
        [at[0] + a[0] * scale, at[1] + a[1] * scale]
    }
    /// How far toward view `k`'s eye point `p` (game axes) is, in metres.
    fn toward(&self, k: usize, p: [f32; 3]) -> f32 {
        let q = self.rsz(p);
        [-q[0], q[0], q[2], q[1], -q[1]][k]
    }
    /// The view that sees a surface facing `n` (game axes) best, if one sees it well enough (not the underside).
    pub fn view_of(&self, n: [f32; 3]) -> Option<usize> {
        let q = self.rsz_dir(n);
        let facing = [-q[0], q[0], q[2], q[1], -q[1]];
        let (k, best) = facing.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
        (*best > 0.3).then_some(k)
    }
}

/// The painted triangles of one detail level: (geometry, its three corners). `windows`: those of the glass as well.
fn painted(x: &Model, level: usize, meshes: &HashMap<usize, Mesh>, windows: bool) -> Vec<(usize, [u32; 3])> {
    let mut out = Vec::new();
    for (g, shader) in x.level(level) {
        // a geometry that follows one bone has its points where that bone is, not where they are on the car
        if windows && shader == crate::parts::GLASS && meshes[&g].follows.is_none() {
            let m = &meshes[&g];
            out.extend(m.idx.chunks_exact(3).filter(|t| colours_of(m, t[0] as usize).is_some_and(|c| PANES.contains(&c[0]))).map(|t| (g, [t[0], t[1], t[2]])));
        }
        if !BODY.contains(&shader) {
            continue;
        }
        let m = &meshes[&g];
        for t in m.idx.chunks_exact(3) {
            if colours_of(m, t[0] as usize).is_some_and(|c| is_paint(c[3], &x.bone_name(m.triangle_bone(t)).to_ascii_lowercase())) {
                out.push((g, [t[0], t[1], t[2]]));
            }
        }
    }
    out
}

/// What each view sees first: per pixel of the picture (`DEPTH` square), how far toward the eye the paint nearest
/// to it is. A painted triangle well behind it (under the bonnet, inside a door) gets no livery.
const DEPTH: usize = 512;
/// How far behind the nearest paint a surface still counts as seen, in metres.
const SEEN: f32 = 0.05;

struct Depth(Vec<f32>);

impl Depth {
    fn of(f: &Frame, tris: &[([[f32; 3]; 3], usize)]) -> Self {
        let mut d = vec![f32::MIN; DEPTH * DEPTH];
        for (p, k) in tris {
            let t = p.map(|q| f.toward(*k, q));
            raster(p.map(|q| f.uv(*k, q)).map(|c| [c[0] * DEPTH as f32, c[1] * DEPTH as f32]), DEPTH, DEPTH, |x, y, w| {
                let z = w[0] * t[0] + w[1] * t[1] + w[2] * t[2];
                let at = &mut d[y * DEPTH + x];
                *at = at.max(z);
            });
        }
        Depth(d)
    }
    fn at(&self, uv: [f32; 2]) -> f32 {
        let c = |v: f32| ((v * DEPTH as f32) as i64).clamp(0, DEPTH as i64 - 1) as usize;
        self.0[c(uv[1]) * DEPTH + c(uv[0])]
    }
    /// Whether some of triangle `p` (in view `k`) is seen: its middle or a corner is near the nearest paint there.
    fn sees(&self, f: &Frame, k: usize, p: &[[f32; 3]; 3]) -> bool {
        let mid: [f32; 3] = std::array::from_fn(|i| (p[0][i] + p[1][i] + p[2][i]) / 3.0);
        [mid, p[0], p[1], p[2]].iter().any(|q| f.toward(k, *q) >= self.at(f.uv(k, *q)) - SEEN)
    }
}

/// Which way a triangle faces. Models from elsewhere have some whose corners go round the wrong way (a mirrored door): the
/// normals of its corners say which side is out, or it would be printed from the other side of the car.
fn faces(m: &Mesh, t: [u32; 3]) -> [f32; 3] {
    let p = t.map(|v| m.pos[v as usize]);
    let n = ms::unit(ms::cross(sub(p[1], p[0]), sub(p[2], p[0])));
    let out: f32 = t.iter().filter_map(|&v| m.normal(v as usize)).map(|o| ms::dot(o, n)).sum();
    if out < 0.0 { n.map(|v| -v) } else { n }
}

/// The painted triangles of a level with their corners' places and the view that sees each.
fn in_views(f: &Frame, tris: &[(usize, [u32; 3])], meshes: &HashMap<usize, Mesh>) -> Vec<([[f32; 3]; 3], usize)> {
    tris.iter()
        .filter_map(|(g, t)| {
            let p = t.map(|v| meshes[g].pos[v as usize]);
            f.view_of(faces(&meshes[g], *t)).map(|k| (p, k))
        })
        .collect()
}

fn meshes_of(x: &Model, level: usize) -> Result<HashMap<usize, Mesh>> {
    x.level(level).iter().map(|&(g, _)| Ok((g, x.mesh(g)?))).collect()
}

/// The car's frame, from the paint of its most detailed model.
pub fn frame(x: &Model) -> Result<Frame> {
    let meshes = meshes_of(x, 0)?;
    let tris = painted(x, 0, &meshes, false);
    ensure!(!tris.is_empty(), "the model has no body paint to print on");
    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
    for (g, t) in &tris {
        for &v in t {
            let p = meshes[g].pos[v as usize];
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
    }
    // the front: where the front bumper or the headlights are, else +y (the game's cars face +y)
    let ahead = x.bones.iter().filter(|b| ["bumper_f", "headlight_l", "headlight_r", "bonnet"].contains(&b.name.as_str())).map(|b| b.world[3][1]).sum::<f32>();
    let front = if ahead < 0.0 { -1.0 } else { 1.0 };
    let f = Frame { front, min, max };
    // in the views' axes
    let (a, b) = (f.rsz(min), f.rsz(max));
    Ok(Frame { front, min: std::array::from_fn(|k| a[k].min(b[k])), max: std::array::from_fn(|k| a[k].max(b[k])) })
}

/// The views as the app draws them: each one's place in the picture and its car's box in it.
fn views_json(f: &Frame) -> Value {
    json!(VIEWS.iter().enumerate().map(|(k, (name, place))| {
        let (scale, at) = f.fit(k);
        let e = f.extent(k);
        json!({ "name": name, "place": place, "car": [at[0], at[1], at[0] + e[0] * scale, at[1] + e[1] * scale], "metre": scale })
    }).collect::<Vec<_>>())
}

/// How much of a picture the preview shows where there is no paint to print it on.
const OFF_PAINT: f32 = 0.3;
/// The layout's picture: its width in pixels, and the room about each view in metres.
const LAYOUT: f32 = 1600.0;
const ROOM: f32 = 0.15;

/// The room the layout has for what of the car is `by` metres past its paint: in steps, the first of them enough for
/// most cars' mirrors and spoilers, or (`down`) for the wheels below the sills.
fn beyond(by: f32, down: bool) -> f32 {
    let first = if down { 0.35 } else { 0.1 };
    if by <= first { first } else { first + ((by - first) / 0.2).ceil() * 0.2 }
}

/// How the layout picture is laid out: the whole car, solid, from its five sides at one scale. The livery's own
/// picture (`VIEWS`) is packed for the texture; this one is for looking at.
#[derive(serde::Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    front: f32,
    /// the paint's box, which the livery's views fit, and the whole car's, in the views' axes
    paint_min: [f32; 3],
    paint_max: [f32; 3],
    car_min: [f32; 3],
    car_max: [f32; 3],
    /// pixels a metre
    scale: f32,
    pub width: u32,
    pub height: u32,
    pub views: Vec<LaidView>,
}

/// A view in the layout: its name and its car's box in pixels.
#[derive(serde::Serialize, Deserialize, Clone, Debug)]
pub struct LaidView {
    pub name: String,
    pub car: [f32; 4],
    /// its paint's box, which a picture that covers the view fills
    #[serde(default)]
    pub paint: [f32; 4],
}

impl Layout {
    /// The sides above each other with the ends beside them, and the top below.
    fn of(f: &Frame, car_min: [f32; 3], car_max: [f32; 3]) -> Self {
        let d: [f32; 3] = std::array::from_fn(|k| car_max[k] - car_min[k]);
        let (w, l, h) = (d[0], d[1], d[2]);
        let scale = LAYOUT / (l + w + 3.0 * ROOM);
        let (x1, y1, y2) = (2.0 * ROOM + l, 2.0 * ROOM + h, 3.0 * ROOM + 2.0 * h);
        let places = [[ROOM, ROOM], [ROOM, y1], [ROOM, y2], [x1, ROOM], [x1, y1]];
        let g = Frame { front: f.front, min: car_min, max: car_max };
        let views = (0..5)
            .map(|k| {
                let e = g.extent(k);
                let [x, y] = places[k];
                let (a, b, p) = (f.across_down(k, [0.0; 3]), g.across_down(k, [0.0; 3]), f.extent(k));
                let (px, py) = (x + b[0] - a[0], y + b[1] - a[1]);
                LaidView {
                    name: VIEWS[k].0.into(),
                    car: [x * scale, y * scale, (x + e[0]) * scale, (y + e[1]) * scale],
                    paint: [px * scale, py * scale, (px + p[0]) * scale, (py + p[1]) * scale],
                }
            })
            .collect();
        Layout { front: f.front, paint_min: f.min, paint_max: f.max, car_min, car_max, scale, width: LAYOUT as u32, height: ((y2 + w + ROOM) * scale).ceil() as u32, views }
    }
    fn paint(&self) -> Frame {
        Frame { front: self.front, min: self.paint_min, max: self.paint_max }
    }
    fn car(&self) -> Frame {
        Frame { front: self.front, min: self.car_min, max: self.car_max }
    }
    /// The layout's pixel of point `p` (game axes) in view `k`.
    fn at(&self, k: usize, p: [f32; 3]) -> [f32; 2] {
        let g = self.car();
        let a = g.across_down(k, g.rsz(p));
        [self.views[k].car[0] + a[0] * self.scale, self.views[k].car[1] + a[1] * self.scale]
    }
    /// The livery's UV under a pixel of the layout near view `k`, if it is in that view's place.
    fn uv(&self, k: usize, x: f32, y: f32) -> Option<[f32; 2]> {
        let (f, g) = (self.paint(), self.car());
        let (a, b) = (f.across_down(k, [0.0; 3]), g.across_down(k, [0.0; 3]));
        let (scale, at) = f.fit(k);
        let c = self.views[k].car;
        let uv = [at[0] + ((x - c[0]) / self.scale + a[0] - b[0]) * scale, at[1] + ((y - c[1]) / self.scale + a[1] - b[1]) * scale];
        let [u0, v0, u1, v1] = VIEWS[k].1;
        (uv[0] >= u0 && uv[0] < u1 && uv[1] >= v0 && uv[1] < v1).then_some(uv)
    }
}

/// A piece of the finished car (part-scene's .glb), in the game's axes.
struct Solid {
    material: String,
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    uv: Option<Vec<[f32; 2]>>,
    idx: Vec<u32>,
    /// linear, with alpha
    colour: [f32; 4],
    picture: Option<std::sync::Arc<image::RgbaImage>>,
    clear: bool,
    /// what each point is made of (part-scene's `extras.surfaces`)
    surface: Option<Vec<u8>>,
}

/// The numbers `extras.surfaces` of a primitive names: a byte a point.
fn surfaces(g: &gltf::Gltf, prim: &gltf::Primitive, buffers: &[gltf::buffer::Data], points: usize) -> Option<Vec<u8>> {
    let told: Value = serde_json::from_str(prim.extras().as_ref()?.get()).ok()?;
    let a = g.accessors().nth(told["surfaces"].as_u64()? as usize)?;
    let v = a.view().filter(|v| a.count() == points && a.size() == 1 && v.stride().unwrap_or(1) == 1)?;
    let from = v.offset() + a.offset();
    Some(buffers.get(v.buffer().index())?.get(from..from + points)?.to_vec())
}

fn solids(glb: &Path) -> Result<Vec<Solid>> {
    use crate::car_convert::to_game;
    let g = crate::gltf_files::open(glb).with_context(|| format!("reading {}", glb.display()))?;
    let buffers = gltf::import_buffers(&g.document, glb.parent(), g.blob.clone()).context("the car's buffers")?;
    let mut pictures: HashMap<usize, Option<std::sync::Arc<image::RgbaImage>>> = HashMap::new();
    let mut out = Vec::new();
    for mesh in g.document.nodes().filter_map(|n| n.mesh()) {
        for prim in mesh.primitives() {
            let r = prim.reader(|b| Some(&buffers[b.index()]));
            let Some(ps) = r.read_positions() else { continue };
            let pos: Vec<[f32; 3]> = ps.map(to_game).collect();
            let idx: Vec<u32> = r.read_indices().map(|i| i.into_u32().collect()).unwrap_or_else(|| (0..pos.len() as u32).collect());
            if idx.iter().any(|&i| i as usize >= pos.len()) {
                continue;
            }
            let nrm = r.read_normals().map(|n| n.map(to_game).collect()).unwrap_or_else(|| crate::car_convert::smooth_normals(&pos, &idx));
            let (m, uv) = (prim.material(), r.read_tex_coords(0).map(|t| t.into_f32().collect::<Vec<_>>()));
            let pbr = m.pbr_metallic_roughness();
            let picture = pbr.base_color_texture().filter(|_| uv.is_some()).and_then(|t| {
                let source = t.texture().source();
                pictures
                    .entry(source.index())
                    .or_insert_with(|| match source.source() {
                        gltf::image::Source::View { view, .. } => {
                            let bytes = buffers.get(view.buffer().index())?.get(view.offset()..view.offset() + view.length())?;
                            Some(std::sync::Arc::new(image::load_from_memory(bytes).ok()?.to_rgba8()))
                        }
                        _ => None,
                    })
                    .clone()
            });
            let mut colour = pbr.base_color_factor();
            if picture.is_none() && colour == [1.0; 4] {
                colour = [0.6, 0.6, 0.6, 1.0]; // a surface without a colour of its own, as the app's viewport shows it
            }
            let surface = surfaces(&g, &prim, &buffers, pos.len());
            out.push(Solid { material: m.name().unwrap_or("").into(), pos, nrm, uv, idx, colour, picture, clear: m.alpha_mode() == gltf::material::AlphaMode::Blend, surface });
        }
    }
    ensure!(!out.is_empty(), "the car's model is empty");
    Ok(out)
}

fn to_screen(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.003_130_8 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}
fn to_linear(v: u8) -> f32 {
    let v = v as f32 / 255.0;
    if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// How lit a surface facing `n` (view axes) is in view `k`: from the eye and from above.
fn light(k: usize, n: [f32; 3]) -> f32 {
    let eye = [-n[0], n[0], n[2], n[1], -n[1]][k].abs();
    0.3 + 0.5 * eye + 0.35 * (n[2] * 0.5 + 0.5)
}

/// What the app lays a livery's pictures on: the finished car (`car`, part-scene's .glb) solid from its five sides.
/// Beside `out` (.png) go `.json` (its `Layout`), `.mask.png` (red: where paint takes the livery; green: how lit it
/// is) and `.skin.glb` (the painted surfaces a livery is printed on, with its UVs, to show it on the car in 3D).
/// `from`: a mod's file in place of the game's model (a converted car). `hide`: the bones an upgrade on the car hides.
pub fn guide(reader: &Reader, game: &Path, entry: &str, from: Option<&Path>, car: &Path, hide: &[u32], windows: bool, out: &Path) -> Result<Value> {
    let x = Model::open_from(reader, game, entry, from)?.0;
    let f = frame(&x)?;
    let meshes = meshes_of(&x, 0)?;
    let mut solids = solids(car)?;
    // a converted car's own livery: a build puts the new one in its place, so it isn't what the pictures are laid on
    let own: Vec<String> = match from {
        Some(_) => {
            let decals: Vec<usize> = x.level(0).into_iter().filter(|g| g.1 == DECAL).map(|g| g.0).collect();
            let shaders = x.l.models.iter().filter(|(level, m)| *level == 0 && m.drawable == 0).flat_map(|(_, m)| m.geoms.iter().zip(&m.shaders));
            shaders.filter(|(g, _)| decals.contains(g)).map(|(_, s)| format!("drawable0_shader{s}")).collect::<std::collections::BTreeSet<_>>().into_iter().collect()
        }
        None => Vec::new(),
    };
    solids.retain(|s| !own.contains(&s.material));
    let (a, b) = crate::car_convert::bbox(solids.iter().flat_map(|s| s.idx.iter().map(|&i| &s.pos[i as usize]))).context("the car's model is empty")?;
    let (a, b) = (f.rsz(a), f.rsz(b));
    // other wheels or another ride height leave the layout as it is, so a picture painted on it still fits
    let l = Layout::of(&f, std::array::from_fn(|k| f.min[k] - beyond(f.min[k] - a[k].min(b[k]), k == 2)), std::array::from_fn(|k| f.max[k] + beyond(a[k].max(b[k]) - f.max[k], false)));

    // drawn at twice the size, each view on its own piece of the canvas
    const AA: usize = 2;
    let (w, h) = (l.width as usize * AA, l.height as usize * AA);
    let g = l.car();
    let pixel = |k: usize, p: [f32; 3]| l.at(k, p).map(|v| v * AA as f32);
    let mut depth = vec![f32::MIN; w * h];
    let mut lit = vec![0f32; w * h];
    let mut rgba = vec![[0f32; 4]; w * h];
    for clear in [false, true] {
        let mut near = vec![f32::MIN; if clear { w * h } else { 0 }];
        let mut over = vec![([0f32; 3], 0f32); near.len()];
        for s in solids.iter().filter(|s| s.clear == clear) {
            for t in s.idx.chunks_exact(3) {
                let t = [t[0] as usize, t[1] as usize, t[2] as usize];
                let p = t.map(|i| s.pos[i]);
                let n = t.map(|i| f.rsz_dir(s.nrm[i]));
                let other = s.surface.as_ref().and_then(|ids| trim(ids[t[0]]));
                for k in 0..5 {
                    let z = p.map(|q| g.toward(k, q));
                    raster(p.map(|q| pixel(k, q)), w, h, |px, py, b| {
                        let mix3 = |v: [[f32; 3]; 3]| -> [f32; 3] { std::array::from_fn(|i| v[0][i] * b[0] + v[1][i] * b[1] + v[2][i] * b[2]) };
                        let at = py * w + px;
                        let d = z[0] * b[0] + z[1] * b[1] + z[2] * b[2];
                        if d <= depth[at] || (clear && d <= near[at]) {
                            return;
                        }
                        let mut c = other.map_or(s.colour, |o| [o[0], o[1], o[2], s.colour[3]]);
                        if let (Some(uv), Some(pic), None) = (&s.uv, &s.picture, other) {
                            let u: [f32; 2] = std::array::from_fn(|i| (0..3).map(|j| uv[t[j]][i] * b[j]).sum::<f32>());
                            let at = |v: f32, n: u32| ((v.rem_euclid(1.0) * n as f32) as u32).min(n - 1);
                            let q = pic.get_pixel(at(u[0], pic.width()), at(u[1], pic.height()));
                            for i in 0..3 {
                                c[i] *= to_linear(q[i]);
                            }
                            c[3] *= q[3] as f32 / 255.0;
                        }
                        let shade = light(k, ms::unit(mix3(n)));
                        let c3 = [c[0] * shade, c[1] * shade, c[2] * shade];
                        if clear {
                            near[at] = d;
                            over[at] = (c3, c[3].clamp(0.0, 1.0));
                        } else {
                            depth[at] = d;
                            lit[at] = shade;
                            rgba[at] = [c3[0], c3[1], c3[2], 1.0];
                        }
                    });
                }
            }
        }
        for (p, (c, a)) in rgba.iter_mut().zip(&over) {
            for i in 0..3 {
                p[i] = p[i] * (1.0 - a) + c[i] * a;
            }
            p[3] = p[3].max(*a);
        }
    }

    // where paint is seen: each painted triangle in the view the build prints it from, where nothing is before it
    let mut tris = painted(&x, 0, &meshes, windows);
    let mut flat = in_views(&f, &tris, &meshes);
    let seen = Depth::of(&f, &flat);
    // what an upgrade hides has its livery, and isn't there to see; what is under that has none
    let gone: std::collections::HashSet<u16> = (0..x.bones.len()).filter(|&b| hide.contains(&x.bones[b].hash)).map(|b| b as u16).collect();
    if !gone.is_empty() {
        tris.retain(|(g, t)| meshes[g].triangle_bone(t).is_none_or(|b| !gone.contains(&b)));
        flat = in_views(&f, &tris, &meshes);
        flat.retain(|(p, k)| seen.sees(&f, *k, p));
    }
    let mut paint = vec![false; w * h];
    for (p, k) in &flat {
        let z = p.map(|q| f.toward(*k, q));
        raster(p.map(|q| pixel(*k, q)), w, h, |px, py, b| {
            let d = z[0] * b[0] + z[1] * b[1] + z[2] * b[2];
            if d >= depth[py * w + px] - 0.02 {
                paint[py * w + px] = true;
            }
        });
    }

    let mut img = image::RgbaImage::new(l.width, l.height);
    let mut mask = image::RgbaImage::new(l.width, l.height);
    for (px, py, to) in img.enumerate_pixels_mut() {
        let (mut sum, mut takes, mut shade) = ([0f32; 4], 0f32, 0f32);
        for at in (0..AA * AA).map(|i| (py as usize * AA + i / AA) * w + px as usize * AA + i % AA) {
            let c = rgba[at];
            for i in 0..3 {
                sum[i] += c[i] * c[3];
            }
            sum[3] += c[3];
            if paint[at] {
                takes += 1.0;
                shade += lit[at];
            }
        }
        if sum[3] > 0.0 {
            let c: [u8; 3] = std::array::from_fn(|i| (to_screen(sum[i] / sum[3]) * 255.0).round() as u8);
            *to = image::Rgba([c[0], c[1], c[2], (sum[3] / (AA * AA) as f32 * 255.0).round() as u8]);
        }
        let shade = if takes > 0.0 { shade / takes } else { 1.0 };
        mask.put_pixel(px, py, image::Rgba([(takes / (AA * AA) as f32 * 255.0) as u8, (shade.min(1.0) * 255.0) as u8, 0, 255]));
    }
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p)?;
    }

    // the skin
    let mut skin = crate::car_convert::Group { name: "livery".into(), material: None, rgba: [1.0; 4], pos: Vec::new(), nrm: Vec::new(), idx: Vec::new(), uv: Some(Vec::new()), picture: None, tag: None };
    let mut made: HashMap<(usize, u32, usize), u32> = HashMap::new();
    for (g, t) in &tris {
        let m = &meshes[g];
        let p = t.map(|v| m.pos[v as usize]);
        let n = ms::unit(ms::cross(sub(p[1], p[0]), sub(p[2], p[0])));
        let Some(k) = f.view_of(n).filter(|&k| seen.sees(&f, k, &p)) else { continue };
        for c in 0..3 {
            let at = *made.entry((*g, t[c], k)).or_insert_with(|| {
                let normal = m.normal(t[c] as usize).unwrap_or(n);
                skin.pos.push(std::array::from_fn(|i| p[c][i] + normal[i] * 0.004));
                skin.nrm.push(normal);
                skin.uv.as_mut().unwrap().push(f.uv(k, p[c]));
                skin.pos.len() as u32 - 1
            });
            skin.idx.push(at);
        }
    }
    let triangles = skin.idx.len() / 3;
    crate::car_convert::write_glb(&out.with_extension("skin.glb"), &[skin], "Vice City Studio")?;
    let glass = panes(&x, &meshes);
    crate::car_convert::write_glb(&out.with_extension("glass.glb"), &glass, "Vice City Studio")?;
    img.save(out).with_context(|| format!("writing {}", out.display()))?;
    mask.save(out.with_extension("mask.png"))?;
    let mut layout = serde_json::to_value(&l)?;
    layout["own"] = json!(own);
    std::fs::write(out.with_extension("json"), serde_json::to_vec(&layout)?)?;
    Ok(json!({ "guide": out, "layout": l, "views": views_json(&f), "skinTriangles": triangles }))
}

/// The windows, each pane (the first byte of stream 24: 93 the windscreen, 97 the rear window, 101 to 108 the sides) a mesh named by
/// its number, a little out from the glass, with the UVs the game lays window stickers on (set 31).
fn panes(x: &Model, meshes: &HashMap<usize, Mesh>) -> Vec<crate::car_convert::Group> {
    let mut all: std::collections::BTreeMap<u8, (crate::car_convert::Group, HashMap<(usize, u32), u32>)> = Default::default();
    for (g, _) in x.level(0).into_iter().filter(|g| g.1 == crate::parts::GLASS) {
        let m = &meshes[&g];
        // a geometry that follows one bone has its points where that bone is, not where they are on the car
        if m.follows.is_some() {
            continue;
        }
        for t in m.idx.chunks_exact(3) {
            let Some(pane) = colours_of(m, t[0] as usize).map(|c| c[0]) else { continue };
            let (group, made) = all.entry(pane).or_insert_with(|| (crate::car_convert::Group { name: format!("pane {pane}"), material: None, rgba: [1.0; 4], pos: Vec::new(), nrm: Vec::new(), idx: Vec::new(), uv: Some(Vec::new()), picture: None, tag: None }, HashMap::new()));
            for &v in t {
                let Some(uv) = m.uv_at(v as usize, 31) else { continue };
                let at = *made.entry((g, v)).or_insert_with(|| {
                    let (p, n) = (m.pos[v as usize], m.normal(v as usize).unwrap_or([0.0, 0.0, 1.0]));
                    group.pos.push(std::array::from_fn(|i| p[i] + n[i] * 0.004));
                    group.nrm.push(n);
                    group.uv.as_mut().unwrap().push(uv);
                    group.pos.len() as u32 - 1
                });
                group.idx.push(at);
            }
        }
    }
    all.into_values().map(|g| g.0).filter(|g| !g.idx.is_empty()).collect()
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}

/// Calls `put` with each pixel of triangle `t` (pixels) in a `w` x `h` picture and the corners' weights there.
fn raster(t: [[f32; 2]; 3], w: usize, h: usize, mut put: impl FnMut(usize, usize, [f32; 3])) {
    let lo = [t.iter().map(|p| p[0]).fold(f32::MAX, f32::min), t.iter().map(|p| p[1]).fold(f32::MAX, f32::min)];
    let hi = [t.iter().map(|p| p[0]).fold(f32::MIN, f32::max), t.iter().map(|p| p[1]).fold(f32::MIN, f32::max)];
    let edge = |a: [f32; 2], b: [f32; 2], p: [f32; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    let area = edge(t[0], t[1], t[2]);
    if area.abs() < 1e-9 {
        return;
    }
    for y in (lo[1].floor() as i64).max(0)..=(hi[1].ceil() as i64).min(h as i64 - 1) {
        for x in (lo[0].floor() as i64).max(0)..=(hi[0].ceil() as i64).min(w as i64 - 1) {
            let p = [x as f32 + 0.5, y as f32 + 0.5];
            let b = [edge(t[1], t[2], p) / area, edge(t[2], t[0], p) / area, edge(t[0], t[1], p) / area];
            if b.iter().all(|&v| v >= -0.01) {
                put(x as usize, y as usize, b);
            }
        }
    }
}

/// A model of a mod the livery goes on in place of the game's: the file without the livery, and the one to write.
#[derive(Deserialize)]
pub struct Own {
    pub from: PathBuf,
    pub out: PathBuf,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    /// per entry, the mod's own model (a converted car's); an entry that isn't here is the game's
    #[serde(default)]
    pub own: HashMap<String, Own>,
    /// the car's models, the most detailed first (`.../bogan_hi.zft`, `..._mid.zft`, `....zft`)
    pub entries: Vec<String>,
    /// the livery: one square picture of the five views, with alpha; or else made of `layers`
    #[serde(default)]
    pub picture: Option<PathBuf>,
    #[serde(default)]
    pub layers: Vec<Layer>,
    /// the pictures go on the windows' glass too, where they lie over it
    #[serde(default)]
    pub windows: bool,
    /// the store texture it goes into (16 hex digits), its size, and where its picture goes in the mod
    #[serde(default)]
    pub texture: String,
    #[serde(default = "default_size")]
    pub size: u32,
    #[serde(default)]
    pub texture_out: PathBuf,
}

fn default_size() -> u32 {
    1024
}
fn half() -> f32 {
    0.5
}
fn one() -> f32 {
    1.0
}
fn yes() -> bool {
    true
}
fn sides() -> String {
    "sides".into()
}

/// A picture laid on the car in one view, or on both sides (`sides`) or both ends (`ends`) at once.
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Layer {
    pub file: PathBuf,
    /// left, right, sides, top, front, back or ends; or sheet: painted on the layout (`template`), for all of the car at once
    #[serde(default = "sides")]
    pub view: String,
    /// where its middle is, across and down the car's box in the view, 0 to 1 (on the sides `x` counts from the nose)
    #[serde(default = "half")]
    pub x: f32,
    #[serde(default = "half")]
    pub y: f32,
    /// how wide it is, in metres
    #[serde(default = "one")]
    pub size: f32,
    /// turned clockwise, in degrees
    #[serde(default)]
    pub turn: f32,
    /// how much it shows, 0 to 1
    #[serde(default = "one")]
    pub strength: f32,
    #[serde(default)]
    pub mirror: bool,
    /// stretched over the whole of the car's box in the view
    #[serde(default)]
    pub cover: bool,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// of a sheet: where the paint's box of each view is on it, in shares of its width and height
    #[serde(default)]
    pub sheet: Vec<[f32; 4]>,
}

impl Layer {
    /// The views it goes into, with whether `x` runs from the other end there.
    fn views(&self) -> Result<Vec<(usize, bool)>> {
        Ok(match self.view.as_str() {
            "left" => vec![(0, false)],
            "right" => vec![(1, true)],
            "sides" => vec![(0, false), (1, true)],
            "top" => vec![(2, false)],
            "front" => vec![(3, false)],
            "back" => vec![(4, false)],
            "ends" => vec![(3, false), (4, false)],
            "sheet" => {
                ensure!(self.sheet.len() == VIEWS.len() && self.sheet.iter().all(|b| b[2] > b[0] && b[3] > b[1]), "a sheet needs the place of each view on it");
                (0..VIEWS.len()).map(|k| (k, false)).collect()
            }
            v => anyhow::bail!("a layer's view is left, right, sides, top, front, back, ends or sheet, not {v}"),
        })
    }
}

/// The livery's picture (`size` square) made of `layers`, the first at the bottom, each in its views' places only.
pub fn compose(f: &Frame, layers: &[Layer], size: u32) -> Result<image::RgbaImage> {
    let mut img = image::RgbaImage::from_pixel(size, size, image::Rgba([0, 0, 0, 0]));
    let s = size as f32;
    for layer in layers.iter().filter(|l| l.enabled && l.strength > 0.0) {
        let mut src = image::open(&layer.file).with_context(|| format!("reading {}", layer.file.display()))?.to_rgba8();
        let whole = layer.view == "sheet";
        if layer.mirror && !whole {
            src = image::imageops::flip_horizontal(&src);
        }
        let views = layer.views()?;
        // much larger than it is printed, its pixels are put together, or lines would break up
        if let Some(&(k, _)) = views.first() {
            let (scale, wide) = (f.fit(k).0 * s, f.extent(k)[0]);
            let share = if whole { layer.sheet[k][2] - layer.sheet[k][0] } else { 1.0 };
            let printed = if whole || layer.cover { wide * scale } else { layer.size * scale };
            let n = (src.width() as f32 * share / printed.max(1.0)).round() as u32;
            src = shrunk(src, n);
        }
        let (iw, ih) = (src.width() as f32, src.height() as f32);
        for (k, from_end) in views {
            let (scale, at) = f.fit(k);
            let e = f.extent(k);
            let car = [at[0] * s, at[1] * s, (at[0] + e[0] * scale) * s, (at[1] + e[1] * scale) * s];
            let place = VIEWS[k].1.map(|v| v * s);
            let x = if from_end { 1.0 - layer.x } else { layer.x };
            // the picture's place: its middle, its size in pixels, its turn
            let (mid, w, h) = if whole {
                let b = layer.sheet[k];
                let (w, h) = ((car[2] - car[0]) / (b[2] - b[0]), (car[3] - car[1]) / (b[3] - b[1]));
                ([car[0] + (0.5 - b[0]) * w, car[1] + (0.5 - b[1]) * h], w, h)
            } else if layer.cover {
                ([(car[0] + car[2]) / 2.0, (car[1] + car[3]) / 2.0], car[2] - car[0], car[3] - car[1])
            } else {
                let w = layer.size * scale * s;
                ([car[0] + x * (car[2] - car[0]), car[1] + layer.y * (car[3] - car[1])], w, w * ih / iw)
            };
            if !(w >= 1.0 && h >= 1.0) {
                continue;
            }
            let turn = if layer.cover || whole { 0.0 } else { layer.turn.to_radians() };
            let (sin, cos) = turn.sin_cos();
            let reach = (w * w + h * h).sqrt() / 2.0;
            let x0 = (mid[0] - reach).max(place[0]).max(0.0) as u32;
            let x1 = (mid[0] + reach).min(place[2]).min(s) as u32;
            let y0 = (mid[1] - reach).max(place[1]).max(0.0) as u32;
            let y1 = (mid[1] + reach).min(place[3]).min(s) as u32;
            // on a sheet the next view is beside this one
            let edge = |v: f32, d: f32| if whole { (v + d).max(0.0) as u32 } else if d < 0.0 { 0 } else { u32::MAX };
            let (x0, y0, x1, y1) = (x0.max(edge(car[0], -4.0)), y0.max(edge(car[1], -4.0)), x1.min(edge(car[2], 4.0)), y1.min(edge(car[3], 4.0)));
            for py in y0..y1 {
                for px in x0..x1 {
                    // back to the picture: turned the other way, then scaled
                    let (dx, dy) = (px as f32 + 0.5 - mid[0], py as f32 + 0.5 - mid[1]);
                    let (rx, ry) = (dx * cos + dy * sin, -dx * sin + dy * cos);
                    let (u, v) = ((rx / w + 0.5) * iw - 0.5, (ry / h + 0.5) * ih - 0.5);
                    if u < -0.5 || v < -0.5 || u > iw - 0.5 || v > ih - 0.5 {
                        continue;
                    }
                    let c = bilinear(&src, u, v);
                    let a = c[3] / 255.0 * layer.strength.min(1.0);
                    if a <= 0.0 {
                        continue;
                    }
                    let d = img.get_pixel_mut(px, py);
                    let da = d[3] as f32 / 255.0;
                    let oa = a + da * (1.0 - a);
                    for i in 0..3 {
                        d[i] = ((c[i] * a + d[i] as f32 * da * (1.0 - a)) / oa).round().clamp(0.0, 255.0) as u8;
                    }
                    d[3] = (oa * 255.0).round() as u8;
                }
            }
        }
    }
    Ok(img)
}

/// Has the clear part of a livery's square picture take the colours beside it, still clear (decor.rs `spill`): the game draws the
/// smaller copies of it from afar, and black came into the edges there.
pub(crate) fn edges(img: &mut image::RgbaImage) {
    let mut px: Vec<[u8; 4]> = img.pixels().map(|p| p.0).collect();
    crate::decor::spill(&mut px, img.width() as usize);
    img.pixels_mut().zip(px).for_each(|(p, c)| p.0 = c);
}

/// A picture with `n` by `n` of its pixels as one.
fn shrunk(src: image::RgbaImage, n: u32) -> image::RgbaImage {
    if n < 2 {
        return src;
    }
    let (w, h) = (src.width().div_ceil(n), src.height().div_ceil(n));
    image::RgbaImage::from_fn(w, h, |x, y| {
        let mut sum = [0u32; 4];
        for (px, py) in (0..n * n).map(|i| (x * n + i % n, y * n + i / n)) {
            let c = src.get_pixel(px.min(src.width() - 1), py.min(src.height() - 1)).0.map(u32::from);
            (0..3).for_each(|i| sum[i] += c[i] * c[3]);
            sum[3] += c[3];
        }
        let of = |v: u32, by: u32| ((v + by / 2) / by.max(1)) as u8;
        image::Rgba([of(sum[0], sum[3]), of(sum[1], sum[3]), of(sum[2], sum[3]), of(sum[3], n * n)])
    })
}

/// The layout of `guide` as a picture to paint a livery on: 4096 wide, clear but for the car.
pub fn template(guide: &Path, out: &Path) -> Result<Value> {
    let img = image::open(guide).with_context(|| format!("reading {}", guide.display()))?.to_rgba8();
    let (w, h) = (4096, (img.height() as f32 * 4096.0 / img.width() as f32).round() as u32);
    image::imageops::resize(&img, w, h, image::imageops::FilterType::CatmullRom).save(out).with_context(|| format!("writing {}", out.display()))?;
    Ok(json!({ "picture": out, "width": w, "height": h }))
}

fn bilinear(img: &image::RgbaImage, u: f32, v: f32) -> [f32; 4] {
    let (w, h) = (img.width() as i64, img.height() as i64);
    let (x0, y0) = (u.floor() as i64, v.floor() as i64);
    let (fx, fy) = (u - x0 as f32, v - y0 as f32);
    let px = |x: i64, y: i64| img.get_pixel(x.clamp(0, w - 1) as u32, y.clamp(0, h - 1) as u32).0.map(|c| c as f32);
    let (a, b, c, d) = (px(x0, y0), px(x0 + 1, y0), px(x0, y0 + 1), px(x0 + 1, y0 + 1));
    // colours weighted by alpha, so a clear pixel's colour does not bleed in
    let wts = [(1.0 - fx) * (1.0 - fy) * a[3], fx * (1.0 - fy) * b[3], (1.0 - fx) * fy * c[3], fx * fy * d[3]];
    let alpha = (1.0 - fx) * (1.0 - fy) * a[3] + fx * (1.0 - fy) * b[3] + (1.0 - fx) * fy * c[3] + fx * fy * d[3];
    let sum: f32 = wts.iter().sum();
    let mut out = [0.0, 0.0, 0.0, alpha];
    if sum > 0.0 {
        for i in 0..3 {
            out[i] = (a[i] * wts[0] + b[i] * wts[1] + c[i] * wts[2] + d[i] * wts[3]) / sum;
        }
    }
    out
}

/// The livery the plan's layers make (or its `picture`), laid over the car's `guide` (for the app's layout), and its own picture as
/// the build prints it to `picture`.
pub fn preview(plan: &Plan, guide: &Path, out: &Path, picture: Option<&Path>) -> Result<Value> {
    let read = |p: &Path| std::fs::read(p).with_context(|| format!("reading {}", p.display()));
    let l: Layout = serde_json::from_slice(&read(&guide.with_extension("json"))?).context("the guide's layout")?;
    let mut img = image::load_from_memory(&read(guide)?)?.to_rgba8();
    let mask = image::load_from_memory(&read(&guide.with_extension("mask.png"))?)?.to_rgba8();
    ensure!(img.dimensions() == (l.width, l.height) && mask.dimensions() == img.dimensions(), "the guide's files are not of one car");
    let livery = match &plan.picture {
        Some(p) => image::load_from_memory(&read(p)?)?.to_rgba8(),
        None => compose(&l.paint(), &plan.layers, plan.size)?,
    };
    let size = livery.width() as f32;
    let room = ROOM * l.scale / 2.0;
    for (k, v) in l.views.iter().enumerate() {
        let [x0, y0, x1, y1] = v.car;
        for y in (y0 - room).max(0.0) as u32..((y1 + room) as u32).min(l.height) {
            for x in (x0 - room).max(0.0) as u32..((x1 + room) as u32).min(l.width) {
                let Some(uv) = l.uv(k, x as f32 + 0.5, y as f32 + 0.5) else { continue };
                let c = bilinear(&livery, uv[0] * size - 0.5, uv[1] * size - 0.5);
                if c[3] <= 0.5 {
                    continue;
                }
                // only paint takes the livery: off it (glass, lights, wheels, beside the car) the picture is faint
                let m = mask.get_pixel(x, y);
                let on = m[0] as f32 / 255.0;
                let a = c[3] / 255.0 * (OFF_PAINT + (1.0 - OFF_PAINT) * on);
                let shade = to_screen(m[1] as f32 / 255.0);
                let d = img.get_pixel_mut(x, y);
                let da = d[3] as f32 / 255.0;
                let oa = a + da * (1.0 - a);
                for i in 0..3 {
                    d[i] = ((c[i] * shade * a + d[i] as f32 * da * (1.0 - a)) / oa).round().clamp(0.0, 255.0) as u8;
                }
                d[3] = (oa * 255.0).round() as u8;
            }
        }
    }
    for p in [Some(out), picture].into_iter().flatten().filter_map(Path::parent) {
        std::fs::create_dir_all(p)?;
    }
    img.save(out).with_context(|| format!("writing {}", out.display()))?;
    if let Some(p) = picture {
        livery.save(p).with_context(|| format!("writing {}", p.display()))?;
    }
    Ok(json!({ "preview": out, "picture": picture, "layout": l }))
}

/// A picture's coverage: which cells of a 256 x 256 grid hold anything (alpha over 8).
struct Cover {
    n: usize,
    cells: Vec<bool>,
}

impl Cover {
    fn of(img: &image::RgbaImage) -> Self {
        let n = 256;
        let mut cells = vec![false; n * n];
        let (w, h) = (img.width() as usize, img.height() as usize);
        for (x, y, p) in img.enumerate_pixels() {
            if p[3] > 8 {
                cells[(y as usize * n / h) * n + x as usize * n / w] = true;
            }
        }
        Cover { n, cells }
    }
    /// Whether anything is in the box about these UVs.
    fn any(&self, uv: &[[f32; 2]; 3]) -> bool {
        let n = self.n as f32;
        let cell = |v: f32| ((v * n).floor() as i64).clamp(0, self.n as i64 - 1) as usize;
        let (x0, x1) = (cell(uv.iter().map(|c| c[0]).fold(f32::MAX, f32::min)), cell(uv.iter().map(|c| c[0]).fold(f32::MIN, f32::max)));
        let (y0, y1) = (cell(uv.iter().map(|c| c[1]).fold(f32::MAX, f32::min)), cell(uv.iter().map(|c| c[1]).fold(f32::MIN, f32::max)));
        (y0..=y1).any(|y| (x0..=x1).any(|x| self.cells[y * self.n + x]))
    }
}

/// Writes a changed model (`before`: how long it was) to `at` with the names of the pictures it uses: those it had before (`uses`) that it
/// still names, and `picture`. Returns its size.
fn save(x: Model, uses: Vec<u64>, before: usize, picture: Option<u64>, at: &Path) -> Result<usize> {
    let old = x.virt;
    let (mut d, grown) = ms::open(ms::finish(x.d, old, before));
    // what the model used before and still does (a converted car's own livery is on the shader this one took)
    let virt = grown.unwrap_or(old);
    let still: Vec<u64> = uses.into_iter().filter(|u| Some(*u) != picture && d[..virt].chunks_exact(8).any(|c| c == u.to_le_bytes())).collect();
    for u in still.into_iter().chain(picture) {
        d.extend_from_slice(b"VCSDEP\0\0");
        d.extend_from_slice(&u.to_le_bytes());
    }
    d.extend_from_slice(b"VCSVIRT\0");
    d.extend_from_slice(&(virt as u64).to_le_bytes());
    std::fs::create_dir_all(at.parent().context("no folder to write to")?)?;
    std::fs::write(at, &d).with_context(|| format!("writing {}", at.display()))?;
    Ok(d.len())
}

/// Prints the plan's picture on the car: writes its models, with the livery in them, under `out` at their entry
/// paths, and the picture (at the texture's size, with the patch) to `texture_out`.
pub fn build(reader: &Reader, game: &Path, plan: &Plan, out: &Path) -> Result<Value> {
    ensure!(!plan.entries.is_empty(), "no models");
    let hash = u64::from_str_radix(&plan.texture, 16).context("the texture is 16 hex digits")?;
    ensure!(plan.texture_out.as_os_str().len() > 0, "no place for the picture (textureOut)");
    let from = |entry: &str| plan.own.get(entry).map(|o| o.from.as_path());
    let (first, _) = Model::open_from(reader, game, &plan.entries[0], from(&plan.entries[0]))?;
    let f = frame(&first)?;
    drop(first);
    let mut picture = match &plan.picture {
        Some(p) => {
            let picture = image::open(p).with_context(|| format!("reading {}", p.display()))?.to_rgba8();
            image::imageops::resize(&picture, plan.size, plan.size, image::imageops::FilterType::Lanczos3)
        }
        None => {
            ensure!(plan.layers.iter().any(|l| l.enabled), "the livery has no pictures");
            compose(&f, &plan.layers, plan.size)?
        }
    };
    let cover = Cover::of(&picture);
    {
        let s = plan.size as f32;
        let [u0, v0, u1, v1] = PATCH.map(|v| v * s);
        for y in v0 as u32..(v1 as u32).min(plan.size) {
            for x in u0 as u32..(u1 as u32).min(plan.size) {
                picture.put_pixel(x, y, image::Rgba(PATCH_COLOUR));
            }
        }
    }
    if let Some(p) = plan.texture_out.parent() {
        std::fs::create_dir_all(p)?;
    }
    edges(&mut picture);
    picture.save(&plan.texture_out).with_context(|| format!("writing {}", plan.texture_out.display()))?;
    let mut done = Vec::new();
    for (ei, entry) in plan.entries.iter().enumerate() {
        let (mut x, uses) = Model::open_from(reader, game, entry, from(entry))?;
        let before = x.d.len();
        let mut levels = Vec::new();
        // per level, the geometry of the livery's shader that takes the livery: one whose vertices name their bones (a
        // door's livery opens with the door), of the shader the fewest stock triangles use (they take the clear patch)
        let index_of = |level: usize, g: usize| x.l.models.iter().filter(|(lv, m)| *lv == level && m.drawable == 0).find_map(|(_, m)| m.geoms.iter().position(|&gg| gg == g).map(|i| m.shaders[i]));
        let mut chosen: Vec<Option<(usize, usize)>> = Vec::new();
        for level in 0..4 {
            let mut stock: HashMap<usize, usize> = HashMap::new();
            let mut candidates = Vec::new();
            for (g, _) in x.level(level).into_iter().filter(|g| g.1 == DECAL) {
                let (Some(si), Ok(m)) = (index_of(level, g), x.mesh(g)) else { continue };
                *stock.entry(si).or_default() += m.idx.len() / 3;
                let named = m.follows.is_none() && m.stream(20).is_some_and(|s| matches!(s.size, 1 | 2 | 4 | 8 | 16));
                candidates.push((g, si, named));
            }
            chosen.push(candidates.iter().max_by_key(|c| (c.2, std::cmp::Reverse(stock[&c.1]), std::cmp::Reverse(c.0))).map(|c| (c.0, c.1)));
        }
        let mut decal_shaders: Vec<usize> = chosen.iter().flatten().map(|c| c.1).collect();
        decal_shaders.sort_unstable();
        decal_shaders.dedup();
        for level in 0..4 {
            let geoms = x.level(level);
            if geoms.is_empty() {
                continue;
            }
            let Some((dg, shader_index)) = chosen[level] else {
                levels.push(json!({ "level": level, "note": "no geometry of the livery's shader: no livery at this distance" }));
                continue;
            };
            let meshes = meshes_of(&x, level)?;
            let mut d = meshes[&dg].clone();
            // the stock triangles of the livery's shaders: the clear patch
            let mut greyed = 0;
            for &(g, _) in geoms.iter().filter(|g| g.1 == DECAL) {
                if !index_of(level, g).is_some_and(|si| decal_shaders.contains(&si)) {
                    continue;
                }
                if g == dg {
                    for v in 0..d.pos.len() {
                        d.set_uv(v, PATCH_UV, 28..=29);
                    }
                    greyed += d.idx.len() / 3;
                } else {
                    let mut m = meshes[&g].clone();
                    for v in 0..m.pos.len() {
                        m.set_uv(v, PATCH_UV, 28..=29);
                    }
                    greyed += m.idx.len() / 3;
                    ms::write(&mut x.d, x.virt, x.l.buffers[g].g, &m).with_context(|| format!("{entry}, geometry {g}"))?;
                }
            }
            let template = 0usize;
            let lift = if ei == 0 && level == 0 { 0.004 } else { 0.012 };
            let from = d.pos.len();
            let mut made: HashMap<(usize, u32, usize), u32> = HashMap::new();
            let (mut added, mut skipped, mut hidden, mut retied) = (0usize, 0usize, 0usize, 0usize);
            let chassis = (0..x.bones.len()).find(|&b| x.bone_name(Some(b as u16)) == "chassis").unwrap_or(0) as u16;
            let tris = painted(&x, level, &meshes, plan.windows);
            let depth = Depth::of(&f, &in_views(&f, &tris, &meshes));
            for (g, t) in tris {
                let m = &meshes[&g];
                let p = t.map(|v| m.pos[v as usize]);
                let n = faces(m, t);
                let Some(k) = f.view_of(n) else { continue };
                let uv = p.map(|q| f.uv(k, q));
                if !cover.any(&uv) {
                    continue;
                }
                if !depth.sees(&f, k, &p) {
                    hidden += 1;
                    continue;
                }
                if d.pos.len() + 3 > ms::MAX_VERTICES || d.idx.len() / 3 + 1 > ms::MAX_TRIANGLES {
                    skipped += 1;
                    continue;
                }
                let mut tri = [0u32; 3];
                for c in 0..3 {
                    let v = t[c];
                    tri[c] = match made.get(&(g, v, k)) {
                        Some(&at) => at,
                        None => {
                            let normal = m.normal(v as usize).unwrap_or(n);
                            let place: [f32; 3] = std::array::from_fn(|i| p[c][i] + normal[i] * lift);
                            let at = d.push_copy(template, place);
                            let a = at as usize;
                            d.set_normal(a, normal);
                            d.set_uv(a, uv[c], 28..=29);
                            for (set, slot) in [(30usize, 30usize), (31, 31)] {
                                if let Some(w) = m.uv_at(v as usize, set) {
                                    d.set_uv(a, w, slot..=slot);
                                }
                            }
                            if let Some(b) = m.bone(v as usize) {
                                // a bone past what the mesh's numbers hold (futo_hi's are one byte, its doors' bones
                                // past 255): the vertex is numbered to the chassis and still goes with its own bone
                                // by stream 33 (`bind`)
                                if d.follows.is_none() && !d.tie(a, b) {
                                    ensure!(d.tie(a, chassis), "{entry}: bone {b} is past what the livery's mesh can name");
                                    retied += 1;
                                }
                                d.bind(a, b);
                            }
                            made.insert((g, v, k), at);
                            at
                        }
                    };
                }
                d.idx.extend(tri);
                added += 1;
            }
            let end = d.pos.len();
            d.remake_tangents(from..end);
            d.compact();
            ms::write(&mut x.d, x.virt, x.l.buffers[dg].g, &d).with_context(|| format!("{entry}, geometry {dg}"))?;
            levels.push(json!({ "level": level, "geometry": dg, "shader": shader_index, "added": added, "cleared": greyed, "skipped": skipped, "hidden": hidden, "retied": retied }));
        }
        if decal_shaders.is_empty() {
            done.push(json!({ "entry": entry, "levels": levels, "note": "no livery: the model has no geometry of the livery's shader" }));
            continue;
        }
        // the shader's picture parameters to the livery's texture
        let mut pointed = 0;
        for &si in &decal_shaders {
            pointed += point(&mut x.d, x.virt, si, hash).with_context(|| format!("{entry}: shader {si}"))?;
        }
        let l = crate::geometry_edit::layout(&x.d, x.virt)?;
        crate::geometry_edit::grow_bounds(&mut x.d, &l);
        let at = match plan.own.get(entry) {
            Some(o) => o.out.clone(),
            None => entry.split(['/', '\\']).fold(out.to_path_buf(), |p, s| p.join(s)),
        };
        let bytes = save(x, uses, before, Some(hash), &at)?;
        done.push(json!({ "entry": entry, "out": at, "levels": levels, "pictureSlots": pointed, "bytes": bytes }));
    }
    // the models that carry it: the game draws the most detailed one only right under the camera (lv10), the middle
    // one even 4 m away (lv9), so a livery on the first alone is hardly seen
    let printed: Vec<usize> = done.iter().enumerate().filter(|(_, e)| e.get("out").is_some()).map(|(i, _)| i).collect();
    if printed.is_empty() {
        let _ = std::fs::remove_file(&plan.texture_out);
        bail!("this car has no part a livery can be printed on (none of its models uses the stickers' shader)");
    }
    let reach = if printed.iter().any(|&i| i > 0) { "middle" } else { "close" };
    Ok(json!({ "entries": done, "texture": plan.texture, "picture": plan.texture_out, "views": views_json(&f), "reach": reach }))
}

/// The UV set the shops' liveries are laid out in: every outer panel has a place of its own there.
const WRAP_UV: usize = 30;
/// How far a wrap's colours reach past the panels' edges, in texels of 2048: the smaller copies of a picture mix neighbours.
const BLEED: usize = 12;

/// A mask's red where the picture shows and where the car's paint does, and its green and blue. The game reads a mask as plain
/// numbers; the mod's texture is an sRGB one, so these are what comes out as 255, 128, 128 and 8 (the first design).
const WRAP_ON: f32 = 255.0;
const WRAP_OFF: f32 = 128.0;
const WRAP_GB: [f32; 2] = [128.0, 8.0];

fn mask_of(cover: f32) -> image::Rgba<u8> {
    let put = |v: f32| (to_screen(v / 255.0) * 255.0).round().clamp(0.0, 255.0) as u8;
    image::Rgba([put(WRAP_OFF + (WRAP_ON - WRAP_OFF) * cover), put(WRAP_GB[0]), put(WRAP_GB[1]), 255])
}

/// The plan's pictures as a shop's livery has them: a picture in the car's own livery layout (`WRAP_UV`), and the mask of where it
/// shows. The models stay as they are: the look of the car's that names the two shows them.
pub fn wrap(reader: &Reader, game: &Path, plan: &Plan, picture: &Path, mask: &Path) -> Result<Value> {
    ensure!(plan.layers.iter().any(|l| l.enabled), "the livery has no pictures");
    let entry = plan.entries.first().context("no models")?;
    if !plan.own.is_empty() {
        return wrap_own(reader, game, plan, picture, mask);
    }
    let (x, _) = Model::open_from(reader, game, entry, None)?;
    let (f, meshes) = (frame(&x)?, meshes_of(&x, 0)?);
    // twice as fine as the texture, as a view's place in it is about as large as the panel's in the layout
    let views = compose(&f, &plan.layers, plan.size * 2)?;
    let tris = painted(&x, 0, &meshes, false);
    let w = Wrap::of(&f, &tris, &meshes, plan.size as usize);
    ensure!(w.panels > 0, "this car's paint has no livery layout, so the shops' liveries are not on it");
    let (img, on, shown) = w.print(&f, &views);
    ensure!(shown > 0, "none of the pictures is on the car's paint");
    for (p, i) in [(picture, &img), (mask, &on)] {
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        i.save(p).with_context(|| format!("writing {}", p.display()))?;
    }
    Ok(json!({ "picture": picture, "mask": mask, "panels": w.panels, "shown": shown, "shared": w.shared }))
}

/// The same for a converted car, whose paint is in no layout: its models get one, the livery's own five views (`in_paint`), so the
/// picture is the views' as it is.
fn wrap_own(reader: &Reader, game: &Path, plan: &Plan, picture: &Path, mask: &Path) -> Result<Value> {
    let from = |entry: &str| plan.own.get(entry).map(|o| o.from.as_path());
    let f = frame(&Model::open_from(reader, game, &plan.entries[0], from(&plan.entries[0]))?.0)?;
    let views = compose(&f, &plan.layers, plan.size)?;
    let shown = views.pixels().filter(|p| p[3] > 127).count();
    ensure!(shown > 0, "none of the pictures is on the car's paint");
    let texels = views.pixels().map(|p| Some(p.0.map(|c| c as f32))).collect();
    let (img, on) = print(texels, plan.size as usize);
    let (mut ready, mut on_paint) = (Vec::new(), 0);
    let entries = || plan.entries.iter().filter_map(|e| Some((e, plan.own.get(e)?)));
    for (entry, own) in entries() {
        let (mut x, uses) = Model::open_from(reader, game, entry, Some(&own.from))?;
        let before = x.d.len();
        let levels = in_paint(&mut x, &f).with_context(|| entry.clone())?;
        on_paint += levels.iter().map(|l| l["added"].as_u64().unwrap_or(0)).sum::<u64>();
        ready.push((x, uses, before, levels));
    }
    // nothing of the mod changes until it is sure to work
    ensure!(on_paint > 0, "the car's paint has no place for a livery");
    for (p, i) in [(picture, &img), (mask, &on)] {
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        i.save(p).with_context(|| format!("writing {}", p.display()))?;
    }
    let mut done = Vec::new();
    for ((entry, own), (x, uses, before, levels)) in entries().zip(ready) {
        let bytes = save(x, uses, before, None, &own.out)?;
        done.push(json!({ "entry": entry, "out": own.out, "levels": levels, "bytes": bytes }));
    }
    Ok(json!({ "picture": picture, "mask": mask, "panels": (plan.size as usize).pow(2), "shown": shown, "shared": 0.0, "entries": done, "added": on_paint }))
}

/// The number of a point of paint whose livery a shop's look prints (the last byte of stream 25), and of one that takes none.
const ON_ZONE: u8 = 0;
const NO_ZONE: u8 = 63;

/// Lays a converted car's paint out for a shop's livery at every distance: each painted triangle that one of the five views sees gets that
/// view's place on UV set 30, and the number that takes a livery; the rest of the paint takes none. Where two views meet the corners are doubled.
fn in_paint(x: &mut Model, f: &Frame) -> Result<Vec<Value>> {
    let mut levels = Vec::new();
    for level in 0..4 {
        let meshes = meshes_of(x, level)?;
        let tris = painted(x, level, &meshes, false);
        if tris.is_empty() {
            continue;
        }
        let depth = Depth::of(f, &in_views(f, &tris, &meshes));
        let mut views: HashMap<usize, HashMap<[u32; 3], Option<usize>>> = HashMap::new();
        let mut hidden = 0;
        for (g, t) in &tris {
            let m = &meshes[g];
            let on = views.entry(*g).or_default();
            let k = f.view_of(faces(m, *t));
            let seen = k.filter(|&k| depth.sees(f, k, &t.map(|v| m.pos[v as usize])));
            hidden += (k.is_some() && seen.is_none()) as usize;
            on.insert(*t, seen);
        }
        let (mut added, mut skipped) = (0, 0);
        for (g, on) in views {
            let mut m = meshes[&g].clone();
            if m.uv_at(0, WRAP_UV).is_none() || !m.streams.iter().any(|s| s.slot == 25 && s.size == 4) {
                skipped += on.len();
                continue;
            }
            let print = lay_views(&mut m, &on);
            for (v, k) in print.at.iter().enumerate() {
                let Some(k) = k else { continue };
                if let Some(k) = k {
                    let uv = f.uv(*k, m.pos[v]);
                    m.set_uv(v, uv, WRAP_UV..=WRAP_UV);
                }
                if let Some(s) = m.streams.iter_mut().find(|s| s.slot == 25 && s.size == 4) {
                    s.data[4 * v + 3] = if k.is_some() { ON_ZONE } else { NO_ZONE };
                }
            }
            (added, skipped) = (added + print.added, skipped + print.skipped);
            ms::write(&mut x.d, x.virt, x.l.buffers[g].g, &m).with_context(|| format!("geometry {g}"))?;
        }
        levels.push(json!({ "level": level, "added": added, "skipped": skipped, "hidden": hidden }));
    }
    Ok(levels)
}

/// What a point of a mesh is for: no paint, paint that no view sees, or a view's paint.
type On = Option<Option<usize>>;

struct Laid {
    at: Vec<On>,
    added: usize,
    skipped: usize,
}

/// Gives the paint of each view (`on`: the painted triangles) corners of its own in `m`: a point that two of them share is doubled.
fn lay_views(m: &mut Mesh, on: &HashMap<[u32; 3], Option<usize>>) -> Laid {
    let mut at: Vec<Option<On>> = vec![None; m.pos.len()];
    let mut more: HashMap<(u32, On), u32> = HashMap::new();
    let (mut added, mut skipped) = (0, 0);
    let mut idx = std::mem::take(&mut m.idx);
    for t in idx.chunks_exact_mut(3) {
        let way: On = on.get(&[t[0], t[1], t[2]]).copied();
        let new = t.iter().filter(|&&v| at[v as usize].is_some_and(|a| a != way) && !more.contains_key(&(v, way))).count();
        if m.pos.len() + new > ms::MAX_VERTICES {
            // no room: it goes as its corners do
            skipped += way.flatten().is_some() as usize;
            for v in t {
                at[*v as usize].get_or_insert(way);
            }
            continue;
        }
        added += way.flatten().is_some() as usize;
        for v in t {
            match at[*v as usize] {
                None => at[*v as usize] = Some(way),
                Some(a) if a == way => {}
                _ => {
                    *v = *more.entry((*v, way)).or_insert_with(|| {
                        at.push(Some(way));
                        m.push_copy(*v as usize, m.pos[*v as usize])
                    })
                }
            }
        }
    }
    m.idx = idx;
    Laid { at: at.into_iter().map(Option::flatten).collect(), added, skipped }
}

/// Where on the car each texel of its livery layout is.
struct Wrap {
    n: usize,
    /// the view that prints it and its place on the car
    at: Vec<Option<(u8, [f32; 3])>>,
    /// how many texels are on a panel, and the share of them that a second panel elsewhere on the car has too
    panels: usize,
    shared: f32,
}

impl Wrap {
    fn of(f: &Frame, tris: &[(usize, [u32; 3])], meshes: &HashMap<usize, Mesh>, n: usize) -> Self {
        let mut at: Vec<Option<(u8, [f32; 3])>> = vec![None; n * n];
        let mut twice = vec![false; n * n];
        let depth = Depth::of(f, &in_views(f, tris, meshes));
        // what is seen first; then what is behind that (under a wing, in a shut line), where the layout is still free
        for seen in [true, false] {
            for (g, t) in tris {
                let m = &meshes[g];
                let p = t.map(|v| m.pos[v as usize]);
                let normal = ms::unit(ms::cross(sub(p[1], p[0]), sub(p[2], p[0])));
                let Some(k) = f.view_of(normal) else { continue };
                if depth.sees(f, k, &p) != seen {
                    continue;
                }
                let [Some(a), Some(b), Some(c)] = t.map(|v| m.uv_at(v as usize, WRAP_UV)) else { continue };
                raster([a, b, c].map(|u| [u[0] * n as f32, u[1] * n as f32]), n, n, |x, y, w| {
                    let q: [f32; 3] = std::array::from_fn(|i| w[0] * p[0][i] + w[1] * p[1][i] + w[2] * p[2][i]);
                    let i = y * n + x;
                    match at[i] {
                        None => at[i] = Some((k as u8, q)),
                        Some((_, o)) if seen && (0..3).map(|j| (o[j] - q[j]).powi(2)).sum::<f32>() > 0.15 * 0.15 => twice[i] = true,
                        _ => {}
                    }
                });
            }
        }
        let panels = at.iter().flatten().count();
        Wrap { n, at, panels, shared: twice.iter().filter(|t| **t).count() as f32 / panels.max(1) as f32 }
    }

    /// The five views' picture `views` in this layout, its mask, and how many texels show some of it.
    fn print(&self, f: &Frame, views: &image::RgbaImage) -> (image::RgbaImage, image::RgbaImage, usize) {
        let (n, s) = (self.n, views.width() as f32);
        let mut texels: Vec<Option<[f32; 4]>> = self
            .at
            .iter()
            .map(|a| {
                let (k, p) = (*a)?;
                let uv = f.uv(k as usize, p);
                Some(bilinear(views, uv[0] * s - 0.5, uv[1] * s - 0.5))
            })
            .collect();
        let shown = texels.iter().flatten().filter(|c| c[3] > 127.0).count();
        // past the edges of the panels: what is next to them
        spread(&mut texels, n, (BLEED * n / 2048).max(2));
        let (img, mask) = print(texels, n);
        (img, mask, shown)
    }
}

/// A livery the tuning shops sell, as `vicerpf liveries` lists it: its masks, its picture and the colours of its designs. A mask's blue is
/// which design a texel is of (8 is the first, steps of 16), green which of the design's three tones (0, 128, 255) and red over 128 how much
/// of the picture shows. The first mask's designs are the low 16 bits of the values, the second's the high 16.
#[derive(Deserialize)]
pub struct Look {
    masks: [String; 2],
    picture: String,
    /// the look's values, as the data has them
    was: HashMap<String, String>,
    /// the tones of the 32 designs, as RRGGBB
    tones: [Vec<Option<String>>; 3],
}

/// The designs that are the car's own paint, that take the picture, and that have three tones.
const OWN_PAINT: &str = "3B97F9DA";
const TAKES_PICTURE: &str = "0CA3D8DD";
const THREE_TONES: &str = "75C34D79";
/// The mask that shows nothing of its half.
const NO_MASK: u64 = 0x790e_7ae7_4f99_8cd9;
/// Masks that are in none of the loose stores, on 96 liveries whose picture is made for the whole car: taken for af7fe166c575ae7a, which
/// has the picture everywhere.
const WHOLE_MASKS: [u64; 2] = [0x7b5f_912e_1535_d135, 0x4799_b570_ed6d_c8de];

/// What a texel of a mask shows of a livery's half, with how much; none for the car's own paint.
struct Half {
    paint: u16,
    pictured: u16,
    toned: u16,
    tones: [[Option<[f32; 3]>; 3]; 16],
}

impl Half {
    fn of(look: &Look, second: bool) -> Self {
        let bits = |name: &str| (look.was.get(name).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0) >> if second { 16 } else { 0 }) as u16;
        let tone = |t: usize, z: usize| -> Option<[f32; 3]> {
            let c = u32::from_str_radix(look.tones[t].get(z + if second { 16 } else { 0 })?.as_ref()?, 16).ok()?;
            Some([(c >> 16 & 255) as f32, (c >> 8 & 255) as f32, (c & 255) as f32])
        };
        Half { paint: bits(OWN_PAINT), pictured: bits(TAKES_PICTURE), toned: bits(THREE_TONES), tones: std::array::from_fn(|z| std::array::from_fn(|t| tone(t, z))) }
    }
    /// The colour and how much of it covers what is under it, 0 to 1.
    fn at(&self, mask: [u8; 4], picture: Option<[f32; 3]>) -> Option<([f32; 3], f32)> {
        // off the panels a mask is black
        if mask[0] < 100 {
            return None;
        }
        let z = ((mask[2] as f32 - 8.0) / 16.0).round().clamp(0.0, 15.0) as usize;
        let on = |bits: u16| bits >> z & 1 == 1;
        let colour = if on(self.paint) {
            None
        } else if on(self.toned) {
            let g = mask[1] as f32;
            let (a, b, by) = if g < 128.0 { (0, 1, g / 128.0) } else { (1, 2, (g - 128.0) / 127.0) };
            let [a, b] = [a, b].map(|t| self.tones[z][t]);
            a.zip(b).map(|(a, b)| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * by)).or(a).or(b)
        } else {
            self.tones[z][0]
        };
        let shows = if on(self.pictured) { ((mask[0] as f32 - 128.0) / 127.0).clamp(0.0, 1.0) } else { 0.0 };
        match (colour, picture.filter(|_| shows > 0.0)) {
            (Some(c), Some(p)) => Some((std::array::from_fn(|i| c[i] + (p[i] - c[i]) * shows), 1.0)),
            (None, Some(p)) => Some((p, shows)),
            (c, None) => c.map(|c| (c, 1.0)),
        }
    }
}

/// A texture of the game's stores as a picture.
fn stored(game: &Path, hash: u64) -> Result<Option<image::RgbaImage>> {
    let Some((store, t)) = sixng_core::ttpf::global(game).get(hash) else { return Ok(None) };
    let (rgba, w, h) = sixng_core::ttpf::decode_rgba(t, &store.data(t)?, 0)?;
    Ok(image::RgbaImage::from_raw(w, h, rgba))
}

/// A shop's livery in the car's livery layout (`WRAP_UV`), clear where the car's paint shows. A design goes over a picture.
fn laid(game: &Path, look: &Look) -> Result<image::RgbaImage> {
    let hash = |s: &str| u64::from_str_radix(s, 16).ok().filter(|h| *h != 0);
    let picture = hash(&look.picture).map(|h| stored(game, h)).transpose()?.flatten();
    let mut halves = Vec::new();
    for (k, m) in look.masks.iter().enumerate() {
        let Some(m) = hash(m).filter(|m| *m != NO_MASK) else { continue };
        let whole = || WHOLE_MASKS.contains(&m).then(|| image::RgbaImage::from_pixel(1, 1, image::Rgba([255, 128, 8, 255])));
        if let Some(img) = stored(game, m)?.or_else(whole) {
            halves.push((img, Half::of(look, k == 1)));
        }
    }
    ensure!(!halves.is_empty(), "the livery's pictures are in none of the game's texture stores");
    // the plain masks are a few texels square, the picture is as fine as it goes
    let w = halves.iter().map(|h| h.0.width()).chain(picture.iter().map(|p| p.width())).max().unwrap_or(4);
    let h = halves.iter().map(|h| h.0.height()).chain(picture.iter().map(|p| p.height())).max().unwrap_or(4);
    Ok(image::RgbaImage::from_fn(w, h, |x, y| {
        let of = |p: &image::RgbaImage| p.get_pixel(x * p.width() / w, y * p.height() / h).0;
        let pic = picture.as_ref().map(|p| { let c = of(p); [c[0] as f32, c[1] as f32, c[2] as f32] });
        let (mut c, mut a) = ([0f32; 3], 0f32);
        for (top, by) in halves.iter().filter_map(|(m, half)| half.at(of(m), pic)) {
            let all = by + a * (1.0 - by);
            c = std::array::from_fn(|i| (top[i] * by + c[i] * a * (1.0 - by)) / all.max(1e-6));
            a = all;
        }
        image::Rgba([c[0].round() as u8, c[1].round() as u8, c[2].round() as u8, (a * 255.0).round() as u8])
    }))
}

/// How large the five views' picture of a shop's livery is made.
const SHOP: usize = 4096;

/// A livery the shops sell as the game has it, in the picture of the five views, for the app to show on the car (`preview`, the skin).
pub fn shop(reader: &Reader, game: &Path, entry: &str, look: &Look, out: &Path) -> Result<Value> {
    let img = laid(game, look)?;
    let (x, _) = Model::open_from(reader, game, entry, None)?;
    let (f, meshes) = (frame(&x)?, meshes_of(&x, 0)?);
    let (cells, panels) = shop_views(&f, &painted(&x, 0, &meshes, false), &meshes, &img, SHOP);
    ensure!(panels > 0, "this car's paint has no livery layout, so the shops' liveries are not on it");
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let shown = cells.pixels().filter(|p| p[3] > 127).count();
    cells.save(out).with_context(|| format!("writing {}", out.display()))?;
    Ok(json!({ "picture": out, "panels": panels, "shown": shown }))
}

/// The livery `img` (in the car's livery layout) in the five views' picture, `n` square, and how many of its pixels are on a panel.
fn shop_views(f: &Frame, tris: &[(usize, [u32; 3])], meshes: &HashMap<usize, Mesh>, img: &image::RgbaImage, n: usize) -> (image::RgbaImage, usize) {
    let (w, h, s) = (img.width() as f32, img.height() as f32, n as f32);
    let mut near = vec![f32::MIN; n * n];
    let mut cells: Vec<Option<[f32; 4]>> = vec![None; n * n];
    for (g, t) in tris {
        let m = &meshes[g];
        let p = t.map(|v| m.pos[v as usize]);
        let Some(k) = f.view_of(faces(m, *t)) else { continue };
        let [Some(a), Some(b), Some(c)] = t.map(|v| m.uv_at(v as usize, WRAP_UV)) else { continue };
        let z = p.map(|q| f.toward(k, q));
        raster(p.map(|q| f.uv(k, q)).map(|c| [c[0] * s, c[1] * s]), n, n, |x, y, by| {
            let d = z[0] * by[0] + z[1] * by[1] + z[2] * by[2];
            if d <= near[y * n + x] {
                return;
            }
            near[y * n + x] = d;
            let uv: [f32; 2] = std::array::from_fn(|i| a[i] * by[0] + b[i] * by[1] + c[i] * by[2]);
            cells[y * n + x] = Some(bilinear(img, uv[0] * w - 0.5, uv[1] * h - 0.5));
        });
    }
    let panels = cells.iter().flatten().count();
    // past the panels' edges: what is next to them, or the paint would come into them
    spread(&mut cells, n, 4);
    let img = image::RgbaImage::from_fn(n as u32, n as u32, |x, y| image::Rgba(cells[y as usize * n + x as usize].unwrap_or([0.0; 4]).map(|v| v.round() as u8)));
    (img, panels)
}

/// The picture and the mask of a shop's livery whose layout (`n` square) has `texels` on it.
fn print(texels: Vec<Option<[f32; 4]>>, n: usize) -> (image::RgbaImage, image::RgbaImage) {
    let mask = image::RgbaImage::from_fn(n as u32, n as u32, |x, y| mask_of(texels[y as usize * n + x as usize].map_or(0.0, |c| c[3] / 255.0)));
    // the colour where nothing shows: that of the picture beside it, or its edge would be dark
    let mut colours: Vec<Option<[f32; 4]>> = texels.into_iter().map(|c| c.filter(|c| c[3] > 0.5)).collect();
    spread(&mut colours, n, (BLEED * n / 2048).max(2));
    let img = image::RgbaImage::from_fn(n as u32, n as u32, |x, y| {
        let c = colours[y as usize * n + x as usize].unwrap_or([0.0; 4]);
        image::Rgba([c[0].round() as u8, c[1].round() as u8, c[2].round() as u8, 255])
    });
    (img, mask)
}

/// Gives the empty cells beside full ones the mean of those, `by` times.
fn spread(cells: &mut [Option<[f32; 4]>], n: usize, by: usize) {
    let beside = |i: usize| {
        let (x, y) = (i % n, i / n);
        [(x > 0).then(|| i - 1), (x + 1 < n).then(|| i + 1), (y > 0).then(|| i - n), (y + 1 < n).then(|| i + n)].into_iter().flatten()
    };
    let mut edge: Vec<usize> = (0..n * n).filter(|&i| cells[i].is_none() && beside(i).any(|j| cells[j].is_some())).collect();
    for _ in 0..by {
        let made: Vec<(usize, [f32; 4])> = edge
            .iter()
            .map(|&i| {
                let of: Vec<[f32; 4]> = beside(i).filter_map(|j| cells[j]).collect();
                (i, std::array::from_fn(|k| of.iter().map(|c| c[k]).sum::<f32>() / of.len() as f32))
            })
            .collect();
        for &(i, c) in &made {
            cells[i] = Some(c);
        }
        let mut next: Vec<usize> = made.iter().flat_map(|(i, _)| beside(*i)).filter(|&j| cells[j].is_none()).collect();
        next.sort_unstable();
        next.dedup();
        edge = next;
    }
}

/// Points the picture parameters of shader `index` of the drawable's group at texture `hash`. A shader's texture
/// entry: its parameter slots at +0x10, each to its texture at +0x30, which holds the hash at +8 (as map.rs
/// `set_diffuse`); every slot of a vehicle's shaders has a texture of its own (bogan_hi), so no other shader changes.
pub(crate) fn point(d: &mut [u8], virt: usize, index: usize, hash: u64) -> Result<usize> {
    let r = sixng_core::resource::Resource { sys: d[..virt].to_vec(), gfx: Vec::new(), gfx_base: 0 };
    let shaders = sixng_core::drawable::find_shaders(&r);
    let s = shaders.get(index).context("no such shader")?;
    ensure!(u32::from_str_radix(&s.name_hash, 16).ok() == Some(DECAL), "shader {index} is {}, not the livery's", s.name_hash);
    let ptr = |o: usize| -> Option<usize> {
        let p = u64::from_le_bytes(d.get(o..o + 8)?.try_into().ok()?);
        (0x5000_0000..0x5000_0000 + virt as u64).contains(&p).then(|| (p - 0x5000_0000) as usize)
    };
    let mut at = Vec::new();
    for t in s.textures.iter().filter(|t| PICTURE_PARAMS.contains(&t.param_hash.as_str())) {
        if let Some(x) = ptr(s.record_off as usize + 0x10).and_then(|a| ptr(a + 8 * t.param)).and_then(|t| ptr(t + 0x30)) {
            at.push(x);
        }
    }
    ensure!(!at.is_empty(), "the shader has none of the picture's parameters");
    let bumps: Vec<usize> = s
        .textures
        .iter()
        .filter(|t| t.param_hash == BUMP_PARAM)
        .filter_map(|t| ptr(s.record_off as usize + 0x10).and_then(|a| ptr(a + 8 * t.param)).and_then(|t| ptr(t + 0x30)))
        .collect();
    for &x in &at {
        d[x + 8..x + 16].copy_from_slice(&hash.to_le_bytes());
    }
    for x in bumps {
        d[x + 8..x + 16].copy_from_slice(&PLAIN_BUMP.to_le_bytes());
    }
    Ok(at.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn car() -> Frame {
        Frame { front: 1.0, min: [-1.0, -2.4, 0.0], max: [1.0, 2.4, 1.4] }
    }

    #[test]
    fn a_layer_on_the_sides_is_at_the_same_place_along_the_car_on_both() {
        let dir = std::env::temp_dir().join(format!("vcs-livery-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let red = dir.join("red.png");
        image::RgbaImage::from_pixel(8, 4, image::Rgba([255, 0, 0, 255])).save(&red).unwrap();
        let f = car();
        // 1 m wide, a quarter of the way from the nose, at half strength
        let layer = Layer { file: red.clone(), view: "sides".into(), x: 0.25, y: 0.5, size: 1.0, turn: 0.0, strength: 0.5, mirror: false, cover: false, enabled: true, sheet: Vec::new() };
        let img = compose(&f, &[layer], 1024).unwrap();
        // on the left the nose is on the left, on the right on the right
        let nose_quarter = f.uv(0, [-1.0, 2.4 - 0.25 * 4.8, 0.7]);
        let other_side = f.uv(1, [1.0, 2.4 - 0.25 * 4.8, 0.7]);
        for uv in [nose_quarter, other_side] {
            let p = img.get_pixel((uv[0] * 1024.0) as u32, (uv[1] * 1024.0) as u32);
            assert_eq!(p[0], 255);
            assert!((126..=129).contains(&p[3]), "half strength: {p:?}");
        }
        // nothing in the other views, nor anywhere far from it
        let top = f.uv(2, [0.0, 2.4 - 0.25 * 4.8, 1.4]);
        assert_eq!(img.get_pixel((top[0] * 1024.0) as u32, (top[1] * 1024.0) as u32)[3], 0);
        let tail = f.uv(0, [-1.0, -2.3, 0.7]);
        assert_eq!(img.get_pixel((tail[0] * 1024.0) as u32, (tail[1] * 1024.0) as u32)[3], 0);
        // a cover fills the car's box in its view and no further
        let cover = Layer { file: red, view: "top".into(), x: 0.5, y: 0.5, size: 1.0, turn: 30.0, strength: 1.0, mirror: false, cover: true, enabled: true, sheet: Vec::new() };
        let img = compose(&f, &[cover], 1024).unwrap();
        let mid = f.uv(2, [0.0, 0.0, 1.4]);
        assert_eq!(img.get_pixel((mid[0] * 1024.0) as u32, (mid[1] * 1024.0) as u32)[3], 255);
        let side = f.uv(0, [-1.0, 0.0, 0.7]);
        assert_eq!(img.get_pixel((side[0] * 1024.0) as u32, (side[1] * 1024.0) as u32)[3], 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A picture painted on the layout goes to each view's place, and a view takes nothing of the next one.
    #[test]
    fn a_sheet_covers_every_view() {
        let f = car();
        let l = Layout::of(&f, [-1.05, -2.5, -0.1], [1.05, 2.45, 1.4]);
        let (w, h) = (l.width * 2, l.height * 2);
        let colours = [[250, 0, 0, 255], [0, 250, 0, 255], [0, 0, 250, 255], [250, 250, 0, 255], [0, 250, 250, 255]];
        let sheet = image::RgbaImage::from_fn(w, h, |x, y| {
            let on = |b: &[f32; 4]| (b[0] * 2.0..b[2] * 2.0).contains(&(x as f32)) && (b[1] * 2.0..b[3] * 2.0).contains(&(y as f32));
            l.views.iter().position(|v| on(&v.car)).map_or(image::Rgba([0; 4]), |k| image::Rgba(colours[k]))
        });
        let file = std::env::temp_dir().join(format!("vcs-livery-sheet-{}.png", std::process::id()));
        sheet.save(&file).unwrap();
        let boxes = l.views.iter().map(|v| [v.paint[0] / l.width as f32, v.paint[1] / l.height as f32, v.paint[2] / l.width as f32, v.paint[3] / l.height as f32]).collect();
        let layer = Layer { file: file.clone(), view: "sheet".into(), x: 0.5, y: 0.5, size: 1.0, turn: 0.0, strength: 1.0, mirror: true, cover: false, enabled: true, sheet: boxes };
        let img = compose(&f, &[layer], 1024).unwrap();
        std::fs::remove_file(&file).ok();
        // near both far corners of the paint in each view
        for (k, (a, b)) in [([-1.0, 2.35, 1.35], [-1.0, -2.35, 0.05]), ([1.0, 2.35, 1.35], [1.0, -2.35, 0.05]), ([-0.95, 2.35, 1.4], [0.95, -2.35, 1.4]), ([-0.95, 2.4, 1.35], [0.95, 2.4, 0.05]), ([-0.95, -2.4, 1.35], [0.95, -2.4, 0.05])].into_iter().enumerate() {
            for p in [a, b] {
                let uv = f.uv(k, p);
                assert_eq!(img.get_pixel((uv[0] * 1024.0) as u32, (uv[1] * 1024.0) as u32).0, colours[k], "view {k}");
            }
        }
        // where a point of the paint is on the layout is where its box says
        let at = l.at(0, [-1.0, 2.4, 1.4]);
        assert!((at[0] - l.views[0].paint[0]).abs() < 0.1 && (at[1] - l.views[0].paint[1]).abs() < 0.1);
    }

    #[test]
    fn the_layout_stays_for_a_lower_car() {
        assert_eq!((beyond(0.13, true), beyond(0.10, true), beyond(-0.02, false)), (0.35, 0.35, 0.1));
        assert!((beyond(0.36, true) - 0.55).abs() < 1e-5 && (beyond(0.45, false) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn each_side_is_seen_from_its_own_view() {
        let f = car();
        assert_eq!(f.view_of([-1.0, 0.0, 0.0]), Some(0));
        assert_eq!(f.view_of([1.0, 0.0, 0.0]), Some(1));
        assert_eq!(f.view_of([0.0, 0.0, 1.0]), Some(2));
        assert_eq!(f.view_of([0.0, 1.0, 0.0]), Some(3));
        assert_eq!(f.view_of([0.0, -1.0, 0.0]), Some(4));
        assert_eq!(f.view_of([0.0, 0.0, -1.0]), None);
        // a car facing -y: its right is -x
        let g = Frame { front: -1.0, ..f };
        assert_eq!(g.view_of([-1.0, 0.0, 0.0]), Some(1));
        assert_eq!(g.view_of([0.0, -1.0, 0.0]), Some(3));
    }

    #[test]
    fn views_keep_their_places_and_read_the_right_way() {
        let f = car();
        for k in 0..5 {
            let [u0, v0, u1, v1] = VIEWS[k].1;
            for p in [[-1.0, -2.4, 0.0], [1.0, 2.4, 1.4], [0.3, 0.5, 0.7]] {
                let uv = f.uv(k, p);
                assert!(uv[0] >= u0 && uv[0] <= u1 && uv[1] >= v0 && uv[1] <= v1, "view {k}: {uv:?}");
            }
        }
        // from the left the front is on the left; from the right, on the right; the roof is up in both
        let (nose, tail, roof) = ([-1.0, 2.4, 0.5], [-1.0, -2.4, 0.5], [-1.0, 0.0, 1.4]);
        assert!(f.uv(0, nose)[0] < f.uv(0, tail)[0]);
        assert!(f.uv(1, nose)[0] > f.uv(1, tail)[0]);
        assert!(f.uv(0, roof)[1] < f.uv(0, nose)[1]);
        // one scale across and down: a metre is as long either way
        let a = f.uv(0, [-1.0, 0.0, 0.0]);
        let b = f.uv(0, [-1.0, 1.0, 0.0]);
        let c = f.uv(0, [-1.0, 0.0, 1.0]);
        assert!(((a[0] - b[0]).abs() - (a[1] - c[1]).abs()).abs() < 1e-5);
        // the patch is below every view
        assert!(VIEWS.iter().all(|v| v.1[3] <= PATCH[1]));
    }

    /// The pictures go where the panels are in the shops' layout, a little past their edges, and the paint shows elsewhere.
    /// A design's tone comes from the mask's green, the picture from its red, and a design that is the car's paint is clear.
    #[test]
    fn a_shops_livery_has_its_designs_colours() {
        let values = [(OWN_PAINT, 0x0002_0000u32), (TAKES_PICTURE, 0x0004_0000), (THREE_TONES, 0x0001_0000)];
        let mut tones: [Vec<Option<String>>; 3] = std::array::from_fn(|_| vec![None; 32]);
        for (t, c) in ["000000", "8000ff", "ff0000"].into_iter().enumerate() {
            tones[t][16] = Some(c.into());
        }
        tones[0][18] = Some("102030".into());
        let look = Look { masks: Default::default(), picture: String::new(), was: values.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), tones };
        let half = Half::of(&look, true);
        let picture = Some([200.0, 100.0, 0.0]);
        // the first design: its three tones
        for (green, colour) in [(0, [0.0, 0.0, 0.0]), (128, [128.0, 0.0, 255.0]), (255, [255.0, 0.0, 0.0])] {
            assert_eq!(half.at([128, green, 8, 255], picture), Some((colour, 1.0)));
        }
        // the second is the paint, whatever its green; the third takes the picture as far as the red says
        assert_eq!(half.at([255, 128, 24, 255], picture), None);
        assert_eq!(half.at([128, 0, 40, 255], picture), Some(([16.0, 32.0, 48.0], 1.0)));
        assert_eq!(half.at([255, 0, 40, 255], picture), Some(([200.0, 100.0, 0.0], 1.0)));
        // off the panels nothing, and none of these is the first mask's
        assert_eq!(half.at([0, 0, 0, 255], picture), None);
        assert_eq!(Half::of(&look, false).at([255, 128, 8, 255], picture), None);
    }

    #[test]
    fn a_wrap_has_the_picture_on_its_panels_and_the_paint_elsewhere() {
        let (f, n) = (car(), 64);
        // two panels: 8 texels of the left side's middle, where the picture is, and 8 of the right side's, where none is
        let mut at = vec![None; n * n];
        for y in 10..18 {
            for x in 10..18 {
                at[y * n + x] = Some((0u8, [-1.0, 0.0, 0.7]));
                at[y * n + x + 30] = Some((1u8, [1.0, 0.0, 0.7]));
            }
        }
        let w = Wrap { n, at, panels: 128, shared: 0.0 };
        let s = 512;
        let views = image::RgbaImage::from_fn(s, s, |_, y| if y < (0.3 * s as f32) as u32 { image::Rgba([200, 10, 20, 255]) } else { image::Rgba([0; 4]) });
        let (img, mask, shown) = w.print(&f, &views);
        assert_eq!(shown, 64);
        // red at 255 shows the picture, at 128 the paint; the texture is an sRGB one, so 128 is written as 188
        assert_eq!((mask.get_pixel(13, 13).0, mask.get_pixel(43, 13).0), ([255, 188, 50, 255], [188, 188, 50, 255]));
        assert_eq!(img.get_pixel(13, 13).0, [200, 10, 20, 255]);
        // two texels past the edge are the panel's, the third is not
        assert_eq!([19, 20].map(|x| mask.get_pixel(x, 13)[0]), [255, 188]);
        assert_eq!(img.get_pixel(21, 13).0, [200, 10, 20, 255], "the colour goes on where the picture ends, so its edge isn't dark");
        assert_eq!(mask.get_pixel(60, 60)[0], 188);
    }

    /// Where two views' paint meets each has its own corner, and what isn't paint keeps the ones it had.
    #[test]
    fn two_views_of_the_paint_share_no_corner() {
        let stream = crate::mesh_store::Stream { slot: 25, size: 4, format: 0, data: (0..5).flat_map(|v| [v, 0, 0, 155]).collect() };
        let mut m = Mesh { pos: (0..5).map(|v| [v as f32, 0.0, 0.0]).collect(), idx: vec![0, 1, 2, 1, 2, 3, 2, 3, 4], streams: vec![stream], follows: None };
        let laid = lay_views(&mut m, &HashMap::from([([0, 1, 2], Some(0)), ([1, 2, 3], Some(2))]));
        assert_eq!((laid.added, laid.skipped, m.pos.len()), (2, 0, 9));
        for (t, want) in m.idx.chunks_exact(3).zip([Some(Some(0)), Some(Some(2)), None]) {
            assert!(t.iter().all(|&v| laid.at[v as usize] == want), "{t:?}");
        }
        // the copies are where their first ones are
        assert_eq!(m.idx.iter().map(|&v| m.pos[v as usize][0] as u32).collect::<Vec<_>>(), [0, 1, 2, 1, 2, 3, 2, 3, 4]);
    }

    #[test]
    fn only_covered_triangles_are_kept() {
        let mut img = image::RgbaImage::new(512, 512);
        img.put_pixel(100, 100, image::Rgba([255, 0, 0, 255]));
        let c = Cover::of(&img);
        assert!(c.any(&[[0.18, 0.18], [0.22, 0.18], [0.2, 0.22]]));
        assert!(!c.any(&[[0.5, 0.5], [0.6, 0.5], [0.55, 0.6]]));
    }
}
