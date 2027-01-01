//! Colour maths, regions, limits and the measures of one capture.

use crate::Error;
use crate::json::{Json, obj};
use crate::png::{self, Image};
use std::collections::HashSet;

/// Method used for the colour-blind simulation.
pub const CVD_METHOD: &str =
    "Machado, Oliveira and Fernandes (2009), severity 1.0, matrices applied to linear-light RGB";
/// Source of the colour-blind simulation method.
pub const CVD_SOURCE_URL: &str =
    "https://www.inf.ufrgs.br/~oliveira/pubs_files/CVD_Simulation/CVD_Simulation.html";
const MAX_REGIONS: usize = 1000;
const SILHOUETTE_EDGE: f64 = 0.05;
const PATH_SD_FULL: f64 = 0.25;

type Rgb = [f64; 3];

const CVD: [(&str, [[f64; 3]; 3]); 3] = [
    (
        "protanopia",
        [
            [0.152_286, 1.052_583, -0.204_868],
            [0.114_503, 0.786_281, 0.099_216],
            [-0.003_882, -0.048_116, 1.051_998],
        ],
    ),
    (
        "deuteranopia",
        [
            [0.367_322, 0.860_646, -0.227_968],
            [0.280_085, 0.672_501, 0.047_413],
            [-0.011_820, 0.042_940, 0.968_881],
        ],
    ),
    (
        "tritanopia",
        [
            [1.255_528, -0.076_749, -0.178_779],
            [-0.078_411, 0.930_809, 0.147_602],
            [0.004_733, 0.691_367, 0.303_900],
        ],
    ),
];

fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(l: f64) -> f64 {
    if l <= 0.003_130_8 {
        12.92 * l
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    }
}

fn to_u8(x: f64) -> u8 {
    let v = x.round().clamp(0.0, 255.0);
    let mut lo = 0u8;
    for k in (0..8).rev() {
        let c = lo | (1u8 << k);
        if f64::from(c) <= v {
            lo = c;
        }
    }
    lo
}

fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn r4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

fn num(x: f64) -> Json {
    Json::Num(x)
}

fn opt(x: Option<f64>) -> Json {
    x.map_or(Json::Null, Json::Num)
}

/// Cuts a string to at most `n` characters.
#[must_use]
pub fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn lum(c: Rgb) -> f64 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn ratio_lum(a: f64, b: f64) -> f64 {
    let (hi, lo) = if a >= b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

fn ratio(a: Rgb, b: Rgb) -> f64 {
    ratio_lum(lum(a), lum(b))
}

fn dist(a: Rgb, b: Rgb) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn lin8(c: [u8; 3]) -> Rgb {
    let f = |v: u8| srgb_to_linear(f64::from(v) / 255.0);
    [f(c[0]), f(c[1]), f(c[2])]
}

/// WCAG 2 contrast ratio of two sRGB colours, computed on linear-light relative luminance.
#[must_use]
pub fn contrast_ratio(a: [u8; 3], b: [u8; 3]) -> f64 {
    ratio(lin8(a), lin8(b))
}

/// Parses a whole `#RRGGBB` colour.
///
/// # Errors
///
/// Returns `bad-color` unless the text is exactly `#` followed by six hexadecimal digits.
pub fn parse_hex(s: &str) -> Result<[u8; 3], Error> {
    let b = s.as_bytes();
    if b.len() != 7 || b[0] != b'#' || !b[1..].iter().all(u8::is_ascii_hexdigit) {
        return Err(Error::new("bad-color", "expected a colour like #RRGGBB"));
    }
    let p = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).unwrap_or(0);
    Ok([p(1), p(3), p(5)])
}

fn mean(px: &[Rgb], mask: &[bool]) -> Option<Rgb> {
    let mut s = [0.0f64; 3];
    let mut n = 0usize;
    for (p, m) in px.iter().zip(mask) {
        if *m {
            s = [s[0] + p[0], s[1] + p[1], s[2] + p[2]];
            n += 1;
        }
    }
    if n == 0 {
        None
    } else {
        let d = count(n);
        Some([s[0] / d, s[1] / d, s[2] / d])
    }
}

/// A finding of the report.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub(crate) rule: String,
    pub(crate) severity: &'static str,
    pub(crate) subject: String,
    pub(crate) value: Json,
    pub(crate) limit: Json,
    pub(crate) message: String,
}

impl Finding {
    /// Builds a finding; `severity` is `info`, `warning` or `error`.
    #[must_use]
    pub fn new(
        rule: &str,
        severity: &'static str,
        subject: &str,
        value: Json,
        limit: Json,
        message: impl Into<String>,
    ) -> Self {
        Self {
            rule: rule.to_string(),
            severity,
            subject: subject.to_string(),
            value,
            limit,
            message: message.into(),
        }
    }

    /// The rule name, for example `silhouette-close`.
    #[must_use]
    pub fn rule(&self) -> &str {
        &self.rule
    }

    /// The severity: `info`, `warning` or `error`.
    #[must_use]
    pub fn severity(&self) -> &str {
        self.severity
    }

    pub(crate) fn to_json(&self) -> Json {
        let text = |s: &str, fallback: &str| {
            if s.is_empty() {
                fallback.to_string()
            } else {
                clip(s, 300)
            }
        };
        obj(vec![
            ("rule", Json::Str(clip(&self.rule, 120))),
            ("severity", Json::Str(self.severity.to_string())),
            ("subject", Json::Str(text(&self.subject, "unknown"))),
            ("value", self.value.clone()),
            ("limit", self.limit.clone()),
            ("message", Json::Str(text(&self.message, "no message"))),
        ])
    }
}

fn no_limit(path: &str) -> Finding {
    Finding::new(
        "no-limit",
        "error",
        &format!("limits.{path}"),
        Json::Null,
        Json::Null,
        format!("limit {path} is missing from the limits file"),
    )
}

/// Weights and scales of the clarity index, read from the limits file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IndexCfg {
    pub(crate) wc: f64,
    pub(crate) ws: f64,
    pub(crate) wp: f64,
    pub(crate) cfull: f64,
    pub(crate) sfull: f64,
}

impl IndexCfg {
    /// Index weights as a JSON object.
    #[must_use]
    pub fn weights_json(&self) -> Json {
        obj(vec![
            ("contrast", num(self.wc)),
            ("silhouette", num(self.ws)),
            ("path", num(self.wp)),
            ("contrast_full", num(self.cfull)),
            ("silhouette_full", num(self.sfull)),
        ])
    }
}

/// The limits of the limits file; a `None` field was missing from the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    pub(crate) min_ub: Option<f64>,
    pub(crate) min_text: Option<f64>,
    pub(crate) min_sil: Option<f64>,
    pub(crate) sil_size: Option<usize>,
    pub(crate) floor: Option<f64>,
    pub(crate) index: Option<IndexCfg>,
}

fn fetch(root: &Json, path: &[&str], f: &mut Vec<Finding>) -> Result<Option<f64>, Error> {
    let mut cur = Some(root);
    for k in path {
        cur = cur.and_then(|c| c.get(k));
    }
    match cur {
        None | Some(Json::Null) => {
            f.push(no_limit(&path.join(".")));
            Ok(None)
        }
        Some(Json::Num(n)) if n.is_finite() && *n >= 0.0 => Ok(Some(*n)),
        _ => Err(Error::new(
            "invalid-limits",
            format!("limit {} must be a non-negative number", path.join(".")),
        )),
    }
}

/// Reads the limits file. Missing limits become `no-limit` findings.
///
/// # Errors
///
/// Returns `invalid-limits` when a present value has the wrong type or range.
pub fn read_limits(root: &Json) -> Result<(Limits, Vec<Finding>), Error> {
    let invalid = |m: &str| Error::new("invalid-limits", m);
    if !matches!(root, Json::Obj(_)) {
        return Err(invalid("the limits file must be a JSON object"));
    }
    let mut f = Vec::new();
    let min_ub = fetch(root, &["min_unit_background_contrast"], &mut f)?;
    let min_text = fetch(root, &["min_text_contrast"], &mut f)?;
    let min_sil = fetch(root, &["min_silhouette_difference"], &mut f)?;
    let floor = fetch(root, &["unit_floor_distance"], &mut f)?;
    let size = fetch(root, &["silhouette_size"], &mut f)?;
    let sil_size = match size {
        None => None,
        Some(v) => {
            let n = Json::Num(v)
                .as_u32()
                .filter(|n| (2..=64).contains(n))
                .ok_or_else(|| invalid("silhouette_size must be an integer from 2 to 64"))?;
            Some(usize::try_from(n).unwrap_or(2))
        }
    };
    let formula_ok = match root.get("index").and_then(|i| i.get("formula")) {
        None | Some(Json::Null) => {
            f.push(no_limit("index.formula"));
            false
        }
        Some(Json::Str(s)) if s == "weighted_sum" => true,
        _ => return Err(invalid("index.formula must be weighted_sum")),
    };
    let wc = fetch(root, &["index", "weights", "contrast"], &mut f)?;
    let ws = fetch(root, &["index", "weights", "silhouette"], &mut f)?;
    let wp = fetch(root, &["index", "weights", "path"], &mut f)?;
    let cfull = fetch(root, &["index", "contrast_full"], &mut f)?;
    let sfull = fetch(root, &["index", "silhouette_full"], &mut f)?;
    let index = match (formula_ok, wc, ws, wp, cfull, sfull) {
        (true, Some(wc), Some(ws), Some(wp), Some(cfull), Some(sfull)) => {
            if cfull <= 1.0 || sfull <= 0.0 {
                return Err(invalid(
                    "index.contrast_full must exceed 1 and silhouette_full must be positive",
                ));
            }
            Some(IndexCfg {
                wc,
                ws,
                wp,
                cfull,
                sfull,
            })
        }
        _ => None,
    };
    let limits = Limits {
        min_ub,
        min_text,
        min_sil,
        sil_size,
        floor,
        index,
    };
    Ok((limits, f))
}

impl Limits {
    /// The index configuration, when complete.
    #[must_use]
    pub fn index_cfg(&self) -> Option<&IndexCfg> {
        self.index.as_ref()
    }
}

/// Kind of a region.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A game unit (character, enemy).
    Unit,
    /// A walkable path.
    Path,
    /// The background or floor.
    Background,
    /// An interface element holding text.
    Interface,
}

impl Kind {
    fn parse(s: &str) -> Result<Kind, Error> {
        match s {
            "unit" => Ok(Kind::Unit),
            "path" => Ok(Kind::Path),
            "background" => Ok(Kind::Background),
            "interface" => Ok(Kind::Interface),
            _ => Err(Error::new(
                "invalid-regions",
                "kind must be unit, path, background or interface",
            )),
        }
    }
}

#[derive(Debug, Clone)]
enum Shape {
    Rect([usize; 4]),
    Mask { w: usize, h: usize, bits: Vec<bool> },
}

/// A named region of a capture: a rectangle or a PNG mask.
#[derive(Debug, Clone)]
pub struct Region {
    pub(crate) kind: Kind,
    pub(crate) name: String,
    shape: Shape,
}

impl Region {
    /// The region name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Per-pixel coverage of a `w` by `h` capture.
    ///
    /// # Errors
    ///
    /// Returns `mask-size` when a mask does not have the capture size.
    pub fn coverage(&self, w: usize, h: usize) -> Result<Vec<bool>, Error> {
        let mut m = vec![false; w * h];
        match &self.shape {
            Shape::Rect([rx, ry, rw, rh]) => {
                for y in (*ry).min(h)..ry.saturating_add(*rh).min(h) {
                    for x in (*rx).min(w)..rx.saturating_add(*rw).min(w) {
                        m[y * w + x] = true;
                    }
                }
            }
            Shape::Mask { w: mw, h: mh, bits } => {
                if *mw != w || *mh != h {
                    return Err(Error::new(
                        "mask-size",
                        format!(
                            "mask of region {} does not match the capture size",
                            clip(&self.name, 60)
                        ),
                    ));
                }
                m.copy_from_slice(bits);
            }
        }
        Ok(m)
    }
}

fn inv(m: &str) -> Error {
    Error::new("invalid-regions", m)
}

fn rect_shape(r: &Json) -> Result<Shape, Error> {
    let a = r
        .as_arr()
        .filter(|a| a.len() == 4)
        .ok_or_else(|| inv("rect must be [x, y, width, height]"))?;
    let mut v = [0usize; 4];
    for (slot, j) in v.iter_mut().zip(a) {
        let n = j
            .as_u32()
            .ok_or_else(|| inv("rect values must be non-negative integers"))?;
        *slot = usize::try_from(n).unwrap_or(0);
    }
    if v[2] == 0 || v[3] == 0 {
        return Err(inv("rect width and height must be positive"));
    }
    Ok(Shape::Rect(v))
}

/// Parses a regions file (`zones.json`); `read` loads mask files by relative path.
///
/// # Errors
///
/// Returns `invalid-regions` (or the error of `read` or the PNG decoder) for a malformed file.
pub fn parse_regions(
    text: &str,
    read: &dyn Fn(&str) -> Result<Vec<u8>, Error>,
) -> Result<Vec<Region>, Error> {
    let root = Json::parse(text)?;
    let list = root
        .get("regions")
        .and_then(Json::as_arr)
        .ok_or_else(|| inv("a regions array is required"))?;
    if list.len() > MAX_REGIONS {
        return Err(inv("too many regions"));
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in list {
        let kind = Kind::parse(item.get("kind").and_then(Json::as_str).unwrap_or(""))?;
        let name = item
            .get("name")
            .and_then(Json::as_str)
            .filter(|n| !n.is_empty() && n.chars().count() <= 120)
            .ok_or_else(|| inv("every region needs a name of 1 to 120 characters"))?
            .to_string();
        if !seen.insert((kind, name.clone())) {
            return Err(inv("duplicate region name"));
        }
        let shape = match (item.get("rect"), item.get("mask")) {
            (Some(r), None) => rect_shape(r)?,
            (None, Some(m)) => {
                let p = m.as_str().ok_or_else(|| inv("mask must be a file path"))?;
                let img = png::decode(&read(p)?)?;
                let bits = img
                    .rgb
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|c| u16::from(c[0]) + u16::from(c[1]) + u16::from(c[2]) > 381)
                    .collect();
                Shape::Mask {
                    w: img.width,
                    h: img.height,
                    bits,
                }
            }
            _ => return Err(inv("exactly one of rect or mask is required")),
        };
        out.push(Region { kind, name, shape });
    }
    Ok(out)
}

/// Result of measuring one capture.
#[derive(Debug, Clone)]
pub struct Analysis {
    pub(crate) index: Option<f64>,
    pub(crate) findings: Vec<Finding>,
    pub(crate) detail: Json,
    pub(crate) greyscale: Vec<u8>,
    pub(crate) zones: Vec<u8>,
}

impl Analysis {
    /// The clarity index (0 to 100), or `None` when it cannot be computed.
    #[must_use]
    pub fn index(&self) -> Option<f64> {
        self.index
    }

    /// Findings of this capture.
    #[must_use]
    pub fn findings(&self) -> &[Finding] {
        &self.findings
    }

    /// Detailed measures (the per-capture entry of `legibility.json`).
    #[must_use]
    pub fn detail(&self) -> &Json {
        &self.detail
    }
}

struct Unit {
    name: String,
    mask: Vec<bool>,
    mean: Rgb,
}

struct Ctx<'a> {
    w: usize,
    h: usize,
    px: Vec<Rgb>,
    rgb: &'a [u8],
    lim: &'a Limits,
    bg: Option<Rgb>,
    path: Option<Rgb>,
    units: Vec<Unit>,
}

struct Contrasts {
    ub: Vec<(String, f64)>,
    up: Vec<(String, f64)>,
    pb: Option<f64>,
}

fn below(f: &mut Vec<Finding>, rule: &str, subject: &str, r: f64, min: Option<f64>, what: &str) {
    if let Some(m) = min
        && r < m
    {
        f.push(Finding::new(
            rule,
            "warning",
            subject,
            num(r2(r)),
            num(m),
            format!("contrast {what} is {r:.2}, below the limit {m:.2}"),
        ));
    }
}

fn contrasts(c: &Ctx<'_>, f: &mut Vec<Finding>) -> Contrasts {
    let (mut ub, mut up) = (Vec::new(), Vec::new());
    for u in &c.units {
        if let Some(bg) = c.bg {
            let r = ratio(u.mean, bg);
            ub.push((u.name.clone(), r));
            below(
                f,
                "unit-low-contrast",
                &u.name,
                r,
                c.lim.min_ub,
                "of the unit against the background",
            );
        }
        if let Some(p) = c.path {
            let r = ratio(u.mean, p);
            up.push((u.name.clone(), r));
            below(
                f,
                "unit-path-low-contrast",
                &u.name,
                r,
                c.lim.min_ub,
                "of the unit against the path",
            );
        }
        if let Some(fl) = c.lim.floor {
            let d = [c.bg, c.path]
                .iter()
                .flatten()
                .map(|x| dist(u.mean, *x))
                .fold(f64::INFINITY, f64::min);
            if d < fl {
                f.push(Finding::new(
                    "unit-floor-match",
                    "warning",
                    &u.name,
                    num(r4(d)),
                    num(fl),
                    format!("unit {} has the floor colour", clip(&u.name, 100)),
                ));
            }
        }
    }
    let pb = match (c.bg, c.path) {
        (Some(b), Some(p)) => Some(ratio(b, p)),
        _ => None,
    };
    Contrasts { ub, up, pb }
}

fn grid(ctx: &Ctx<'_>, unit: &Unit, size: usize) -> Vec<bool> {
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
    for (i, inside) in unit.mask.iter().enumerate() {
        if *inside {
            let (x, y) = (i % ctx.w, i / ctx.w);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
    let on = |i: usize| {
        unit.mask[i]
            && ctx
                .bg
                .is_none_or(|floor| dist(ctx.px[i], floor) > SILHOUETTE_EDGE)
    };
    let any = (0..unit.mask.len()).any(on);
    let mut out = Vec::with_capacity(size * size);
    for gy in 0..size {
        for gx in 0..size {
            let sx = x0 + ((2 * gx + 1) * bw) / (2 * size);
            let sy = y0 + ((2 * gy + 1) * bh) / (2 * size);
            let i = sy * ctx.w + sx;
            out.push(unit.mask[i] && (!any || on(i)));
        }
    }
    out
}

fn silhouettes(ctx: &Ctx<'_>, findings: &mut Vec<Finding>) -> Vec<(String, String, f64)> {
    let mut pairs = Vec::new();
    let Some(size) = ctx.lim.sil_size else {
        return pairs;
    };
    let grids: Vec<Vec<bool>> = ctx.units.iter().map(|u| grid(ctx, u, size)).collect();
    for (i, first) in grids.iter().enumerate() {
        for (j, second) in grids.iter().enumerate().skip(i + 1) {
            let cells = first.iter().zip(second).filter(|(a, b)| a != b).count();
            let diff = count(cells) / count(size * size);
            let (left, right) = (&ctx.units[i].name, &ctx.units[j].name);
            if let Some(min) = ctx.lim.min_sil
                && diff < min
            {
                findings.push(Finding::new(
                    "silhouette-close",
                    "warning",
                    &format!("{} and {}", clip(left, 100), clip(right, 100)),
                    num(r4(diff)),
                    num(min),
                    format!(
                        "silhouettes of {} and {} differ by {diff:.4}, below min_silhouette_difference {min}",
                        clip(left, 80),
                        clip(right, 80)
                    ),
                ));
            }
            pairs.push((left.clone(), right.clone(), diff));
        }
    }
    pairs
}

fn key(p: &[u8]) -> usize {
    (usize::from(p[0] >> 4) << 8) | (usize::from(p[1] >> 4) << 4) | usize::from(p[2] >> 4)
}

fn text_contrast(c: &Ctx<'_>, mask: &[bool]) -> Option<f64> {
    let mut hist = vec![0u32; 4096];
    let mut keys = Vec::new();
    for (i, m) in mask.iter().enumerate() {
        if *m {
            let k = key(&c.rgb[3 * i..3 * i + 3]);
            hist[k] += 1;
            keys.push((i, k));
        }
    }
    let (mut mode, mut best) = (0usize, 0u32);
    for (k, n) in hist.iter().enumerate() {
        if *n > best {
            best = *n;
            mode = k;
        }
    }
    if best == 0 {
        return None;
    }
    let (mut sum, mut cnt) = (0.0, 0usize);
    for (i, k) in &keys {
        if *k == mode {
            sum += lum(c.px[*i]);
            cnt += 1;
        }
    }
    let ybg = sum / count(cnt);
    let maxd = keys
        .iter()
        .map(|(i, _)| (lum(c.px[*i]) - ybg).abs())
        .fold(0.0, f64::max);
    if maxd < 1e-6 {
        return None;
    }
    let (mut ts, mut tn) = (0.0, 0usize);
    for (i, _) in &keys {
        let y = lum(c.px[*i]);
        if (y - ybg).abs() >= maxd / 2.0 {
            ts += y;
            tn += 1;
        }
    }
    Some(ratio_lum(ts / count(tn), ybg))
}

fn texts(c: &Ctx<'_>, regions: &[Region], cov: &[Vec<bool>], f: &mut Vec<Finding>) -> Json {
    let mut list: Vec<(&Region, &Vec<bool>)> = regions
        .iter()
        .zip(cov)
        .filter(|(r, _)| r.kind == Kind::Interface)
        .collect();
    list.sort_by(|a, b| a.0.name.cmp(&b.0.name));
    let mut out = Vec::new();
    for (r, m) in list {
        let t = text_contrast(c, m);
        match t {
            Some(v) => below(
                f,
                "low-contrast",
                &r.name,
                v,
                c.lim.min_text,
                "of the text against its real background",
            ),
            None => f.push(Finding::new(
                "text-not-measured",
                "info",
                &r.name,
                Json::Null,
                Json::Null,
                "the region has no text pixel that differs from its background",
            )),
        }
        out.push((r.name.clone(), opt(t.map(r2))));
    }
    Json::Obj(out)
}

fn cvd(c: &Ctx<'_>, f: &mut Vec<Finding>) -> Json {
    let mut sims = Vec::new();
    for (name, m) in CVD {
        let apply = |x: Rgb| -> Rgb {
            let row = |r: &[f64; 3]| (r[0] * x[0] + r[1] * x[1] + r[2] * x[2]).clamp(0.0, 1.0);
            [row(&m[0]), row(&m[1]), row(&m[2])]
        };
        let mut per = Vec::new();
        if let Some(bg) = c.bg {
            for u in &c.units {
                let r = ratio(apply(u.mean), apply(bg));
                per.push((u.name.clone(), num(r2(r))));
                below(
                    f,
                    "cvd-low-contrast",
                    &format!("{} ({name})", clip(&u.name, 100)),
                    r,
                    c.lim.min_ub,
                    &format!("of the unit against the background under {name}"),
                );
            }
        }
        sims.push((name.to_string(), Json::Obj(per)));
    }
    Json::Obj(sims)
}

fn cleanliness(px: &[Rgb], mask: &[bool]) -> Option<f64> {
    let ys: Vec<f64> = px
        .iter()
        .zip(mask)
        .filter(|(_, m)| **m)
        .map(|(p, _)| lum(*p))
        .collect();
    if ys.len() < 2 {
        return None;
    }
    let n = count(ys.len());
    let mean_y = ys.iter().sum::<f64>() / n;
    let var = ys.iter().map(|y| (y - mean_y).powi(2)).sum::<f64>() / n;
    Some((1.0 - var.sqrt() / PATH_SD_FULL).clamp(0.0, 1.0))
}

fn compute_index(
    lim: &Limits,
    con: &Contrasts,
    pairs: &[(String, String, f64)],
    clean: Option<f64>,
) -> Option<f64> {
    let ix = lim.index.as_ref()?;
    let cl = clean?;
    if con.ub.is_empty() || pairs.is_empty() {
        return None;
    }
    let cm = con
        .ub
        .iter()
        .map(|(_, r)| ((r - 1.0) / (ix.cfull - 1.0)).clamp(0.0, 1.0))
        .sum::<f64>()
        / count(con.ub.len());
    let sm =
        (pairs.iter().map(|p| p.2).sum::<f64>() / count(pairs.len()) / ix.sfull).clamp(0.0, 1.0);
    let total = ix.wc + ix.ws + ix.wp;
    if total <= 0.0 {
        return None;
    }
    Some(r2(
        (100.0 * (ix.wc * cm + ix.ws * sm + ix.wp * cl) / total).clamp(0.0, 100.0)
    ))
}

fn named(v: &[(String, f64)]) -> Json {
    Json::Obj(v.iter().map(|(n, r)| (n.clone(), num(r2(*r)))).collect())
}

fn zones_map(c: &Ctx<'_>) -> Vec<u8> {
    let mut z = vec![0u8; c.w * c.h];
    for u in &c.units {
        for (i, m) in u.mask.iter().enumerate() {
            if *m {
                let confusing = c.lim.floor.is_some_and(|fl| {
                    [c.bg, c.path]
                        .iter()
                        .flatten()
                        .any(|x| dist(c.px[i], *x) < fl)
                });
                let v = if confusing { 255 } else { 96 };
                z[i] = z[i].max(v);
            }
        }
    }
    z
}

fn linear_pixels(img: &Image) -> Vec<Rgb> {
    let table: Vec<f64> = (0..256u16)
        .map(|i| srgb_to_linear(f64::from(i) / 255.0))
        .collect();
    img.rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| {
            [
                table[usize::from(c[0])],
                table[usize::from(c[1])],
                table[usize::from(c[2])],
            ]
        })
        .collect()
}

fn collect_units(
    px: &[Rgb],
    regions: &[Region],
    cov: &[Vec<bool>],
    findings: &mut Vec<Finding>,
) -> Vec<Unit> {
    let mut units = Vec::new();
    for (r, c) in regions.iter().zip(cov) {
        if r.kind == Kind::Unit {
            match mean(px, c) {
                Some(m) => units.push(Unit {
                    name: r.name.clone(),
                    mask: c.clone(),
                    mean: m,
                }),
                None => findings.push(Finding::new(
                    "empty-region",
                    "warning",
                    &r.name,
                    Json::Null,
                    Json::Null,
                    "the unit region covers no pixel of the capture",
                )),
            }
        }
    }
    units.sort_by(|a, b| a.name.cmp(&b.name));
    units
}

fn pairs_json(pairs: &[(String, String, f64)]) -> Json {
    Json::Arr(
        pairs
            .iter()
            .map(|(a, b, d)| {
                obj(vec![
                    ("a", Json::Str(a.clone())),
                    ("b", Json::Str(b.clone())),
                    ("difference", num(r4(*d))),
                ])
            })
            .collect(),
    )
}

/// Measures one capture against the regions and limits.
///
/// # Errors
///
/// Returns `mask-size` when a mask region does not match the capture size.
pub fn analyze(img: &Image, regions: &[Region], lim: &Limits) -> Result<Analysis, Error> {
    let (w, h) = (img.width, img.height);
    let px = linear_pixels(img);
    let mut cov = Vec::new();
    for r in regions {
        cov.push(r.coverage(w, h)?);
    }
    let union = |k: Kind| -> Vec<bool> {
        let mut m = vec![false; w * h];
        for (r, c) in regions.iter().zip(&cov) {
            if r.kind == k {
                for (d, s) in m.iter_mut().zip(c) {
                    *d |= *s;
                }
            }
        }
        m
    };
    let bg = mean(&px, &union(Kind::Background));
    let path_mask = union(Kind::Path);
    let path = mean(&px, &path_mask);
    let mut findings = Vec::new();
    let units = collect_units(&px, regions, &cov, &mut findings);
    let ctx = Ctx {
        w,
        h,
        px,
        rgb: &img.rgb,
        lim,
        bg,
        path,
        units,
    };
    let con = contrasts(&ctx, &mut findings);
    let pairs = silhouettes(&ctx, &mut findings);
    let text = texts(&ctx, regions, &cov, &mut findings);
    let blind = cvd(&ctx, &mut findings);
    let clean = cleanliness(&ctx.px, &path_mask);
    let index = compute_index(lim, &con, &pairs, clean);
    if index.is_none() {
        findings.push(Finding::new(
            "index-not-computed",
            "info",
            "clarity-index",
            Json::Null,
            Json::Null,
            "the index needs two units, a path region, a background region and complete index limits",
        ));
    }
    let detail = obj(vec![
        ("clarity_index", opt(index)),
        ("unit_background_contrast", named(&con.ub)),
        ("unit_path_contrast", named(&con.up)),
        ("path_background_contrast", opt(con.pb.map(r2))),
        ("path_cleanliness", opt(clean.map(r4))),
        ("silhouette_pairs", pairs_json(&pairs)),
        ("text_contrast", text),
        ("colour_blind", blind),
    ]);
    let greyscale = ctx
        .px
        .iter()
        .map(|p| to_u8(linear_to_srgb(lum(*p).clamp(0.0, 1.0)) * 255.0))
        .collect();
    let zones = zones_map(&ctx);
    Ok(Analysis {
        index,
        findings,
        detail,
        greyscale,
        zones,
    })
}
