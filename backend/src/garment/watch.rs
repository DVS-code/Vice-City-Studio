//! Static, opaque replacements for local-space wristwatches. A watch has a diffuse
//! atlas and a strap rig. Its colour stream is not a clothing palette.
use super::*;
use crate::car_convert::Picture;

const DIFFUSE: &str = "c8e8c282";
const UV: usize = 28;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Options {
    atlas: PathBuf,
    normal: Option<PathBuf>,
    specular: Option<PathBuf>,
    specular2: Option<PathBuf>,
}

struct Texture {
    bytes: Picture,
    path: String,
    key: u64,
}

pub(super) struct Atlas(BTreeMap<&'static str, Texture>);

impl Atlas {
    pub(super) fn image(&self) -> Picture {
        self.0[DIFFUSE].bytes.clone()
    }

    // Neutralise donor-specific folds, wear and packed shading when a map is omitted.
    fn key(&self, param: &str) -> Option<u64> {
        self.0.get(param).map(|t| t.key).or_else(|| FLAT.iter().find(|(hash, _)| *hash == param).map(|(_, k)| *k))
    }

    pub(super) fn write(&self, out: &Path, files: &mut Vec<Value>) -> Result<()> {
        let mut written = HashSet::new();
        for (param, texture) in &self.0 {
            if !written.insert(&texture.path) {
                continue;
            }
            let at = out.join(&texture.path);
            std::fs::create_dir_all(at.parent().unwrap())?;
            std::fs::write(&at, texture.bytes.as_slice())?;
            files.push(
                json!({"path": texture.path, "bytes": texture.bytes.len(), "parameter": param, "texture": format!("{:016x}",texture.key)}),
            );
        }
        Ok(())
    }
}

pub(super) fn validate(plan: &Plan, preview: Option<&Path>) -> Result<()> {
    if plan.watch.is_none() {
        return Ok(());
    }
    let name = plan.replaces.to_ascii_lowercase();
    ensure!(
        name.starts_with("watch") && !name.contains('+') && name.split('_').any(sixng_core::outfit::is_fit),
        "watch needs a base watch slot"
    );
    ensure!(preview.is_some(), "watch requires --lod-preview");
    ensure!(
        !plan.whole
            && !plan.in_place
            && plan.body.is_empty()
            && plan.pictures.is_empty()
            && !plan.keep_picture
            && plan.parts.is_none()
            && plan.scale == one()
            && plan.shift == [0.; 3]
            && plan.turn == 0.,
        "use complete local-space watch meshes without clothing transforms, body or prints"
    );
    Ok(())
}

const NORMAL: &str = "1e77bf4c";
const PACKED: &str = "c6f46e79";
const SECOND: &str = "739e3d0d";

fn texture(param: &str, mut bytes: Vec<u8>) -> Result<Texture> {
    let reader = || image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Png);
    let (w, h) = reader().into_dimensions()?;
    ensure!(w == h && w.is_power_of_two() && (16..=4096).contains(&w), "expected a square power-of-two watch texture (16..4096)");
    let image = reader().decode()?;
    ensure!(matches!(image.color(), image::ColorType::Rgb8 | image::ColorType::Rgba8), "expected 8-bit RGB or RGBA PNG");
    if param == DIFFUSE {
        ensure!(image.as_rgba8().is_none_or(|rgba| rgba.pixels().all(|p| p[3] == 255)), "watch atlas must be opaque");
    }
    let ext = if param == NORMAL {
        bytes = decor::two_channels(&image.into_rgba8(), 0, 1);
        "dds"
    } else {
        "png"
    };
    let (store, key) = decor::own_texture(&bytes);
    Ok(Texture { bytes: std::sync::Arc::new(bytes), path: format!("{store}/{key:016x}.new.{ext}"), key })
}

impl Options {
    pub(super) fn load(&self) -> Result<Atlas> {
        let mut textures = BTreeMap::new();
        for (param, path) in [
            (DIFFUSE, Some(&self.atlas)),
            (NORMAL, self.normal.as_ref()),
            (PACKED, self.specular.as_ref()),
            (SECOND, self.specular2.as_ref()),
        ] {
            let Some(path) = path else { continue };
            let tex = texture(param, std::fs::read(path)?).with_context(|| format!("watch {param}: {}", path.display()))?;
            ensure!(textures.values().all(|old: &Texture| old.key != tex.key || old.bytes == tex.bytes), "watch texture key collision");
            textures.insert(param, tex);
        }
        Ok(Atlas(textures))
    }
}

fn local(bounds: (V3, V3)) -> bool {
    let (lo, hi) = bounds;
    let center = mid(lo, hi);
    (0..3).all(|i| (0.005..=0.16).contains(&(hi[i] - lo[i])) && (center[i] - [0., 0., -1.][i]).abs() < 0.025)
}

pub(super) fn source(path: &Path) -> Result<Made> {
    ensure!(path.extension().is_some_and(|e| e.eq_ignore_ascii_case("glb")), "watch input must be a GLB");
    let src = gs::read(path)?;
    ensure!(src.bones.is_empty(), "watch input must be static");
    let mut m = Made { colours: vec![[255; 3]], ..Made::default() };
    for p in src.parts {
        ensure!(p.skin.is_empty() && !p.behind && p.picture.is_none(), "use static geometry and supply the atlas separately");
        ensure!(
            p.uv.len() == p.pos.len() && p.uv.iter().flatten().all(|u| (0.0..=1.0).contains(u)),
            "watch requires UV0 in 0..1 on every part"
        );
        ensure!(p.pos.len() == p.nrm.len() && p.pos.iter().chain(&p.nrm).flatten().all(|v| v.is_finite()), "invalid watch vertices");
        let start = m.pos.len() as u32;
        m.idx.extend(p.idx.into_iter().map(|i| start + i));
        m.pos.extend(p.pos.into_iter().map(to_game));
        m.nrm.extend(p.nrm.into_iter().map(to_game));
        m.uv.extend(p.uv);
    }
    ensure!(!m.idx.is_empty() && local(boxed(m.pos.iter())), "expected a watch in local metres around game (0,0,-1)");
    m.limb.resize(m.pos.len(), None);
    m.material.resize(m.pos.len(), 0);
    m.back.resize(m.pos.len(), false);
    Ok(m)
}

// Restrict edits to the known opaque shader. The glass may share a texture
// record with it; no unused glass or auxiliary mesh receives the new geometry.
pub(super) fn accepts(o: &Open, shader: usize) -> bool {
    o.shaders.get(shader).is_some_and(|s| opaque(&s.textures))
}

fn opaque(textures: &[drawable::TexRef]) -> bool {
    let has = |p: &str| textures.iter().filter(|t| t.param_hash == p).count() == 1;
    textures.len() == 4 + usize::from(has(SECOND))
        && [DIFFUSE, NORMAL, PACKED].into_iter().all(has)
        && textures.iter().any(|t| t.param_hash == "cdb6a6b5" && t.hash64 == "5d7a3a87cc19967d")
}

fn inspect(o: &Open) -> Result<BTreeMap<usize, (usize, usize)>> {
    let mut levels = BTreeMap::new();
    for (lod, m) in &o.l.models {
        for (&g, &s) in m.geoms.iter().zip(&m.shaders) {
            if !accepts(o, s) {
                continue;
            }
            let mesh = ms::read(&o.d, o.virt, o.l.buffers[g].g)?;
            ensure!(o.bones(m.at).is_some_and(|b| b.len() == 4) && local(boxed(mesh.pos.iter())), "unsupported watch rig or bounds");
            ensure!(
                mesh.uv_set(UV).is_some()
                    && mesh.stream(24).is_some_and(|c| c.size == 4)
                    && (0..mesh.pos.len()).all(|i| {
                        let weights = mesh.bones(i);
                        !weights.is_empty() && weights.iter().all(|&(b, _)| b < 4)
                    }),
                "unsupported watch streams"
            );
            ensure!(levels.insert(*lod, (mesh.idx.len() / 3, mesh.pos.len())).is_none(), "ambiguous watch geometry");
        }
    }
    ensure!(levels.contains_key(&0) && o.l.models.iter().all(|(lod, _)| levels.contains_key(lod)), "missing watch geometry");
    Ok(levels)
}

pub(super) fn bind(o: &mut Open, atlas: &Atlas) -> Result<()> {
    inspect(o)?;
    let mut offsets = BTreeMap::new();
    for (i, s) in o.shaders.iter().enumerate().filter(|(i, _)| accepts(o, *i)) {
        ensure!(atlas.0.keys().all(|p| s.textures.iter().any(|t| t.param_hash == *p)), "watch texture is absent from the target shader");
        for t in &s.textures {
            let Some(key) = atlas.key(&t.param_hash) else { continue };
            let at = o
                .ptr(s.record_off as usize + 0x10)
                .and_then(|a| o.ptr(a + 8 * t.param))
                .and_then(|t| o.ptr(t + 0x30))
                .context("missing watch texture pointer")?
                + 8;
            let old = u64::from_str_radix(&t.hash64, 16)?;
            ensure!(at + 8 <= o.virt && o.d[at..at + 8] == old.to_le_bytes(), "unexpected texture key on shader {i}");
            ensure!(offsets.insert(at, key).is_none_or(|prior| prior == key), "conflicting watch texture references");
        }
    }
    ensure!(!offsets.is_empty(), "missing watch textures");
    for (at, key) in offsets {
        o.d[at..at + 8].copy_from_slice(&key.to_le_bytes());
    }
    Ok(())
}

pub(super) fn verify(o: &Open, atlas: &Atlas) -> Result<()> {
    let shaders = drawable::find_shaders(&Resource { sys: o.d[..o.virt].to_vec(), gfx: Vec::new(), gfx_base: 0 });
    ensure!(shaders.len() == o.shaders.len(), "lost watch shader");
    for (i, old) in o.shaders.iter().enumerate().filter(|(i, _)| accepts(o, *i)) {
        let new = &shaders[i];
        ensure!(new.name_hash == old.name_hash && new.textures.len() == old.textures.len(), "lost watch textures");
        for (a, b) in old.textures.iter().zip(&new.textures) {
            let wanted = atlas.key(&a.param_hash).map(|k| format!("{k:016x}"));
            ensure!(
                a.param_hash == b.param_hash && b.hash64 == wanted.as_ref().unwrap_or(&a.hash64).as_str(),
                "watch material readback failed for {}",
                a.param_hash
            );
        }
    }
    Ok(())
}

pub(super) fn check_mesh(mesh: &Mesh, input: &Made) -> Result<()> {
    let uv = mesh.uv_set(UV).context("missing packed watch UV")?;
    ensure!(
        uv.len() == input.uv.len() && uv.iter().flatten().zip(input.uv.iter().flatten()).all(|(a, b)| (a - b).abs() <= 0.5001 / 8192.),
        "packed watch UV differs from source"
    );
    for i in 0..mesh.pos.len() {
        let weights = mesh.bones(i);
        ensure!(
            weights.iter().all(|&(b, _)| b < 4) && weights.iter().map(|&(_, w)| w as usize).sum::<usize>() == 255,
            "invalid watch weights"
        );
    }
    Ok(())
}

pub(super) fn slots(reader: &toc::Reader, game: &Path, places: &Places, fit: &str) -> Result<Value> {
    ensure!(sixng_core::outfit::is_fit(fit), "unknown fit");
    let mut found = BTreeMap::new();
    for name in places.0.keys().filter(|n| n.starts_with("watch") && !n.contains('+') && n.contains(&format!("_{fit}_"))) {
        let scan = || -> Result<Value> {
            let mut levels = BTreeMap::new();
            let mut second = true;
            for end in FILES {
                let path = places.0.get(&format!("{name}{end}")).context("missing file")?;
                let o = Open::read(reader, game, path)?;
                second &= o
                    .shaders
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| accepts(&o, *i))
                    .all(|(_, s)| s.textures.iter().any(|t| t.param_hash == SECOND));
                for (lod, (triangles, vertices)) in inspect(&o)? {
                    let key = format!("{}{}", end.strip_prefix('+').unwrap_or("base"), lod);
                    levels.insert(key, json!({"triangles":triangles,"vertices":vertices}));
                }
            }
            Ok(json!({"levels":levels,"specular2":second}))
        };
        found.insert(name, scan().unwrap_or_else(|e| json!({"unsupported":e.to_string()})));
    }
    Ok(json!(found))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_explicit_watch_trial() {
        let plan = |name: &str| serde_json::from_value::<Plan>(json!({"replaces":name,"watch":{"atlas":"face.png"}})).unwrap();
        let dir = Some(Path::new("."));
        let mut p = plan("watchtest_mr1_000");
        assert!(validate(&p, dir).is_ok());
        assert!(validate(&p, None).is_err());
        assert!(validate(&plan("bracelet_mr1_000"), dir).is_err());
        assert!(validate(&plan("watchtest_mr1_000+hi"), dir).is_err());
        p.body.push("hand".into());
        assert!(validate(&p, dir).is_err());
    }
    #[test]
    fn local_bounds_reject_wrist_proxy_and_placeholder() {
        assert!(local(([-0.02, -0.03, -1.04], [0.02, 0.03, -0.96])));
        assert!(!local(([-0.56, -0.15, 0.1], [-0.51, -0.08, 0.2])));
        assert!(!local(([0.; 3], [0.; 3])));
    }

    fn png(w: u32, h: u32, alpha: u8) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([128, 128, 255, alpha]));
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        buf.into_inner()
    }

    #[test]
    fn rejects_bad_atlases() {
        for bytes in [vec![0; 40], png(16, 32, 255), png(48, 48, 255), png(16, 16, 254)] {
            assert!(texture(DIFFUSE, bytes).is_err());
        }
    }

    #[test]
    fn separate_keys_and_mipped_bc5_normal() {
        let input = png(16, 16, 255);
        let face = texture(DIFFUSE, input.clone()).unwrap();
        let normal = texture(NORMAL, input.clone()).unwrap();
        assert_eq!(&*face.bytes, &input);
        assert_eq!(face.key, texture(DIFFUSE, input).unwrap().key);
        assert_ne!(face.key, normal.key);
        assert!(face.path.ends_with(".new.png") && normal.path.ends_with(".new.dds"));
        assert_eq!(&normal.bytes[..4], b"DDS ");
        assert_eq!(&normal.bytes[128..132], &83u32.to_le_bytes());
        assert_eq!(&normal.bytes[28..32], &5u32.to_le_bytes());
    }

    #[test]
    fn opaque_layouts_only() {
        let tex =
            |param: &str| drawable::TexRef { param: 0, param_hash: param.into(), hash64: "5d7a3a87cc19967d".into(), hash32: String::new() };
        let mut set = [DIFFUSE, NORMAL, PACKED, "cdb6a6b5"].map(tex).to_vec();
        assert!(opaque(&set));
        set.push(tex(SECOND));
        assert!(opaque(&set));
        set.push(tex(DIFFUSE));
        assert!(!opaque(&set));
        set.pop();
        set[3].hash64 = "1234".into();
        assert!(!opaque(&set));
        assert!(!opaque(&[DIFFUSE, SECOND, "2f4646cf", PACKED, "150ee289", "cdb6a6b5"].map(tex)));
    }

    #[test]
    fn packed_uv_and_bone_checks() {
        let input = Made { uv: vec![[0.25, 0.5]], ..Made::default() };
        let mut m = Mesh {
            pos: vec![[0.; 3]],
            idx: vec![],
            follows: None,
            streams: vec![
                Stream { slot: UV, format: 0x26, size: 4, data: vec![0, 8, 0, 16] },
                Stream { slot: 20, format: 0x1e, size: 4, data: vec![1, 0, 0, 0] },
                Stream { slot: 16, format: 0x1c, size: 4, data: vec![255, 0, 0, 0] },
            ],
        };
        assert!(check_mesh(&m, &input).is_ok());
        m.streams[0].data[0] = 1;
        assert!(check_mesh(&m, &input).is_err());
        m.streams[0].data[0] = 0;
        m.streams[1].data[0] = 4;
        assert!(check_mesh(&m, &input).is_err());
        m.streams[1].data[0] = 1;
        m.streams[2].data[0] = 254;
        assert!(check_mesh(&m, &input).is_err());
    }
}
