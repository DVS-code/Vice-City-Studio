//! Optional accessory trials. The ordinary garment, wheel and general mesh paths stay unchanged.
use super::*;

#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Options {
    pub(super) levels: BTreeMap<String, Level>,
    pub(super) exact: bool,
    /// A static source already placed by the artist, in the same space as its manual levels.
    pub(super) body_space: bool,
    reference: Option<PathBuf>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Level {
    pub(super) source: Option<PathBuf>,
    pub(super) factor: Option<usize>,
}

pub(super) struct Trial {
    pub(super) options: Options,
    dir: PathBuf,
    levels: BTreeMap<String, Value>,
    pub(super) reference: Option<Surface>,
}

impl Trial {
    pub(super) fn start(plan: &Plan, dir: Option<&Path>) -> Result<Option<Self>> {
        let Some(dir) = dir else {
            ensure!(plan.accessory_lod.is_none(), "accessoryLod requires --lod-preview with a new directory");
            return Ok(None);
        };
        let name = plan.replaces.to_ascii_lowercase();
        ensure!(
            !plan.in_place
                && !plan.whole
                && ["necklace", "bracelet", "watch", "rings", "earrings", "piercings"].iter().any(|s| name.starts_with(s)),
            "--lod-preview needs an accessory replacement"
        );
        let options = plan.accessory_lod.clone().unwrap_or_default();
        ensure!(!options.body_space || plan.watch.is_none(), "watches use local space");
        for (key, layer) in &options.levels {
            if let Some(n) = layer.factor {
                ensure!((1..=FINER).contains(&n), "{key}: experimental factor must be 1..={FINER}");
            }
        }
        let reference = options.reference.as_deref().map(Surface::read).transpose()?;
        std::fs::create_dir(dir).with_context(|| format!("new LOD directory {}", dir.display()))?;
        Ok(Some(Self { options, dir: dir.to_owned(), levels: BTreeMap::new(), reference }))
    }
    // Read the repacked buffers, not the pre-decimation GLB. Exclude the author's
    // one-triangle placeholders by keeping only the geometries actually assigned.
    pub(super) fn record(
        &mut self,
        o: &Open,
        key: &str,
        buffers: &[usize],
        expected: usize,
        factor: usize,
        stats: Value,
        manual: bool,
        watch: Option<&watch::Atlas>,
    ) -> Result<()> {
        let mut groups = Vec::new();
        let mut count = 0;
        let mut hits = 0;
        for (i, &index) in buffers.iter().enumerate() {
            let mesh = ms::read(&o.d, o.virt, o.l.buffers[index].g)?;
            ensure!(mesh.idx.iter().all(|&v| (v as usize) < mesh.pos.len()), "{key}: invalid index");
            if let Some(body) = &self.reference {
                hits += body.hits(&mesh.pos, &mesh.idx);
            }
            count += mesh.idx.len() / 3;
            groups.push(Group {
                name: format!("{key}_{i}"),
                material: Some("inspection".into()),
                rgba: if watch.is_some() { [1.; 4] } else { [0.86, 0.6, 0.25, 1.0] },
                nrm: (0..mesh.pos.len()).map(|v| mesh.normal(v).unwrap_or([0., 0., 1.])).collect(),
                uv: watch.and_then(|_| mesh.uv_set(28)),
                pos: mesh.pos,
                idx: mesh.idx,
                picture: watch.map(watch::Atlas::image),
                tag: None,
            });
        }
        ensure!(expected == count && count > 0, "{key}: invalid accessory readback");
        write_glb(&self.dir.join(format!("{key}.glb")), &groups, "VCS accessory inspection")?;
        self.levels.insert(
            key.to_owned(),
            json!({"manual":manual,"factor":factor,"triangles":count,
            "referencePairs":self.reference.as_ref().map(|_|hits),"fit":stats}),
        );
        Ok(())
    }
    pub(super) fn finish(self) -> Result<()> {
        for key in self.options.levels.keys() {
            ensure!(self.levels.contains_key(key), "no such accessory layer: {key}");
        }
        ensure!(!self.levels.is_empty(), "no accessory layers");
        std::fs::write(self.dir.join("levels.json"), serde_json::to_vec_pretty(&self.levels)?)?;
        Ok(())
    }
}

// A manual model is already in body space. Reuse the main palette and maps;
// assigning it the donor's box again would move e.g. a left ring to the right.
pub(super) fn manual(r: &Ready, path: &Path) -> Result<Made> {
    let mut src = gs::read(path)?;
    ensure!(src.bones.is_empty() && src.parts.iter().all(|p| p.skin.is_empty()), "manual LOD must be static");
    let faces = src.parts.iter().map(|p| p.idx.len()).sum::<usize>();
    src.placed = true;
    src.arms.clear();
    let plan: Plan = serde_json::from_value(json!({"replaces":"manual","colours":1}))?;
    let mut m = make(&plan, src, r.skel, boxed(r.made.pos.iter()))?;
    ensure!(!m.idx.is_empty() && m.pos.iter().flatten().all(|v| v.is_finite()), "empty or invalid manual mesh");
    ensure!(m.idx.len() == faces, "manual mesh was altered on import; use opaque geometry only");
    m.colours = r.made.colours.clone();
    // Transfer material and projection offset, while preserving the artist's geometry.
    let nearest: Vec<_> = m
        .pos
        .par_iter()
        .map(|&p| {
            let d = |v: usize| {
                let a = minus(r.made.pos[v], p);
                dot(a, a)
            };
            (0..r.made.pos.len()).min_by(|&a, &b| d(a).total_cmp(&d(b))).unwrap()
        })
        .collect();
    m.material = nearest.iter().map(|&i| r.made.material[i]).collect();
    m.under = nearest.iter().map(|&i| r.made.under.get(i) == Some(&true)).collect();
    m.below = r.made.below;
    m.lay = nearest
        .iter()
        .zip(&m.pos)
        .map(|(&i, p)| {
            let q = r.made.lay.get(i).unwrap_or(&r.made.pos[i]);
            std::array::from_fn(|k| p[k] + (q[k] - r.made.pos[i][k]))
        })
        .collect();
    Ok(m)
}

type Pieces = Vec<(Made, Vec<Vec<(u32, f32)>>)>;

// Local indices avoid asking meshopt to scan the entire necklace once per link.
struct Island {
    pos: Vec<V3>,
    original: Vec<usize>,
    idx: Vec<u32>,
    span: f32,
}
fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

fn islands(m: &Made) -> Vec<Island> {
    let (pos, idx) = (&m.pos, &m.idx);
    let mut parent: Vec<_> = (0..pos.len()).collect();
    let mut centres = HashMap::new();
    let welded: Vec<usize> = pos
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let point = p.map(|v| if v == 0.0 { 0 } else { v.to_bits() });
            *centres.entry((point, m.material[i], m.limb[i], m.under.get(i).copied())).or_insert(i)
        })
        .collect();
    let mut tris = Vec::new();
    for t in idx.chunks_exact(3) {
        let tri = [0, 1, 2].map(|k| welded[t[k] as usize]);
        if tri[0] == tri[1] || tri[1] == tri[2] || tri[2] == tri[0] {
            continue;
        }
        let a = root(&mut parent, tri[0]);
        for &v in &tri[1..] {
            let b = root(&mut parent, v);
            parent[b] = a;
        }
        tris.push(tri);
    }
    let mut parts = BTreeMap::<usize, Vec<usize>>::new();
    for t in tris {
        parts.entry(root(&mut parent, t[0])).or_default().extend(t);
    }
    let mut all: Vec<_> = parts
        .into_values()
        .map(|v| {
            let mut local = HashMap::new();
            let mut original = Vec::new();
            let idx = v
                .into_iter()
                .map(|i| {
                    *local.entry(i).or_insert_with(|| {
                        original.push(i);
                        (original.len() - 1) as u32
                    })
                })
                .collect();
            let pos: Vec<_> = original.iter().map(|&i| pos[i]).collect();
            let (a, b) = boxed(pos.iter());
            let d = minus(a, b);
            Island { pos, original, idx, span: dot(d, d).sqrt() }
        })
        .collect();
    all.sort_by(|a, b| b.span.total_cmp(&a.span));
    all
}

// Give each disconnected part a share before spending the rest on detail.
// Restart each attempt at the original geometry: repeated simplification used
// to destroy thin parts even when a larger budget was still available.
fn reduce(parts: &[Island], budget: usize, reserve: usize, protect: f32) -> Option<(Vec<u32>, usize)> {
    let mut left = budget;
    let major = parts.iter().take_while(|p| p.span >= parts[0].span * protect).count();
    let detail = budget.saturating_sub(major * 12);
    let small = reserve.min(detail / parts.len().max(1));
    let large = if protect > 0.3 { small } else { 12.min(budget.saturating_sub(small * (parts.len() - major)) / major.max(1)) };
    let mut sum: f32 = parts.iter().map(|p| p.span.powf(1.9)).sum();
    let mut out = Vec::new();
    let mut kept = 0;
    for (i, p) in parts.iter().enumerate() {
        let w = p.span.powf(1.9);
        let count = parts.len() - i;
        let main = major.saturating_sub(i);
        let floor = if i < major { large } else { small };
        let target = floor + ((left.saturating_sub(main * large + (count - main) * small) as f32 * w / sum.max(1e-18)).round() as usize);
        sum -= w;
        if target == 0 && p.span < parts[0].span * protect {
            continue;
        }
        let reduced;
        let indices = if p.idx.len() / 3 <= target {
            &p.idx
        } else {
            reduced = meshopt::simplify_decoder(&p.idx, &p.pos, target.max(1) * 3, 1.0, meshopt::SimplifyOptions::None, None);
            &reduced
        };
        if p.span >= parts[0].span * protect {
            // A clear reference check is meaningless if the ring or bail vanished.
            let (lo, hi) = boxed(indices.iter().map(|&v| &p.pos[v as usize]));
            if indices.len() / 3 > left || indices.len() < p.idx.len().min(9) || dot(minus(hi, lo), minus(hi, lo)) < (0.64 * p.span).powi(2)
            {
                return None;
            }
        }
        if indices.is_empty() || indices.len() / 3 > left || indices.len() == 6 && p.idx.len() > 6 {
            // Under severe pressure keep the most visible facet of a small setting.
            // Do not consume the last slot with a collapsed double-sided triangle.
            if left > 0 && target > 0 && p.span < parts[0].span * protect {
                let area = |t: &[u32]| {
                    let [a, b, c] = [0, 1, 2].map(|i| p.pos[t[i] as usize]);
                    let n = cross(minus(b, a), minus(c, a));
                    dot(n, n)
                };
                if let Some(t) = p.idx.chunks_exact(3).max_by(|a, b| area(a).total_cmp(&area(b))) {
                    out.extend(t.iter().map(|&i| p.original[i as usize] as u32));
                    kept += 1;
                    left -= 1;
                }
            }
            continue;
        }
        kept += 1;
        left -= indices.len() / 3;
        out.extend(indices.iter().map(|&i| p.original[i as usize] as u32));
    }
    Some((out, kept))
}

pub(super) fn fit(
    m: &Made,
    weights: &[Vec<(u32, f32)>],
    caps: &[(usize, usize)],
    exact: bool,
    key: &str,
    reference: Option<&Surface>,
) -> Result<(Pieces, Value)> {
    let triangles = caps.iter().map(|c| c.0).sum::<usize>();
    let vertices = caps.iter().map(|c| c.1).sum::<usize>();
    ensure!(
        !m.idx.is_empty() && m.idx.iter().all(|&i| (i as usize) < m.pos.len()) && m.pos.iter().flatten().all(|p| p.is_finite()),
        "{key}: invalid source"
    );
    let all: Vec<_> = (0..m.pos.len()).collect();
    let parts = islands(m);
    ensure!(!parts.is_empty(), "{key}: no usable triangles");
    let accept = |idx: &[u32], kept: usize, attempt: usize| {
        if idx.is_empty() || idx.len() / 3 > triangles {
            return None;
        }
        let (from, back, idx) = sided(m, &all, idx);
        if from.len() > vertices {
            return None;
        }
        let pieces = cut(m, weights, &from, &back, &idx, caps)?;
        let buffers: Vec<_> = pieces
            .iter()
            .zip(caps)
            .map(|((piece, _), &(t, v))| json!({"triangles":piece.idx.len()/3,"vertices":piece.pos.len(),"triangleCap":t,"vertexCap":v}))
            .collect();
        let used: usize = pieces.iter().map(|(part, _)| part.pos.len()).sum();
        Some((
            pieces,
            json!({"input":m.idx.len()/3,"triangleCap":triangles,"vertexCap":vertices,
            "buffers":buffers,"usedVertices":used,"components":parts.len(),"retained":kept,"attempt":attempt}),
        ))
    };
    if let Some(result) = accept(&m.idx, parts.len(), 0) {
        return Ok(result);
    }
    ensure!(
        !exact,
        "{key}: exact mesh ({} triangles) does not fit {triangles} triangles, {vertices} vertices after seams and splitting",
        m.idx.len() / 3
    );
    let mut best = None;
    let mut score = (false, 0, 0, 0);
    // First protect medium-sized ornaments as well. Only relax if no split fits.
    for protect in [0.3, 0.5] {
        let mut budget = triangles;
        for attempt in 1..=28 {
            if budget == 0 {
                break;
            }
            let reserve = if budget >= parts.len() * 8 { 4 } else { 1 };
            let limit = budget;
            budget = budget * 9 / 10;
            let reserve = if attempt % 2 == 0 && reserve == 1 { 0 } else { reserve };
            let Some((idx, kept)) = reduce(&parts, limit, reserve, protect) else {
                continue;
            };
            if let Some(candidate) = accept(&idx, kept, attempt) {
                let hits = reference.map_or(0, |s| s.hits(&m.pos, &idx));
                let clear = hits == 0;
                let rank = (clear, usize::MAX - hits, kept, idx.len());
                if rank > score {
                    score = rank;
                    best = Some(candidate);
                }
                if clear && kept == parts.len() {
                    break;
                }
                // Don't shrink intentional intersections (e.g. the post of a stud).
                if !clear && reference.is_some_and(|s| s.hits(&m.pos, &m.idx) > 0) {
                    break;
                }
            }
        }
        if best.is_some() {
            break;
        }
    }
    best.with_context(|| format!("{key}: cannot preserve the main components within budget; supply a manual LOD"))
}

// A static triangle-pair check. The supplied reference uses the same axes and
// metre scale as a manual LOD. No body data is included in the output GLBs.
type Tri = [V3; 3];
struct Face {
    p: Tri,
    lo: V3,
    hi: V3,
}
impl Face {
    fn new(p: Tri) -> Self {
        let (lo, hi) = boxed(p.iter());
        Self { p, lo, hi }
    }
    fn overlaps(&self, b: &Self) -> bool {
        if (0..3).any(|i| self.lo[i] > b.hi[i] || self.hi[i] < b.lo[i]) {
            return false;
        }
        let edges = |p: Tri| [minus(p[1], p[0]), minus(p[2], p[1]), minus(p[0], p[2])];
        let a1 = edges(self.p);
        let b1 = edges(b.p);
        let na = cross(a1[0], a1[1]);
        let nb = cross(b1[0], b1[1]);
        let separate = |n: V3| {
            let proj = |tri: Tri| {
                let v = tri.map(|p| dot(n, minus(p, self.p[0])));
                (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]))
            };
            let (l, h) = proj(self.p);
            let (s, t) = proj(b.p);
            h < s || t < l
        };
        if separate(na) || separate(nb) {
            return false;
        }
        // In-plane separating axes also cover coplanar triangles.
        for e in a1 {
            if separate(cross(e, na)) {
                return false;
            }
            for f in b1 {
                if separate(cross(e, f)) {
                    return false;
                }
            }
        }
        !b1.iter().any(|&e| separate(cross(e, nb)))
    }
}

pub(super) struct Surface(Vec<Face>);
impl Surface {
    fn read(path: &Path) -> Result<Self> {
        let src = gs::read(path)?;
        let mut faces = Vec::new();
        for p in src.parts {
            ensure!(p.idx.iter().all(|&i| (i as usize) < p.pos.len()), "invalid reference index");
            ensure!(p.pos.iter().flatten().all(|v| v.is_finite()), "invalid reference position");
            for t in p.idx.chunks_exact(3) {
                let pts = [0, 1, 2].map(|i| to_game(p.pos[t[i] as usize]));
                faces.push(Face::new(pts));
            }
        }
        ensure!(!faces.is_empty(), "empty fitting reference");
        faces.sort_by(|a, b| a.lo[0].total_cmp(&b.lo[0]));
        Ok(Self(faces))
    }
    fn hits(&self, pos: &[V3], idx: &[u32]) -> usize {
        idx.par_chunks_exact(3)
            .map(|t| {
                let a = Face::new([0, 1, 2].map(|i| pos[t[i] as usize]));
                let n = self.0.partition_point(|f| f.lo[0] <= a.hi[0]);
                self.0[..n].iter().filter(|b| a.overlaps(b)).count()
            })
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Made {
        let mut pos = vec![];
        let mut idx = vec![];
        for j in 0..16 {
            let (s, c) = (j as f32 * std::f32::consts::TAU / 16.).sin_cos();
            for (k, (r, h)) in [(2., 0.), (2., 1.), (1., 1.), (1., 0.)].into_iter().enumerate() {
                pos.push([c * r, s * r, h]);
                let a = 4 * j + k as u32;
                let b = 4 * j + (k as u32 + 1) % 4;
                idx.extend([a, b, (a + 4) % 64, b, (b + 4) % 64, (a + 4) % 64]);
            }
        }
        pos.extend([[0., 0., 2.], [0.1, 0., 2.], [0., 0.1, 2.]]);
        idx.extend([64, 65, 66]);
        let n = pos.len();
        Made {
            pos,
            idx,
            nrm: vec![[0., 0., 1.]; n],
            uv: vec![[0.; 2]; n],
            material: vec![0; n],
            limb: vec![None; n],
            colours: vec![[1, 2, 3]],
            posed: false,
            back: vec![],
            lay: vec![],
            under: vec![],
            below: [0.; 2],
            own: vec![],
            ends: vec![],
        }
    }

    #[test]
    fn exact_checks_vertices_splits_and_faces() {
        let m = sample();
        let w = vec![vec![(1, 1.)]; m.pos.len()];
        let fits = |caps: &[(usize, usize)]| fit(&m, &w, caps, true, "test", None);
        let (_, v) = fits(&[(129, 67)]).unwrap();
        assert_eq!(v["attempt"], 0);
        assert!(fits(&[(129, 66)]).is_err());
        assert!(fits(&[(128, 67)]).is_err());
        assert!(fits(&[(64, 32), (65, 35)]).is_err());
        assert!(fits(&[(64, 66), (65, 67)]).is_ok());
    }

    #[test]
    fn keeps_band_and_small_setting_within_both_caps() {
        let m = sample();
        let w = vec![vec![(1, 1.)]; m.pos.len()];
        let run = || fit(&m, &w, &[(72, 48)], false, "test", None).unwrap();
        let (a, v) = run();
        assert_eq!(v["retained"], 2);
        assert!(a[0].0.pos.len() <= 48 && a[0].0.idx.len() <= 216);
        assert!(a[0].0.pos.iter().any(|p| p[2] == 2.));
        assert_eq!(a[0].0.idx, run().0[0].0.idx);
        assert!(fit(&m, &w, &[(1, 3)], false, "test", None).is_err());
    }

    #[test]
    fn extreme_budgets_never_overdraw() {
        let m = sample();
        let parts = islands(&m);
        for n in 0..=130 {
            if let Some((idx, _)) = reduce(&parts, n, 4, 0.3) {
                assert!(idx.len() <= 3 * n);
            }
        }
    }

    #[test]
    fn static_contact_handles_coplanar_and_crossing_faces() {
        let a = Face::new([[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]]);
        assert!(a.overlaps(&a));
        assert!(!a.overlaps(&Face::new([[1.5, 1.5, 0.], [2., 1.5, 0.], [1.5, 2., 0.]])));
        assert!(a.overlaps(&Face::new([[0.5, 0.5, -1.], [0.5, 0.5, 1.], [0.5, 1., 0.]])));
        assert!(!a.overlaps(&Face::new([[0., 0., 1.], [2., 0., 1.], [0., 2., 1.]])));
    }

    #[test]
    fn body_space_is_explicit_and_excludes_watch_space() {
        let p: Plan = serde_json::from_value(json!({
            "replaces":"watch_mr1_000", "watch":{"atlas":"dial.png"}, "accessoryLod":{"bodySpace":true}
        })).unwrap();
        assert!(p.accessory_lod.as_ref().unwrap().body_space);
        assert!(!Options::default().body_space);
        assert!(Trial::start(&p, Some(Path::new("."))).err().unwrap().to_string().contains("local space"));
    }

    #[test]
    fn trial_is_opt_in_and_rejects_invalid_plans() {
        let mut plan: Plan = serde_json::from_value(json!({"replaces":"shirt"})).unwrap();
        assert!(Trial::start(&plan, None).unwrap().is_none());
        let dir = Some(Path::new("."));
        assert!(Trial::start(&plan, dir).err().unwrap().to_string().contains("accessory replacement"));
        plan.replaces = "ringssignet".into();
        for n in [0, FINER + 1] {
            plan.accessory_lod = Some(serde_json::from_value(json!({"levels":{"base1":{"factor":n}}})).unwrap());
            assert!(Trial::start(&plan, None).is_err());
            assert!(Trial::start(&plan, dir).err().unwrap().to_string().contains("factor"));
        }
        assert!(serde_json::from_value::<Options>(json!({"levels":{"base1":{"factors":2}}})).is_err());
    }
}
