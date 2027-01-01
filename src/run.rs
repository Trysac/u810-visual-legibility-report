//! Batch run: measures captures, builds the C5 report and `legibility.json`.

use crate::analysis::{
    Analysis, Finding, Limits, Region, analyze, clip, parse_regions, read_limits,
};
use crate::json::{Json, obj};
use crate::png;
use crate::sha256::sha256_hex;
use crate::{Error, TOOL_NAME};
use std::fmt::Write as _;

const MAX_CAPTURES: usize = 1000;
const FORMULA: &str = "index = 100 * (w_contrast*contrast + w_silhouette*silhouette + w_path*path) / (w_contrast + w_silhouette + w_path)";
const SCOPE_NOTE: &str = "The clarity index orders captures of the same game only; it is advisory.";

/// A file as (relative name, bytes).
pub type NamedFile = (String, Vec<u8>);

/// Input of [`run`].
pub struct RunInput<'a> {
    /// Captures as (relative name, file bytes), in processing order.
    pub captures: Vec<NamedFile>,
    /// File name of the regions file, for the report.
    pub zones_name: String,
    /// Text of the regions file (`zones.json`).
    pub zones_text: String,
    /// Text of the limits file.
    pub limits_text: String,
    /// Loads a mask file by relative path.
    pub read_aux: &'a dyn Fn(&str) -> Result<Vec<u8>, Error>,
    /// Optional local set: captures and the text of its `ranking.json` (names, clear to confused).
    pub local_set: Option<(Vec<NamedFile>, String)>,
    /// ISO date-time written to the report.
    pub date: String,
}

/// Output of [`run`].
pub struct RunOutput {
    /// The C5 `tool-report.v1` report.
    pub report: Json,
    /// The content of `legibility.json`.
    pub legibility: Json,
    /// Images to write: (path relative to the output folder, PNG bytes).
    pub images: Vec<NamedFile>,
    /// Readable summary printed by the command.
    pub text: String,
    /// Exit code: 0, 1 or 3 (2 is raised as an error).
    pub exit_code: i32,
}

enum Outcome {
    Done(Box<Analysis>, usize, usize),
    Skip(Finding),
}

fn measure(name: &str, bytes: &[u8], regions: &[Region], lim: &Limits) -> Result<Outcome, Error> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Ok(Outcome::Skip(Finding::new(
            "jpeg-input",
            "warning",
            name,
            Json::Null,
            Json::Null,
            "JPEG input is refused: lossy compression adds noise to every measure; supply a lossless PNG capture",
        )));
    }
    match png::decode(bytes) {
        Ok(img) => {
            let a = analyze(&img, regions, lim)?;
            Ok(Outcome::Done(Box::new(a), img.width, img.height))
        }
        Err(e) => Ok(Outcome::Skip(Finding::new(
            "unreadable-input",
            "error",
            name,
            Json::Null,
            Json::Null,
            format!("capture could not be read: {e}"),
        ))),
    }
}

fn local_pairs(
    caps: &[NamedFile],
    ranking: &str,
    regions: &[Region],
    lim: &Limits,
) -> Result<Json, Error> {
    let bad = |m: &str| Error::new("local-set", m);
    let root = Json::parse(ranking)?;
    let order = root
        .get("order")
        .and_then(Json::as_arr)
        .filter(|a| a.len() <= MAX_CAPTURES)
        .ok_or_else(|| bad("ranking.json needs an order array of file names"))?;
    let mut idx: Vec<Option<f64>> = Vec::new();
    for n in order {
        let name = n
            .as_str()
            .ok_or_else(|| bad("order entries must be strings"))?;
        let (_, bytes) = caps
            .iter()
            .find(|(c, _)| c == name)
            .ok_or_else(|| bad("ranking.json names a file that is not in the set"))?;
        idx.push(match measure(name, bytes, regions, lim)? {
            Outcome::Done(a, _, _) => a.index,
            Outcome::Skip(_) => None,
        });
    }
    let (mut agree, mut total) = (0u32, 0u32);
    for i in 0..idx.len() {
        for j in i + 1..idx.len() {
            if let (Some(a), Some(b)) = (idx[i], idx[j]) {
                total += 1;
                if a > b {
                    agree += 1;
                }
            }
        }
    }
    Ok(obj(vec![
        ("agreeing", Json::Num(f64::from(agree))),
        ("total", Json::Num(f64::from(total))),
        (
            "files",
            Json::Num(f64::from(u32::try_from(order.len()).unwrap_or(0))),
        ),
    ]))
}

fn image_key(name: &str) -> String {
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let k: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(100)
        .collect();
    if k.is_empty() {
        "capture".to_string()
    } else {
        k
    }
}

struct Measured {
    name: String,
    analysis: Analysis,
    width: usize,
    height: usize,
}

fn input_entries(input: &RunInput<'_>) -> Vec<Json> {
    input
        .captures
        .iter()
        .map(|(n, b)| (n.as_str(), sha256_hex(b)))
        .chain(std::iter::once((
            input.zones_name.as_str(),
            sha256_hex(input.zones_text.as_bytes()),
        )))
        .map(|(n, h)| {
            obj(vec![
                ("path", Json::Str(clip(n, 300))),
                ("sha256", Json::Str(h)),
            ])
        })
        .collect()
}

/// Writes the two images of a capture and returns its entry for `legibility.json` and its text line.
fn describe(item: &Measured, images: &mut Vec<NamedFile>) -> Result<(Json, String), Error> {
    let (name, a) = (&item.name, &item.analysis);
    let key = image_key(name);
    for (file, pixels) in [
        ("greyscale.png", &a.greyscale),
        ("confusing_zones.png", &a.zones),
    ] {
        images.push((
            format!("{key}/{file}"),
            png::encode(item.width, item.height, 1, pixels)?,
        ));
    }
    let mut entries = vec![("path".to_string(), Json::Str(name.clone()))];
    if let Json::Obj(v) = &a.detail {
        entries.extend(v.clone());
    }
    let line = match a.index {
        Some(i) => format!("capture {}: clarity index {i:.2}", clip(name, 100)),
        None => format!("capture {}: clarity index not computed", clip(name, 100)),
    };
    Ok((Json::Obj(entries), line))
}

fn nothing_measured(no_captures: bool, no_regions: bool) -> Finding {
    let (rule, msg, subject) = if no_captures {
        ("no-captures", "no captures were given", "captures")
    } else if no_regions {
        ("no-regions", "the regions file holds no region", "regions")
    } else {
        (
            "no-readable-captures",
            "no capture could be measured",
            "captures",
        )
    };
    Finding::new(rule, "info", subject, Json::Num(0.0), Json::Null, msg)
}

fn legibility_json(lim: &Limits, captures: Vec<Json>, local: Option<Json>) -> Json {
    let weights = lim
        .index_cfg()
        .map_or(Json::Null, super::analysis::IndexCfg::weights_json);
    obj(vec![
        ("method", Json::Str(crate::analysis::CVD_METHOD.to_string())),
        (
            "source_url",
            Json::Str(crate::analysis::CVD_SOURCE_URL.to_string()),
        ),
        ("colour_space", Json::Str("linear-light sRGB".to_string())),
        (
            "simulations",
            Json::Arr(
                ["protanopia", "deuteranopia", "tritanopia"]
                    .iter()
                    .map(|s| Json::Str((*s).to_string()))
                    .collect(),
            ),
        ),
        ("index_note", Json::Str(SCOPE_NOTE.to_string())),
        ("index_formula", Json::Str(FORMULA.to_string())),
        ("index_weights", weights),
        ("captures", Json::Arr(captures)),
        ("local_set_pairs", local.unwrap_or(Json::Null)),
    ])
}

fn readable(summary: &str, lines: &[String], lim: &Limits, findings: &[Finding]) -> String {
    let mut text = String::new();
    let _ = writeln!(text, "{summary}");
    for l in lines {
        let _ = writeln!(text, "{l}");
    }
    match lim.index_cfg() {
        Some(i) => {
            let _ = writeln!(text, "{FORMULA}");
            let _ = writeln!(
                text,
                "weights (from the limits file): contrast={} silhouette={} path={}",
                i.wc, i.ws, i.wp
            );
        }
        None => {
            let _ = writeln!(
                text,
                "index limits are missing from the limits file; no clarity index"
            );
        }
    }
    let _ = writeln!(text, "{SCOPE_NOTE}");
    for f in findings.iter().take(50) {
        let _ = writeln!(
            text,
            "[{}] {}: {}",
            f.severity,
            f.rule,
            clip(&f.subject, 120)
        );
    }
    text
}

/// Measures the captures and builds the report, `legibility.json` and the images.
///
/// # Errors
///
/// Returns a configuration error (`invalid-json`, `invalid-limits`, `invalid-regions`,
/// `mask-size`, `local-set`, `too-large`); the command maps these to exit code 2.
pub fn run(input: &RunInput<'_>) -> Result<RunOutput, Error> {
    if input.captures.len() > MAX_CAPTURES {
        return Err(Error::new("too-large", "too many captures"));
    }
    let limits_json = Json::parse(&input.limits_text)?;
    let config_sha = sha256_hex(input.limits_text.as_bytes());
    let (lim, mut findings) = read_limits(&limits_json)?;
    let regions = parse_regions(&input.zones_text, input.read_aux)?;
    let mut results: Vec<Measured> = Vec::new();
    if !regions.is_empty() {
        for (name, bytes) in &input.captures {
            match measure(name, bytes, &regions, &lim)? {
                Outcome::Done(a, width, height) => results.push(Measured {
                    name: name.clone(),
                    analysis: *a,
                    width,
                    height,
                }),
                Outcome::Skip(f) => findings.push(f),
            }
        }
    }
    let measured = !results.is_empty();
    let mut images = Vec::new();
    let mut captures_json = Vec::new();
    let mut lines = Vec::new();
    for item in &results {
        for f in &item.analysis.findings {
            let mut g = f.clone();
            g.subject = clip(&format!("{}: {}", item.name, f.subject), 300);
            findings.push(g);
        }
        let (entry, line) = describe(item, &mut images)?;
        captures_json.push(entry);
        lines.push(line);
    }
    findings.push(if measured {
        Finding::new(
            "advisory-scope",
            "info",
            "clarity-index",
            Json::Null,
            Json::Null,
            SCOPE_NOTE,
        )
    } else {
        nothing_measured(input.captures.is_empty(), regions.is_empty())
    });
    let local = match &input.local_set {
        Some((caps, ranking)) if !regions.is_empty() => {
            Some(local_pairs(caps, ranking, &regions, &lim)?)
        }
        _ => None,
    };
    let legibility = legibility_json(&lim, captures_json, local);
    let verdict = if measured { "advisory" } else { "not_measured" };
    let summary = if measured {
        format!(
            "advisory: {} capture(s) measured, {} finding(s); the clarity index orders captures of the same game only",
            results.len(),
            findings.len()
        )
    } else {
        "not_measured: no capture was measured (no captures, no regions or no readable capture)"
            .to_string()
    };
    let summary = clip(&summary, 200);
    let exit_code = if measured {
        i32::from(findings.iter().any(|f| f.severity == "error"))
    } else {
        3
    };
    let report = obj(vec![
        ("tool", Json::Str(TOOL_NAME.to_string())),
        (
            "tool_version",
            Json::Str(env!("CARGO_PKG_VERSION").to_string()),
        ),
        ("date", Json::Str(input.date.clone())),
        ("inputs", Json::Arr(input_entries(input))),
        ("config_sha256", Json::Str(config_sha)),
        ("verdict", Json::Str(verdict.to_string())),
        (
            "findings",
            Json::Arr(findings.iter().map(Finding::to_json).collect()),
        ),
        ("summary", Json::Str(summary.clone())),
    ]);
    let text = readable(&summary, &lines, &lim, &findings);
    Ok(RunOutput {
        report,
        legibility,
        images,
        text,
        exit_code,
    })
}
