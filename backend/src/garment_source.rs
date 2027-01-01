//! Clothes from outside the game, read for `garment.rs`: a garment of Forza Horizon 6 (a `.zip` of its `Garments`
//! folder), a glTF or an OBJ, also in a `.zip`. What comes out is in glTF's axes (y up, facing +z) and metres, as the
//! file has it, with the bones it hangs on and the picture on it, if any.

use std::collections::HashMap;
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use anyhow::{Context, Result, bail, ensure};

use crate::car_convert::{Mat4, apply, mul, normal_matrix, normalize, read_obj, smooth_normals, to_gltf};
use crate::forza;

/// What a zip may unpack to.
const MOST: u64 = 1 << 30;

/// A picture, made small: only its colours are wanted. And as large as a texture can be, for the garment that keeps it.
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<[u8; 3]>,
    /// where nothing of what it is on is seen: the holes of lace, the space round a logo. Empty for one without.
    clear: Vec<bool>,
    fine: Option<Box<Picture>>,
}

impl Picture {
    pub fn new(w: usize, h: usize, rgba: &[u8]) -> Self {
        Self::cut(w, h, rgba, 0)
    }

    /// One that lets see through it where its alpha is below `least`.
    pub fn cut(w: usize, h: usize, rgba: &[u8], least: u8) -> Self {
        let mut p = Self::at_most(512, w, h, rgba, least);
        if w.max(h) > 512 {
            p.fine = Some(Box::new(Self::at_most(2048, w, h, rgba, least)));
        }
        p
    }

    fn at_most(most: usize, w: usize, h: usize, rgba: &[u8], least: u8) -> Self {
        let step = (w.max(h)).div_ceil(most).max(1);
        let (nw, nh) = ((w / step).max(1), (h / step).max(1));
        let mut rgb = Vec::with_capacity(nw * nh);
        let mut clear = Vec::with_capacity(nw * nh);
        for y in 0..nh {
            for x in 0..nw {
                let mut sum = [0u32; 3];
                let mut n = 0;
                for (dy, dx) in (0..step).flat_map(|a| (0..step).map(move |b| (a, b))) {
                    let o = ((y * step + dy).min(h - 1) * w + (x * step + dx).min(w - 1)) * 4;
                    if rgba[o + 3] < least {
                        continue;
                    }
                    (0..3).for_each(|k| sum[k] += rgba[o + k] as u32);
                    n += 1;
                }
                rgb.push(sum.map(|s| (s / n.max(1)) as u8));
                clear.push(n == 0);
            }
        }
        if !clear.contains(&true) {
            clear.clear();
        }
        Self { w: nw, h: nh, rgb, clear, fine: None }
    }

    fn pixel(&self, uv: [f32; 2]) -> usize {
        let of = |t: f32, n: usize| ((t - t.floor()) * n as f32).clamp(0.0, n as f32 - 1.0) as usize;
        of(uv[1], self.h) * self.w + of(uv[0], self.w)
    }

    pub fn has_holes(&self) -> bool {
        !self.clear.is_empty()
    }

    /// Is there nothing to see at this place?
    pub fn is_clear(&self, uv: [f32; 2]) -> bool {
        !self.clear.is_empty() && self.clear[self.pixel(uv)]
    }

    /// The first place found on a triangle where there is something to see, looked for at every pixel of the small picture, or closer.
    pub fn seen_on(&self, t: [[f32; 2]; 3]) -> Option<[f32; 2]> {
        if self.clear.is_empty() {
            return Some(t[0]);
        }
        let long = [(0, 1), (1, 2), (2, 0)].map(|(a, b)| ((t[a][0] - t[b][0]) * self.w as f32).hypot((t[a][1] - t[b][1]) * self.h as f32)).into_iter().fold(0.0, f32::max);
        // a picture laid many times over one triangle shows all of itself on it
        let n = (long.ceil() as usize).clamp(3, 1024);
        let at = |i: usize, j: usize| std::array::from_fn(|k| (t[0][k] * i as f32 + t[1][k] * j as f32 + t[2][k] * (n - i - j) as f32) / n as f32);
        (0..=n).flat_map(|i| (0..=n - i).map(move |j| (i, j))).map(|(i, j)| at(i, j)).find(|uv| !self.is_clear(*uv))
    }

    pub fn at(&self, uv: [f32; 2]) -> [u8; 3] {
        self.rgb[self.pixel(uv)]
    }

    /// The colour at a place of the picture at its best, between its pixels too. None where there is nothing to see.
    pub fn sharp(&self, uv: [f32; 2]) -> Option<[f32; 3]> {
        let p = self.fine.as_deref().unwrap_or(self);
        if p.is_clear(uv) {
            return None;
        }
        let (x, y) = ((uv[0] - uv[0].floor()) * p.w as f32 - 0.5, (uv[1] - uv[1].floor()) * p.h as f32 - 0.5);
        let (mut out, mut all) = ([0.0; 3], 0.0);
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let part = (1.0 - (x - x.floor() - dx as f32).abs()) * (1.0 - (y - y.floor() - dy as f32).abs());
            let i = (y.floor() as i64 + dy).rem_euclid(p.h as i64) as usize * p.w + (x.floor() as i64 + dx).rem_euclid(p.w as i64) as usize;
            if !p.clear.get(i).is_some_and(|c| *c) {
                (0..3).for_each(|k| out[k] += p.rgb[i][k] as f32 * part);
                all += part;
            }
        }
        Some(out.map(|c| c / all))
    }
}

/// What a surface has besides its colours: its folds and seams (a bump map) and where it shines.
#[derive(Clone, Default)]
pub struct Relief {
    pub bump: Option<Rc<Picture>>,
    /// the bump map's green points down its picture, as the game's does; glTF's points up
    pub down: bool,
    pub depth: f32,
    /// a picture with the roughness in its green and the metal in its blue
    pub shine: Option<Rc<Picture>>,
    pub rough: f32,
    pub metal: f32,
}

impl Relief {
    /// How far a place leans to the right and down its picture.
    pub fn lean(&self, uv: [f32; 2]) -> [f32; 2] {
        let Some(c) = self.bump.as_ref().and_then(|b| b.sharp(uv)) else { return [0.0; 2] };
        let of = |v: f32| if (v - 127.5).abs() < 1.0 { 0.0 } else { (v / 127.5 - 1.0) * self.depth };
        [of(c[0]), if self.down { of(c[1]) } else { -of(c[1]) }]
    }

    /// Its metal and its roughness at a place, 0 to 1.
    pub fn shine(&self, uv: [f32; 2]) -> [f32; 2] {
        let c = self.shine.as_ref().and_then(|p| p.sharp(uv)).unwrap_or([255.0; 3]);
        [c[2] / 255.0 * self.metal, c[1] / 255.0 * self.rough]
    }
}

/// A picture taken as a bump map, unless it is none: most of one is flat. Which way its green points is told by the picture itself where
/// that is clear, for a surface has no curl; else it is as its kind of file has it (`down`).
pub fn bump(p: Rc<Picture>, down: bool, depth: f32) -> Option<Relief> {
    let of = |x: usize, y: usize| { let c = p.rgb[y * p.w + x]; [c[0] as f32 / 127.5 - 1.0, c[1] as f32 / 127.5 - 1.0] };
    let n = (p.w * p.h) as f32;
    let mean = (0..p.w * p.h).map(|i| of(i % p.w, i / p.w)).fold([0.0; 2], |a, c| [a[0] + c[0] / n, a[1] + c[1] / n]);
    if p.w < 4 || p.h < 4 || mean.iter().any(|m| m.abs() > 0.2) {
        return None;
    }
    let curl = |s: f32| (0..(p.w - 1) * (p.h - 1)).map(|i| { let (x, y) = (i % (p.w - 1), i / (p.w - 1)); let (a, r, d) = (of(x, y), of(x + 1, y), of(x, y + 1)); (d[0] - a[0] - s * (r[1] - a[1])).abs() }).sum::<f32>();
    let (as_down, as_up) = (curl(1.0), curl(-1.0));
    let down = if as_down < 0.8 * as_up { true } else if as_up < 0.8 * as_down { false } else { down };
    Some(Relief { bump: Some(p), down, depth, shine: None, rough: 0.84, metal: 0.0 })
}

#[derive(Default)]
pub struct Part {
    pub name: String,
    pub material: String,
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    /// empty: it has none
    pub uv: Vec<[f32; 2]>,
    pub idx: Vec<u32>,
    /// bones of `Source::bones` with their weights; empty for what hangs on none
    pub skin: Vec<Vec<(u16, f32)>>,
    /// sRGB; with a picture, what it is seen through
    pub colour: [u8; 3],
    pub picture: Option<Rc<Picture>>,
    /// laid by the same UVs
    pub relief: Option<Rc<Relief>>,
    /// the floor or wall it was pictured before: no part of the garment, but it keeps its number, which projects have
    pub behind: bool,
}

pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub at: [f32; 3],
}

/// An arm of a garment whose bones have no names (fivem/clothes.rs): where it starts, where it goes, and how much each vertex
/// of each part follows it.
pub struct Arm {
    pub left: bool,
    pub shoulder: [f32; 3],
    pub along: [f32; 3],
    pub shares: Vec<Vec<f32>>,
}

#[derive(Default)]
pub struct Source {
    pub parts: Vec<Part>,
    pub bones: Vec<Bone>,
    pub arms: Vec<Arm>,
    /// it is where it is worn on a body as the game's: in metres, the hips in the middle, the feet a metre below
    pub placed: bool,
}

pub fn read(path: &Path) -> Result<Source> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut s = match ext.as_str() {
        "glb" | "gltf" => read_gltf(path)?,
        "obj" => read_plain(path)?,
        "zip" => read_zip(path)?,
        "ydd" | "ytd" => crate::fivem::clothes::read(path)?,
        "fbx" | "blend" | "dae" => bail!("a .{ext} isn't read: open it in Blender and export it as glTF (.glb)"),
        _ => bail!("{} isn't a model that is read (.glb, .gltf, .obj, .ydd, or a .zip with one)", path.display()),
    };
    s.parts.retain(|p| !p.idx.is_empty());
    ensure!(!s.parts.is_empty(), "there is no mesh in {}", path.display());
    for p in &mut s.parts {
        if p.nrm.len() != p.pos.len() {
            p.nrm = smooth_normals(&p.pos, &p.idx);
        }
        face_out(p);
        dark_glass(p);
    }
    find_backdrop(&mut s);
    Ok(s)
}

/// Lenses are clear in their file and cloth in the game's garments: they are shown as dark ones, not as white.
fn dark_glass(p: &mut Part) {
    let name = p.material.to_lowercase();
    let is = |word: &str| name.split(|c: char| !c.is_ascii_alphabetic()).any(|w| w == word);
    if ["lens", "lenses", "glass"].into_iter().any(is) && p.picture.as_ref().is_none_or(|_| p.idx.len() < 6000) {
        (p.colour, p.picture) = ([22, 24, 27], None);
    }
}

/// Finds the floor or wall a picture of the garment was made before: more than three times as large as all else, of fewer triangles, and
/// flat or of very few. It would tell the garment's size.
fn find_backdrop(s: &mut Source) {
    let size = |ps: &mut dyn Iterator<Item = &[f32; 3]>| {
        let (lo, hi) = ps.fold(([f32::MAX; 3], [f32::MIN; 3]), |(a, b), p| (std::array::from_fn(|k| a[k].min(p[k])), std::array::from_fn(|k| b[k].max(p[k]))));
        let d: [f32; 3] = std::array::from_fn(|k| hi[k] - lo[k]);
        (d.into_iter().fold(0.0, f32::max), d.into_iter().fold(f32::MAX, f32::min))
    };
    let mut left: Vec<usize> = (0..s.parts.len()).collect();
    while left.len() > 1 && s.arms.is_empty() {
        let own: Vec<(f32, f32)> = left.iter().map(|&i| size(&mut s.parts[i].pos.iter())).collect();
        let k = (0..own.len()).max_by(|&a, &b| own[a].0.total_cmp(&own[b].0)).unwrap_or(0);
        let most = left.remove(k);
        let rest = size(&mut left.iter().flat_map(|&i| &s.parts[i].pos)).0;
        let others: usize = left.iter().map(|&i| s.parts[i].idx.len()).sum();
        let p = &mut s.parts[most];
        let plain = p.idx.len() < 3 * 200 || own[k].1 < own[k].0 * 0.05;
        if own[k].0 <= 3.0 * rest || !plain || !p.skin.is_empty() || p.idx.len() >= others.min(3 * 5000) {
            break;
        }
        p.behind = true;
    }
}

/// Below this alpha (of 255) nothing is seen of what is drawn see-through.
pub const FAINT: u8 = 13;

/// Leaves out the triangles that nothing is seen of. The clothes that take a garment here have no material that is cut out by its picture,
/// so what shows on a part of a triangle keeps all of it.
pub fn leave_out_clear(p: &mut Part) {
    let Some(picture) = &p.picture else { return };
    p.idx = p.idx.chunks_exact(3).filter(|t| picture.seen_on([0, 1, 2].map(|k| p.uv[t[k] as usize])).is_some()).flatten().copied().collect();
}

/// Turns round the triangles that face against their normals.
fn face_out(p: &mut Part) {
    for t in p.idx.chunks_exact_mut(3) {
        let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
        let e = |i: usize| -> [f32; 3] { std::array::from_fn(|k| p.pos[i][k] - p.pos[a][k]) };
        let face = crate::mesh_store::cross(e(b), e(c));
        let n: [f32; 3] = std::array::from_fn(|k| p.nrm[a][k] + p.nrm[b][k] + p.nrm[c][k]);
        if crate::mesh_store::dot(face, n) < 0.0 {
            t.swap(1, 2);
        }
    }
}

/// The colours and pictures of an OBJ's materials, from the files beside it that it names.
fn obj_materials(path: &Path) -> HashMap<String, ([u8; 3], Option<Rc<Picture>>)> {
    let dir = path.parent().unwrap_or(Path::new(""));
    // by name, wherever the one who made it had them
    let beside = |name: &str| {
        let name = name.trim().replace('\\', "/");
        let inside = Path::new(&name).components().all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir));
        let last = dir.join(name.rsplit('/').next().unwrap_or(""));
        if inside && dir.join(&name).is_file() { dir.join(&name) } else { last }
    };
    let mut out = HashMap::new();
    let text = std::fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    for name in text.lines().filter_map(|l| l.trim_start().strip_prefix("mtllib ")) {
        let Ok((list, _)) = tobj::load_mtl(beside(name)) else { continue };
        for m in list {
            let picture = m.diffuse_texture.as_deref().and_then(|t| image::open(beside(t)).ok()).map(|i| {
                let i = i.to_rgba8();
                Rc::new(Picture::new(i.width() as usize, i.height() as usize, &i))
            });
            let colour = m.diffuse.map_or([160; 3], |c| c.map(to_srgb));
            out.insert(m.name, (colour, picture));
        }
    }
    out
}

/// What lies in a file as a share of light, as colours are told.
fn to_srgb(v: f32) -> u8 {
    ((if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0).round().clamp(0.0, 255.0) as u8
}

fn read_plain(path: &Path) -> Result<Source> {
    let materials = obj_materials(path);
    let parts = read_obj(path)?
        .into_iter()
        .map(|p| Part {
            colour: materials.get(&p.material).map_or([160; 3], |m| if m.1.is_some() && p.uv.is_some() { [255; 3] } else { m.0 }),
            picture: materials.get(&p.material).and_then(|m| m.1.clone()).filter(|_| p.uv.is_some()),
            name: p.name.split(" | ").next().unwrap_or("").to_owned(),
            material: p.material.clone(),
            uv: p.uv.unwrap_or_default(),
            pos: p.pos.iter().map(|v| to_gltf(*v)).collect(),
            nrm: p.nrm.iter().map(|v| to_gltf(*v)).collect(),
            idx: p.idx,
            ..Part::default()
        })
        .collect();
    Ok(Source { parts, ..Source::default() })
}

fn read_zip(path: &Path) -> Result<Source> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?)?;
    let names: Vec<String> = zip.file_names().map(str::to_owned).collect();
    let ends = |end: &str| names.iter().find(|n| n.to_lowercase().ends_with(end)).cloned();
    if let Some(name) = ends(".modelbin") {
        let mut bytes = Vec::new();
        zip.by_name(&name)?.take(MOST).read_to_end(&mut bytes)?;
        return read_forza(path, &bytes);
    }
    let Some(model) = ends(".glb").or_else(|| ends(".gltf")).or_else(|| ends(".obj")) else {
        bail!("{} has no .glb, .gltf or .obj in it{}", path.display(), if ends(".fbx").is_some() { ": open its .fbx in Blender and export it as glTF (.glb)" } else { "" });
    };
    // beside each other, as they refer to one another
    let dir = std::env::temp_dir().join(format!("vcs-garment-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let done = (|| -> Result<Source> {
        let mut left = MOST;
        for i in 0..zip.len() {
            let mut f = zip.by_index(i)?;
            let Some(to) = f.enclosed_name().map(|n| dir.join(n)) else { continue };
            if f.is_dir() {
                continue;
            }
            let size = f.size();
            ensure!(size <= left, "the zip is too large");
            left -= size;
            std::fs::create_dir_all(to.parent().unwrap())?;
            std::io::copy(&mut (&mut f).take(size), &mut std::fs::File::create(&to)?)?;
        }
        let at = dir.join(model.split('/').collect::<PathBuf>());
        read(&at)
    })();
    std::fs::remove_dir_all(&dir).ok();
    done
}

// ---- glTF ----

fn read_gltf(path: &Path) -> Result<Source> {
    // a picture that is gone, or in a form nobody here reads, leaves only the plain colour of what it was on
    let all = || -> gltf::Result<_> {
        let gltf::Gltf { document, blob } = gltf::Gltf::from_reader(BufReader::new(std::fs::File::open(path).map_err(gltf::Error::Io)?))?;
        crate::gltf_files::check(&document).map_err(|e| gltf::Error::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string())))?;
        let buffers = gltf::import_buffers(&document, path.parent(), blob)?;
        let images: Vec<Option<gltf::image::Data>> = document.images().map(|i| gltf::image::Data::from_source(i.source(), path.parent(), &buffers).ok()).collect();
        Ok((document, buffers, images))
    };
    let (doc, buffers, images) = all().map_err(|e| {
        let why = e.to_string();
        if why.contains("KHR_draco") || why.contains("meshopt") { anyhow::anyhow!("the model is compressed ({why}): open it in Blender and export it again") } else { anyhow::anyhow!("reading {}: {why}", path.display()) }
    })?;
    let mut out = Source::default();
    // each as the materials take it: whole, or cut out below an alpha
    let mut made: HashMap<(usize, u8), Option<Rc<Picture>>> = HashMap::new();
    let mut picture = |image: usize, least: u8| {
        made.entry((image, least))
            .or_insert_with(|| {
                let i = images.get(image)?.as_ref()?;
                let mut px = rgba(i)?;
                if let Some(a) = alpha(i).filter(|_| least > 0) {
                    px.chunks_exact_mut(4).zip(a).for_each(|(p, a)| p[3] = a);
                }
                Some(Rc::new(Picture::cut(i.width as usize, i.height as usize, &px, least)))
            })
            .clone()
    };

    // every node's place
    let mut place: HashMap<usize, (Mat4, Option<usize>)> = HashMap::new();
    let scene = doc.default_scene().or_else(|| doc.scenes().next()).context("the glTF has no scene")?;
    let mut todo: Vec<(gltf::Node, Mat4, Option<usize>)> = scene.nodes().map(|n| (n, crate::car_convert::IDENTITY, None)).collect();
    let mut nodes = Vec::new();
    while let Some((n, m, parent)) = todo.pop() {
        let own = mul(&m, &n.transform().matrix());
        place.insert(n.index(), (own, parent));
        todo.extend(n.children().map(|c| (c, own, Some(n.index()))));
        nodes.push(n);
    }
    nodes.sort_by_key(|n| n.index());

    // the bones of all skins, by node
    let mut bone_of: HashMap<usize, usize> = HashMap::new();
    for j in doc.skins().flat_map(|s| s.joints()) {
        let Some((m, _)) = place.get(&j.index()) else { continue };
        bone_of.entry(j.index()).or_insert_with(|| {
            out.bones.push(Bone { name: j.name().unwrap_or("").to_owned(), parent: None, at: [m[3][0], m[3][1], m[3][2]] });
            out.bones.len() - 1
        });
    }
    for (&node, &bone) in &bone_of {
        let mut up = place[&node].1;
        while let Some(n) = up {
            if let Some(&b) = bone_of.get(&n) {
                out.bones[bone].parent = Some(b);
                break;
            }
            up = place[&n].1;
        }
    }

    for n in &nodes {
        let Some(mesh) = n.mesh() else { continue };
        let m = place[&n.index()].0;
        let skin = n.skin().map(|s| {
            let inverse: Vec<Mat4> = s.reader(|b| buffers.get(b.index()).map(|d| &d.0[..])).read_inverse_bind_matrices().map(|i| i.collect()).unwrap_or_default();
            s.joints()
                .enumerate()
                .map(|(i, j)| {
                    let world = place.get(&j.index()).map_or(crate::car_convert::IDENTITY, |p| p.0);
                    (bone_of.get(&j.index()).copied().unwrap_or(0) as u16, inverse.get(i).map_or(world, |b| mul(&world, b)))
                })
                .collect::<Vec<(u16, Mat4)>>()
        });
        for p in mesh.primitives() {
            if p.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            let r = p.reader(|b| buffers.get(b.index()).map(|d| &d.0[..]));
            let Some(pos) = r.read_positions() else { continue };
            let pos: Vec<[f32; 3]> = pos.collect();
            let nrm: Vec<[f32; 3]> = r.read_normals().map(|n| n.collect()).unwrap_or_default();
            let idx: Vec<u32> = r.read_indices().map_or_else(|| (0..pos.len() as u32).collect(), |i| i.into_u32().collect());
            ensure!(idx.iter().all(|&i| (i as usize) < pos.len()), "a triangle of {} goes past its vertices", mesh.name().unwrap_or("the mesh"));
            let mut part = Part { name: n.name().or(mesh.name()).unwrap_or("").to_owned(), material: p.material().name().unwrap_or("").to_owned(), idx, ..Part::default() };
            part.idx.truncate(part.idx.len() / 3 * 3);

            let pbr = p.material().pbr_metallic_roughness();
            let mut base = pbr.base_color_factor();
            let mut texture = pbr.base_color_texture();
            if let (None, Some(old)) = (&texture, p.material().pbr_specular_glossiness()) {
                base = old.diffuse_factor();
                texture = old.diffuse_texture();
            }
            part.colour = [to_srgb(base[0]), to_srgb(base[1]), to_srgb(base[2])];
            let set = texture.as_ref().map_or(0, |t| t.tex_coord());
            part.uv = r.read_tex_coords(set).or_else(|| r.read_tex_coords(0)).map(|u| u.into_f32().collect()).unwrap_or_default();
            if part.uv.len() != pos.len() {
                part.uv.clear();
            }
            let least = match p.material().alpha_mode() {
                gltf::material::AlphaMode::Opaque => 0,
                gltf::material::AlphaMode::Mask => (p.material().alpha_cutoff().unwrap_or(0.5) * 255.0).ceil().clamp(0.0, 255.0) as u8,
                gltf::material::AlphaMode::Blend => FAINT,
            };
            part.picture = texture.and_then(|t| picture(t.texture().source().index(), least)).filter(|_| !part.uv.is_empty());
            if !part.uv.is_empty() {
                let folds = p.material().normal_texture().filter(|t| t.tex_coord() == set);
                let mut relief = folds.and_then(|t| Some((picture(t.texture().source().index(), 0)?, t.scale()))).and_then(|(b, k)| bump(b, false, k));
                // one that says nothing has 1 for both, which no cloth is
                let (rough, metal) = (pbr.roughness_factor(), pbr.metallic_factor());
                let shine = pbr.metallic_roughness_texture().filter(|t| t.tex_coord() == set).and_then(|t| picture(t.texture().source().index(), 0));
                if shine.is_some() || (rough, metal) != (1.0, 1.0) && (rough < 0.6 || metal > 0.3) {
                    let r = relief.get_or_insert_with(Relief::default);
                    (r.shine, r.rough, r.metal) = (shine, rough, metal);
                }
                part.relief = relief.map(Rc::new);
            }
            leave_out_clear(&mut part);

            let weights: Option<Vec<Vec<(u16, f32)>>> = skin.as_ref().and_then(|joints| {
                let (j, w) = (r.read_joints(0)?.into_u16(), r.read_weights(0)?.into_f32());
                let mut all: Vec<Vec<(u16, f32)>> = j.zip(w).map(|(j, w)| (0..4).filter(|&k| w[k] > 0.0 && (j[k] as usize) < joints.len()).map(|k| (j[k], w[k])).collect()).collect();
                if let (Some(j), Some(w)) = (r.read_joints(1), r.read_weights(1)) {
                    for (v, (j, w)) in all.iter_mut().zip(j.into_u16().zip(w.into_f32())) {
                        v.extend((0..4).filter(|&k| w[k] > 0.0 && (j[k] as usize) < joints.len()).map(|k| (j[k], w[k])));
                    }
                }
                (all.len() == pos.len()).then_some(all)
            });
            match (weights, &skin) {
                (Some(weights), Some(joints)) => {
                    // where the bones put it, not where its node is
                    for (v, w) in weights.iter().enumerate() {
                        let sum: f32 = w.iter().map(|x| x.1).sum();
                        let (mut p, mut d) = ([0.0f32; 3], [0.0f32; 3]);
                        for &(j, w) in w {
                            let m = &joints[j as usize].1;
                            let at = apply(m, pos[v]);
                            (0..3).for_each(|k| p[k] += at[k] * w / sum);
                            if let Some(n) = nrm.get(v) {
                                let t = normal_matrix(m).0;
                                (0..3).for_each(|k| d[k] += (t[k][0] * n[0] + t[k][1] * n[1] + t[k][2] * n[2]) * w / sum);
                            }
                        }
                        part.pos.push(if sum > 0.0 { p } else { apply(&m, pos[v]) });
                        if !nrm.is_empty() {
                            part.nrm.push(normalize(d));
                        }
                    }
                    part.skin = weights.into_iter().map(|w| w.into_iter().map(|(j, w)| (joints[j as usize].0, w)).collect()).collect();
                }
                _ => {
                    let t = normal_matrix(&m).0;
                    part.pos = pos.iter().map(|p| apply(&m, *p)).collect();
                    part.nrm = nrm.iter().map(|n| normalize(std::array::from_fn(|k| t[k][0] * n[0] + t[k][1] * n[1] + t[k][2] * n[2]))).collect();
                }
            }
            out.parts.push(part);
        }
    }
    Ok(out)
}

/// How far a picture covers what it is on, for the forms that say it.
fn alpha(i: &gltf::image::Data) -> Option<Vec<u8>> {
    use gltf::image::Format::*;
    let (n, at) = match i.format {
        R8G8B8A8 => (4, 3),
        R16G16B16A16 => (8, 7),
        _ => return None,
    };
    Some(i.pixels.chunks_exact(n).map(|p| p[at]).collect())
}

pub(crate) fn rgba(i: &gltf::image::Data) -> Option<Vec<u8>> {
    use gltf::image::Format::*;
    let (n, at): (usize, fn(&[u8]) -> [u8; 3]) = match i.format {
        R8 => (1, |p| [p[0]; 3]),
        R8G8 => (2, |p| [p[0]; 3]),
        R8G8B8 => (3, |p| [p[0], p[1], p[2]]),
        R8G8B8A8 => (4, |p| [p[0], p[1], p[2]]),
        R16 => (2, |p| [p[1]; 3]),
        R16G16 => (4, |p| [p[1]; 3]),
        R16G16B16 => (6, |p| [p[1], p[3], p[5]]),
        R16G16B16A16 => (8, |p| [p[1], p[3], p[5]]),
        _ => return None,
    };
    let want = i.width as usize * i.height as usize;
    (i.pixels.len() >= want * n && want > 0).then(|| i.pixels.chunks_exact(n).take(want).flat_map(|p| { let c = at(p); [c[0], c[1], c[2], 255] }).collect())
}

// ---- Forza Horizon 6 ----

fn read_forza(path: &Path, bytes: &[u8]) -> Result<Source> {
    let g = forza::garment(bytes)?;
    // its axes are left-handed and its people face -z
    let turn = |v: [f32; 3]| [v[0], v[1], -v[2]];
    // <game>/media/Cinematic_Assets/Characters/Garments/<kind>/<name>.zip
    let pictures = path.ancestors().find(|a| a.join("_library").is_dir()).map(|m| m.join("_library").join("texturespg").join("characters.zip"));
    let mut zip = pictures.and_then(|p| zip::ZipArchive::new(Cursor::new(std::fs::read(p).ok()?)).ok());
    let mut known: HashMap<String, Option<Rc<Picture>>> = HashMap::new();
    let mut picture = |name: &str| -> Option<Rc<Picture>> {
        let file = name.rsplit(['\\', '/']).next()?.to_lowercase();
        if let Some(p) = known.get(&file) {
            return p.clone();
        }
        let made = (|| {
            let zip = zip.as_mut()?;
            // some have come out again under the same name with another number behind it
            let stem = file.trim_end_matches(".swatchbin").rsplitn(2, '_').last()?;
            let named = |n: &&str| n.rsplit('/').next().is_some_and(|n| n.to_lowercase().starts_with(&format!("{stem}_")));
            let full = zip.file_names().find(|n| n.to_lowercase().ends_with(&file)).or_else(|| zip.file_names().find(named))?.to_owned();
            let mut b = Vec::new();
            zip.by_name(&full).ok()?.take(1 << 28).read_to_end(&mut b).ok()?;
            let (w, h, rgba) = forza::swatch(&b).ok()?;
            Some(Rc::new(Picture::new(w, h, &rgba)))
        })();
        known.insert(file, made.clone());
        made
    };
    // what is plain is coloured in the game by the player: a grey a material, to tell them apart
    const GREYS: [u8; 6] = [176, 96, 224, 48, 136, 16];
    let mut plain: Vec<String> = Vec::new();
    let mut grey = |material: &str| {
        let i = plain.iter().position(|p| p == material).unwrap_or_else(|| { plain.push(material.to_owned()); plain.len() - 1 });
        [GREYS[i % GREYS.len()]; 3]
    };
    let parts = g
        .parts
        .into_iter()
        .map(|p| {
            let mut of = |n: &Option<String>| n.as_deref().and_then(&mut picture).filter(|_| !p.uv.is_empty());
            (of(&p.diffuse), of(&p.bump).and_then(|b| bump(b, true, 1.0)).map(Rc::new), p)
        })
        .map(|(picture, relief, p)| Part {
            relief,
            colour: if picture.is_some() { [255; 3] } else { grey(&p.material) },
            picture,
            name: p.name,
            material: p.material,
            pos: p.pos.into_iter().map(turn).collect(),
            nrm: p.nrm.into_iter().map(turn).collect(),
            uv: p.uv,
            idx: p.idx,
            skin: p.skin,
            behind: false,
        })
        .collect();
    let bones = g.bones.into_iter().map(|(name, parent, at)| Bone { name, parent: usize::try_from(parent).ok(), at: turn(at) }).collect();
    Ok(Source { parts, bones, ..Source::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sheet of four squares by two with a picture of which the left half is clear.
    fn half_clear(least: u8) -> Part {
        let rgba: Vec<u8> = (0..64 * 64).flat_map(|i| if i % 64 < 32 { [0, 0, 0, 0] } else { [200, 40, 40, 255] }).collect();
        let mut p = Part { picture: Some(Rc::new(Picture::cut(64, 64, &rgba, least))), ..Part::default() };
        for i in 0..5 {
            for j in 0..3 {
                p.pos.push([i as f32, j as f32, 0.0]);
                p.uv.push([(i as f32 / 4.0).min(0.999), (j as f32 / 2.0).min(0.999)]);
            }
        }
        p.idx = (0..4u32).flat_map(|i| (0..2u32).flat_map(move |j| { let v = i * 3 + j; [v, v + 3, v + 1, v + 1, v + 3, v + 4] })).collect();
        p
    }

    fn square(size: f32) -> Part {
        Part { pos: vec![[0.0; 3], [size, 0.0, 0.0], [0.0, size, 0.0], [size, size, 0.0]], idx: vec![0, 1, 2, 1, 3, 2], ..Part::default() }
    }

    #[test]
    fn a_backdrop_is_no_part_of_the_garment() {
        let s = Source { parts: vec![square(0.6), square(4.0), square(0.7)], ..Source::default() };
        let behind = |mut s: Source| { find_backdrop(&mut s); s.parts.iter().map(|p| p.behind).collect::<Vec<_>>() };
        assert_eq!(behind(s), [false, true, false], "the parts keep their numbers");
        assert_eq!(behind(Source { parts: vec![square(0.3), square(0.7)], ..Source::default() }), [false; 2], "a shirt and its pocket");
        assert_eq!(behind(Source { parts: vec![square(0.1), square(0.7)], ..Source::default() }), [false; 2], "a shirt and a small patch");
        // a chain of 300 triangles with a finer pendant
        let many = |size: f32, n: usize, deep: f32| {
            let mut p = square(size);
            p.pos.push([0.0, 0.0, deep]);
            p.idx = [0, 1, 4].repeat(n);
            p
        };
        assert_eq!(behind(Source { parts: vec![many(0.5, 300, 0.4), many(0.05, 900, 0.01)], ..Source::default() }), [false; 2], "a chain and its pendant");
        assert_eq!(behind(Source { parts: vec![many(5.0, 300, 0.0), many(0.7, 900, 0.2)], ..Source::default() }), [true, false], "a fine floor");
    }

    #[test]
    fn a_bump_map_says_which_way_its_green_points() {
        // a bowl: its height falls to the middle, so it leans away from there
        let of = |down: bool| {
            let px: Vec<u8> = (0..32 * 32).flat_map(|i| {
                let (x, y) = ((i % 32) as f32 - 15.5, (i / 32) as f32 - 15.5);
                let c = |v: f32| (127.5 + v * 6.0) as u8;
                [c(x), c(if down { y } else { -y }), 255, 255]
            }).collect();
            // a wave rather than a bowl has more than one sum that fits; both must be told apart
            Rc::new(Picture::new(32, 32, &px))
        };
        // a bowl's cross terms are 0 either way, so what the kind of file has is kept
        assert!(bump(of(true), true, 1.0).unwrap().down);
        let waves = |down: bool| {
            let px: Vec<u8> = (0..64 * 64).flat_map(|i| {
                let s = ((i % 64 + i / 64) as f32 * 0.4).cos();
                let c = |v: f32| (127.5 + v * 80.0) as u8;
                [c(s), c(if down { s } else { -s }), 255, 255]
            }).collect();
            Rc::new(Picture::new(64, 64, &px))
        };
        assert!(bump(waves(true), false, 1.0).unwrap().down);
        assert!(!bump(waves(false), true, 1.0).unwrap().down);
        assert!(bump(Rc::new(Picture::new(8, 8, &[40; 256])), true, 1.0).is_none(), "a dark picture is no bump map");
    }

    #[test]
    fn what_is_clear_is_left_out() {
        let mut p = half_clear(128);
        leave_out_clear(&mut p);
        // those on the line touch what is seen
        assert!(p.idx.chunks_exact(3).all(|t| t.iter().any(|&v| p.uv[v as usize][0] >= 0.5)));
        assert!((8..=12).contains(&(p.idx.len() / 3)), "{}", p.idx.len() / 3);
        let picture = p.picture.unwrap();
        assert!(picture.sharp([0.25, 0.5]).is_none());
        // the black of what is clear doesn't run into the red
        assert_eq!(picture.sharp([0.501, 0.5]), Some([200.0, 40.0, 40.0]));
    }

    #[test]
    fn a_picture_that_isnt_cut_out_is_whole() {
        let mut p = half_clear(0);
        leave_out_clear(&mut p);
        assert_eq!(p.idx.len() / 3, 16);
        assert_eq!(p.picture.unwrap().sharp([0.25, 0.5]), Some([0.0; 3]));
    }
}
