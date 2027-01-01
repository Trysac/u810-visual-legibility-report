//! The `legibility` command line.

use crate::png::MAX_FILE_BYTES;
use crate::run::{RunInput, run};
use crate::{Error, iso_date};
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

const USAGE: &str = "usage: legibility report <captures> --regions <zones.json> --out <dir> [--limits <limits.json>] [--local-set <dir>] [--apply]";
const MAX_ENTRIES: usize = 1000;

struct Args {
    captures: String,
    regions: String,
    out: String,
    limits: String,
    local: Option<String>,
    apply: bool,
}

fn usage(m: &str) -> Error {
    Error::new("usage", m)
}

/// The value after an option. Another option is never taken as the value.
fn value(next: Option<&String>, option: &str) -> Result<String, Error> {
    match next {
        Some(v) if !v.starts_with("--") => Ok(v.clone()),
        _ => Err(usage(&format!("{option} needs a value"))),
    }
}

fn parse_args(a: &[String]) -> Result<Args, Error> {
    if a.first().map(String::as_str) != Some("report") {
        return Err(usage("the first argument must be the command report"));
    }
    let mut it = a[1..].iter();
    let (mut cap, mut reg, mut out, mut lim, mut local) = (None, None, None, None, None);
    let mut apply = false;
    while let Some(x) = it.next() {
        match x.as_str() {
            "--regions" => reg = Some(value(it.next(), x)?),
            "--out" => out = Some(value(it.next(), x)?),
            "--limits" => lim = Some(value(it.next(), x)?),
            "--local-set" => local = Some(value(it.next(), x)?),
            "--apply" => apply = true,
            s if s.starts_with("--") => return Err(usage("unknown option")),
            _ => {
                if cap.is_some() {
                    return Err(usage("only one captures path is accepted"));
                }
                cap = Some(x.clone());
            }
        }
    }
    Ok(Args {
        captures: cap.ok_or_else(|| usage("captures path is missing"))?,
        regions: reg.ok_or_else(|| usage("--regions is missing"))?,
        out: out.ok_or_else(|| usage("--out is missing"))?,
        limits: lim.unwrap_or_else(|| "legibility-limits.json".to_string()),
        local,
        apply,
    })
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

fn read_file(p: &Path) -> Result<Vec<u8>, Error> {
    let name = file_name(p);
    let meta = fs::metadata(p).map_err(|_| Error::new("io", format!("cannot read {name}")))?;
    if usize::try_from(meta.len()).unwrap_or(usize::MAX) > MAX_FILE_BYTES {
        return Err(Error::new("too-large", format!("{name} is too large")));
    }
    fs::read(p).map_err(|_| Error::new("io", format!("cannot read {name}")))
}

fn read_text(p: &Path) -> Result<String, Error> {
    String::from_utf8(read_file(p)?)
        .map_err(|_| Error::new("io", format!("{} is not UTF-8", file_name(p))))
}

fn list(p: &Path) -> Result<Vec<(String, Vec<u8>)>, Error> {
    if p.is_file() {
        return Ok(vec![(file_name(p), read_file(p).unwrap_or_default())]);
    }
    let rd = fs::read_dir(p).map_err(|_| usage("the captures path is not a file or folder"))?;
    let mut names: Vec<String> = Vec::new();
    for e in rd.flatten() {
        let path = e.path();
        let ext = path
            .extension()
            .map(|x| x.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if path.is_file() && matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
            names.push(file_name(&path));
        }
    }
    names.sort();
    names.truncate(MAX_ENTRIES);
    Ok(names
        .into_iter()
        .map(|n| {
            let bytes = read_file(&p.join(&n)).unwrap_or_default();
            (n, bytes)
        })
        .collect())
}

fn execute(args: &[String], now: u64, out: &mut dyn Write) -> Result<i32, Error> {
    let a = parse_args(args)?;
    let captures = list(Path::new(&a.captures))?;
    let zones_path = PathBuf::from(&a.regions);
    let zones_text = read_text(&zones_path)?;
    let limits_text = read_text(Path::new(&a.limits))?;
    let local_set = match &a.local {
        Some(d) => {
            let caps = list(Path::new(d))?;
            let ranking = read_text(&Path::new(d).join("ranking.json"))?;
            Some((caps, ranking))
        }
        None => None,
    };
    let base = zones_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let read_aux = move |rel: &str| -> Result<Vec<u8>, Error> {
        let p = Path::new(rel);
        if p.is_absolute() || p.components().any(|c| !matches!(c, Component::Normal(_))) {
            return Err(Error::new(
                "bad-path",
                "mask paths must be relative and stay inside the folder",
            ));
        }
        read_file(&base.join(p))
    };
    let res = run(&RunInput {
        captures,
        zones_name: file_name(&zones_path),
        zones_text,
        limits_text,
        read_aux: &read_aux,
        local_set,
        date: iso_date(now),
    })?;
    let mut files: Vec<(String, Vec<u8>)> = vec![
        (
            "report.json".to_string(),
            res.report.to_string().into_bytes(),
        ),
        (
            "legibility.json".to_string(),
            res.legibility.to_string().into_bytes(),
        ),
    ];
    files.extend(res.images.iter().cloned());
    let outdir = PathBuf::from(&a.out);
    if !a.apply {
        for (n, _) in &files {
            if outdir.join(n).exists() {
                return Err(Error::new(
                    "output-exists",
                    format!("{n} already exists in the output folder; pass --apply to overwrite"),
                ));
            }
        }
    }
    let io = |_: std::io::Error| Error::new("io", "cannot write the output folder");
    for (n, bytes) in &files {
        let target = outdir.join(n);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(io)?;
        }
        fs::write(&target, bytes).map_err(io)?;
    }
    let _ = write!(out, "{}", res.text);
    let _ = writeln!(out, "wrote {} files", files.len());
    Ok(res.exit_code)
}

/// Runs the command with `args` (without the program name); returns the exit code.
///
/// Exit codes: 0 pass or advisory, 1 error findings, 2 usage or configuration, 3 not measured.
pub fn run_cli(args: &[String], now: u64, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    match execute(args, now, out) {
        Ok(code) => code,
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            let _ = writeln!(err, "{USAGE}");
            2
        }
    }
}
