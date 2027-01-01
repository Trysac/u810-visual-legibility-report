//! Tests of the public API, from outside the crate.

use proptest::prelude::*;
use visual_legibility_report::png::{decode, encode, encode_raw, zlib_inflate};
use visual_legibility_report::sha256::sha256_hex;
use visual_legibility_report::{
    Error, Json, NamedFile, RunInput, RunOutput, analyze, contrast_ratio, iso_date, parse_hex,
    parse_regions, read_limits, run,
};

const LIMITS: &str = r#"{"min_unit_background_contrast":3.0,"min_text_contrast":4.5,"min_silhouette_difference":0.15,"silhouette_size":16,"unit_floor_distance":0.05,"index":{"formula":"weighted_sum","weights":{"contrast":0.4,"silhouette":0.3,"path":0.3},"contrast_full":10.0,"silhouette_full":1.0}}"#;

fn png_of(w: usize, h: usize, f: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
    let mut d = Vec::new();
    for y in 0..h {
        for x in 0..w {
            d.extend(f(x, y));
        }
    }
    encode(w, h, 3, &d).unwrap()
}

fn run_with(caps: Vec<(String, Vec<u8>)>, zones: &str, limits: &str) -> RunOutput {
    try_run(caps, zones, limits, None).unwrap()
}

fn try_run(
    caps: Vec<(String, Vec<u8>)>,
    zones: &str,
    limits: &str,
    local: Option<(Vec<NamedFile>, String)>,
) -> Result<RunOutput, Error> {
    let aux = |_: &str| Err(Error::new("bad-path", "none"));
    run(&RunInput {
        captures: caps,
        zones_name: "zones.json".into(),
        zones_text: zones.into(),
        limits_text: limits.into(),
        read_aux: &aux,
        local_set: local,
        date: "2024-01-01T00:00:00Z".into(),
    })
}

fn findings(out: &RunOutput) -> Vec<(String, String, String)> {
    out.report
        .get("findings")
        .and_then(Json::as_arr)
        .unwrap()
        .iter()
        .map(|f| {
            let g = |k: &str| f.get(k).and_then(Json::as_str).unwrap().to_string();
            (g("rule"), g("subject"), g("message"))
        })
        .collect()
}

fn verdict(out: &RunOutput) -> String {
    out.report
        .get("verdict")
        .and_then(Json::as_str)
        .unwrap()
        .to_string()
}

fn scene(level: usize) -> Vec<u8> {
    let t = 8 - level.min(8);
    let col = u8::try_from(255 - 16 * level).unwrap();
    let mut s = 12345u32;
    let mut noise = Vec::new();
    for _ in 0..(64 * 24) {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        noise.push(i32::try_from(s >> 24).unwrap() - 128);
    }
    png_of(64, 64, |x, y| {
        if y >= 40 {
            let n = noise[(y - 40) * 64 + x];
            let v = (128 + n * i32::try_from(level).unwrap() / 8).clamp(0, 255);
            let v = u8::try_from(v).unwrap();
            return [v, v, v];
        }
        let on_a = (16..32).contains(&y) && x < 8;
        let on_b = (16..32).contains(&y) && (32..48).contains(&x) && x - 32 >= t;
        if on_a || on_b {
            [col, col, col]
        } else {
            [32, 32, 32]
        }
    })
}

const SCENE_ZONES: &str = r#"{"regions":[{"kind":"background","name":"sky","rect":[0,0,64,16]},{"kind":"unit","name":"a","rect":[0,16,16,16]},{"kind":"unit","name":"b","rect":[32,16,16,16]},{"kind":"path","name":"road","rect":[0,40,64,24]}]}"#;

#[test]
fn sha256_known_answers() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn wcag_reference_value() {
    let white = parse_hex("#FFFFFF").unwrap();
    let grey = parse_hex("#777777").unwrap();
    assert_eq!(format!("{:.2}", contrast_ratio(white, grey)), "4.48");
    assert_eq!(format!("{:.2}", contrast_ratio([0, 0, 0], white)), "21.00");
    assert_eq!(format!("{:.2}", contrast_ratio(white, white)), "1.00");
}

#[test]
fn hex_must_match_whole_value() {
    for bad in ["#FFFFF", "FFFFFF0", "#FFFFFF\n", "#GGGGGG", "", "#FFFFFFF"] {
        assert_eq!(parse_hex(bad).unwrap_err().code(), "bad-color", "{bad:?}");
    }
}

#[test]
fn json_round_trip_and_errors() {
    let text = r#"{"a":[1,2.5,true,null,"x\n\u00e9\ud83d\ude00"],"b":{}}"#;
    let v = Json::parse(text).unwrap();
    assert_eq!(Json::parse(&v.to_string()).unwrap(), v);
    assert_eq!(v.get("b"), Some(&Json::Obj(vec![])));
    let deep = format!("{}{}", "[".repeat(40), "]".repeat(40));
    for bad in [
        "",
        "{",
        "[1,]",
        "{\"a\"}",
        "1 2",
        "\"abc",
        "nul",
        "\"\\x\"",
        "+1",
        "\"\\u12\"",
        deep.as_str(),
    ] {
        assert_eq!(
            Json::parse(bad).unwrap_err().code(),
            "invalid-json",
            "{bad:?}"
        );
    }
    assert_eq!(Json::Num(3.0).as_u32(), Some(3));
    assert_eq!(Json::Num(-1.0).as_u32(), None);
    assert_eq!(Json::Num(1.5).as_u32(), None);
    assert_eq!(Json::Num(f64::NAN).to_string(), "null");
    assert_eq!(Json::Str("a\u{1}\"".into()).to_string(), "\"a\\u0001\\\"\"");
}

#[test]
fn png_round_trip_and_errors() {
    let data: Vec<u8> = (0..12).collect();
    let bytes = encode(2, 2, 3, &data).unwrap();
    let img = decode(&bytes).unwrap();
    assert_eq!((img.width, img.height, &img.rgb), (2, 2, &data));
    assert_eq!(decode(b"nope").unwrap_err().code(), "not-png");
    assert_eq!(decode(&bytes[..30]).unwrap_err().code(), "bad-png");
    assert!(encode(2, 2, 2, &data).is_err());
    assert!(encode(2, 2, 3, &data[..5]).is_err());
    let mut big = bytes.clone();
    big[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(decode(&big).unwrap_err().code(), "too-large");
}

#[test]
fn png_filters_and_colour_types() {
    let grey = encode_raw(2, 3, 0, None, &[0, 10, 20, 3, 5, 5, 4, 1, 1]).unwrap();
    let v: Vec<u8> = decode(&grey).unwrap().rgb.chunks(3).map(|c| c[0]).collect();
    assert_eq!(v, vec![10, 20, 10, 20, 11, 21]);
    let sub_up = encode_raw(2, 2, 0, None, &[1, 10, 5, 2, 1, 1]).unwrap();
    let v: Vec<u8> = decode(&sub_up)
        .unwrap()
        .rgb
        .chunks(3)
        .map(|c| c[0])
        .collect();
    assert_eq!(v, vec![10, 15, 11, 16]);
    let pal = [255u8, 0, 0, 0, 0, 255];
    let p = encode_raw(2, 1, 3, Some(&pal), &[0, 0, 1]).unwrap();
    assert_eq!(decode(&p).unwrap().rgb, vec![255, 0, 0, 0, 0, 255]);
    let bad = encode_raw(1, 1, 3, Some(&pal), &[0, 5]).unwrap();
    assert_eq!(decode(&bad).unwrap_err().code(), "bad-png");
    let ga = encode_raw(1, 1, 4, None, &[0, 9, 200]).unwrap();
    assert_eq!(decode(&ga).unwrap().rgb, vec![9, 9, 9]);
    let rgba = encode_raw(1, 1, 6, None, &[0, 1, 2, 3, 4]).unwrap();
    assert_eq!(decode(&rgba).unwrap().rgb, vec![1, 2, 3]);
    let badf = encode_raw(1, 1, 0, None, &[9, 1]).unwrap();
    assert_eq!(decode(&badf).unwrap_err().code(), "bad-png");
    let odd = encode_raw(1, 1, 5, None, &[0, 1]).unwrap();
    assert_eq!(decode(&odd).unwrap_err().code(), "unsupported-png");
}

#[test]
fn inflate_fixed_huffman_stream() {
    let z = [
        0x78, 0x9c, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0x28, 0xcf, 0x2f, 0xca, 0x49, 0x01, 0x00,
        0x1a, 0x0b, 0x04, 0x5d,
    ];
    assert_eq!(zlib_inflate(&z, 100).unwrap(), b"hello world");
    assert_eq!(zlib_inflate(&z, 3).unwrap_err().code(), "too-large");
    assert!(zlib_inflate(&z[..6], 100).is_err());
    assert!(zlib_inflate(&[1, 2, 3], 100).is_err());
}

#[test]
fn iso_dates() {
    assert_eq!(iso_date(0), "1970-01-01T00:00:00Z");
    assert_eq!(iso_date(951_782_400), "2000-02-29T00:00:00Z");
}

#[test]
fn limits_errors_and_missing() {
    let (l, f) = read_limits(&Json::parse("{}").unwrap()).unwrap();
    assert!(l.index_cfg().is_none());
    assert!(
        f.iter()
            .all(|x| x.rule() == "no-limit" && x.severity() == "error")
    );
    for bad in [
        "[]",
        r#"{"min_text_contrast":"x"}"#,
        r#"{"silhouette_size":1}"#,
        r#"{"index":{"formula":"other"}}"#,
        r#"{"index":{"formula":"weighted_sum","weights":{"contrast":1,"silhouette":1,"path":1},"contrast_full":1,"silhouette_full":1}}"#,
    ] {
        assert_eq!(
            read_limits(&Json::parse(bad).unwrap()).unwrap_err().code(),
            "invalid-limits",
            "{bad}"
        );
    }
}

#[test]
fn regions_errors_and_masks() {
    let none = |_: &str| Err(Error::new("bad-path", "none"));
    for bad in [
        "{}",
        r#"{"regions":[{"kind":"tree","name":"a","rect":[0,0,1,1]}]}"#,
        r#"{"regions":[{"kind":"unit","rect":[0,0,1,1]}]}"#,
        r#"{"regions":[{"kind":"unit","name":"a"}]}"#,
        r#"{"regions":[{"kind":"unit","name":"a","rect":[0,0,0,1]}]}"#,
        r#"{"regions":[{"kind":"unit","name":"a","rect":[0,0,1]}]}"#,
        r#"{"regions":[{"kind":"unit","name":"a","rect":[0,0,1,1]},{"kind":"unit","name":"a","rect":[0,0,1,1]}]}"#,
        r#"{"regions":[{"kind":"unit","name":"a","mask":"m.png"}]}"#,
    ] {
        assert!(parse_regions(bad, &none).is_err(), "{bad}");
    }
    let mask = encode(
        4,
        4,
        1,
        &[255, 255, 0, 0, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    )
    .unwrap();
    let read = move |_: &str| Ok(mask.clone());
    let zones = r#"{"regions":[{"kind":"unit","name":"m","mask":"m.png"}]}"#;
    let regs = parse_regions(zones, &read).unwrap();
    assert_eq!(regs[0].name(), "m");
    let cov = regs[0].coverage(4, 4).unwrap();
    assert_eq!(cov.iter().filter(|b| **b).count(), 4);
    assert_eq!(regs[0].coverage(5, 4).unwrap_err().code(), "mask-size");
}

#[test]
fn outputs_images_and_advisory_verdict() {
    let out = run_with(vec![("scene.png".into(), scene(0))], SCENE_ZONES, LIMITS);
    assert_eq!(verdict(&out), "advisory");
    assert_ne!(verdict(&out), "fail");
    assert_eq!(out.exit_code, 0);
    let names: Vec<&str> = out.images.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"scene/greyscale.png"));
    assert!(names.contains(&"scene/confusing_zones.png"));
    for (_, b) in &out.images {
        assert!(decode(b).is_ok());
    }
    let summary = out.report.get("summary").and_then(Json::as_str).unwrap();
    assert!(summary.contains("same game only") && summary.len() <= 200 && !summary.contains('\n'));
    let leg = &out.legibility;
    assert!(
        leg.get("source_url")
            .and_then(Json::as_str)
            .unwrap()
            .starts_with("https://")
    );
    assert!(
        leg.get("method")
            .and_then(Json::as_str)
            .unwrap()
            .contains("Machado")
    );
    let cap = &leg.get("captures").and_then(Json::as_arr).unwrap()[0];
    let blind = cap.get("colour_blind").unwrap();
    for s in ["protanopia", "deuteranopia", "tritanopia"] {
        assert!(blind.get(s).is_some(), "{s}");
    }
    let idx = cap.get("clarity_index").and_then(Json::as_f64).unwrap();
    assert!((0.0..=100.0).contains(&idx));
    assert!(
        leg.get("index_formula").is_some()
            && leg.get("index_weights").unwrap().get("contrast").is_some()
    );
    assert!(out.text.contains("weights"));
    assert_eq!(leg.get("local_set_pairs"), Some(&Json::Null));
}

#[test]
fn silhouette_close_and_floor_match() {
    let img = png_of(
        32,
        16,
        |_, y| if y < 8 { [255, 255, 255] } else { [32, 32, 32] },
    );
    let img2 = png_of(32, 16, |x, y| {
        if y < 8 && !(8..16).contains(&x) {
            [255, 255, 255]
        } else {
            [32, 32, 32]
        }
    });
    let zones = r#"{"regions":[{"kind":"unit","name":"alpha","rect":[0,0,8,8]},{"kind":"unit","name":"beta","rect":[16,0,8,8]},{"kind":"background","name":"bg","rect":[0,8,32,8]}]}"#;
    for i in [img, img2] {
        let out = run_with(vec![("s.png".into(), i)], zones, LIMITS);
        let f = findings(&out);
        let hit = f.iter().find(|x| x.0 == "silhouette-close").unwrap();
        assert!(
            hit.1.contains("alpha")
                && hit.1.contains("beta")
                && hit.2.contains("min_silhouette_difference")
        );
    }
    let ghost = png_of(16, 16, |_, _| [100, 100, 100]);
    let zones = r#"{"regions":[{"kind":"unit","name":"ghost","rect":[0,0,8,8]},{"kind":"background","name":"bg","rect":[8,8,8,8]}]}"#;
    let out = run_with(vec![("g.png".into(), ghost)], zones, LIMITS);
    assert!(
        findings(&out)
            .iter()
            .any(|x| x.0 == "unit-floor-match" && x.1.contains("ghost"))
    );
}

#[test]
fn text_contrast_uses_real_background() {
    let low = png_of(40, 20, |x, y| {
        if (5..15).contains(&x) && y == 10 {
            [110, 110, 110]
        } else {
            [100, 100, 100]
        }
    });
    let high = png_of(40, 20, |x, y| {
        if (5..15).contains(&x) && y == 10 {
            [255, 255, 255]
        } else {
            [0, 0, 0]
        }
    });
    let flat = png_of(40, 20, |_, _| [9, 9, 9]);
    let zones = r#"{"regions":[{"kind":"interface","name":"label","rect":[0,0,40,20]}]}"#;
    let out = run_with(vec![("low.png".into(), low)], zones, LIMITS);
    assert!(
        findings(&out)
            .iter()
            .any(|x| x.0 == "low-contrast" && x.1.contains("label"))
    );
    let out = run_with(vec![("hi.png".into(), high)], zones, LIMITS);
    assert!(!findings(&out).iter().any(|x| x.0 == "low-contrast"));
    let out = run_with(vec![("flat.png".into(), flat)], zones, LIMITS);
    assert!(findings(&out).iter().any(|x| x.0 == "text-not-measured"));
    let cap = &out
        .legibility
        .get("captures")
        .and_then(Json::as_arr)
        .unwrap()[0];
    assert_eq!(
        cap.get("text_contrast").unwrap().get("label"),
        Some(&Json::Null)
    );
}

#[test]
fn missing_limits_are_no_limit_errors() {
    let out = run_with(vec![("scene.png".into(), scene(0))], SCENE_ZONES, "{}");
    assert!(findings(&out).iter().any(|x| x.0 == "no-limit"));
    assert_eq!(out.exit_code, 1);
    assert_eq!(verdict(&out), "advisory");
    let cap = &out
        .legibility
        .get("captures")
        .and_then(Json::as_arr)
        .unwrap()[0];
    assert_eq!(cap.get("clarity_index"), Some(&Json::Null));
}

#[test]
fn not_measured_cases() {
    let out = run_with(vec![], SCENE_ZONES, LIMITS);
    assert_eq!((verdict(&out).as_str(), out.exit_code), ("not_measured", 3));
    let out = run_with(
        vec![("scene.png".into(), scene(0))],
        r#"{"regions":[]}"#,
        LIMITS,
    );
    assert_eq!((verdict(&out).as_str(), out.exit_code), ("not_measured", 3));
    let jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 0];
    let out = run_with(vec![("shot.jpg".into(), jpeg)], SCENE_ZONES, LIMITS);
    assert_eq!((verdict(&out).as_str(), out.exit_code), ("not_measured", 3));
    assert!(
        findings(&out)
            .iter()
            .any(|x| x.0 == "jpeg-input" && x.1 == "shot.jpg")
    );
    let out = run_with(
        vec![("junk.png".into(), vec![1, 2, 3])],
        SCENE_ZONES,
        LIMITS,
    );
    assert!(findings(&out).iter().any(|x| x.0 == "unreadable-input"));
    assert_eq!(out.exit_code, 3);
}

#[test]
fn configuration_errors() {
    let caps = || vec![("scene.png".to_string(), scene(0))];
    assert_eq!(
        try_run(caps(), SCENE_ZONES, "nope", None)
            .err()
            .unwrap()
            .code(),
        "invalid-json"
    );
    assert_eq!(
        try_run(caps(), "{}", LIMITS, None).err().unwrap().code(),
        "invalid-regions"
    );
    let mask = encode(4, 4, 1, &[0u8; 16]).unwrap();
    let read = move |_: &str| Ok(mask.clone());
    let zones = r#"{"regions":[{"kind":"unit","name":"m","mask":"m.png"}]}"#;
    let r = run(&RunInput {
        captures: caps(),
        zones_name: "zones.json".into(),
        zones_text: zones.into(),
        limits_text: LIMITS.into(),
        read_aux: &read,
        local_set: None,
        date: "2024-01-01T00:00:00Z".into(),
    });
    assert_eq!(r.err().unwrap().code(), "mask-size");
}

fn clarity(out: &RunOutput, i: usize) -> f64 {
    let caps = out
        .legibility
        .get("captures")
        .and_then(Json::as_arr)
        .unwrap();
    caps[i].get("clarity_index").and_then(Json::as_f64).unwrap()
}

fn ranked_set() -> (Vec<(String, Vec<u8>)>, String) {
    let caps: Vec<(String, Vec<u8>)> = (0..10).map(|l| (format!("s{l}.png"), scene(l))).collect();
    let names: Vec<String> = caps.iter().map(|c| format!("\"{}\"", c.0)).collect();
    (caps, format!("{{\"order\":[{}]}}", names.join(",")))
}

#[test]
fn index_orders_ten_generated_images_as_ranking_json_says() {
    // Shuffled names: the alphabetical order of the files is not the clarity order.
    let name = |level: usize| format!("c{}.png", (level * 7 + 3) % 10);
    let expected: Vec<String> = (0..10).map(name).collect();
    let dir = std::env::temp_dir().join(format!("vlr-ranking-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (level, file) in expected.iter().enumerate() {
        std::fs::write(dir.join(file), scene(level)).unwrap();
    }
    std::fs::write(
        dir.join("ranking.json"),
        format!("{{\"order\":[\"{}\"]}}", expected.join("\",\"")),
    )
    .unwrap();

    let ranking = std::fs::read_to_string(dir.join("ranking.json")).unwrap();
    let order: Vec<String> = Json::parse(&ranking)
        .unwrap()
        .get("order")
        .and_then(Json::as_arr)
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    let mut names = order.clone();
    names.sort();
    assert_ne!(names, order);
    let caps: Vec<(String, Vec<u8>)> = names
        .iter()
        .map(|n| (n.clone(), std::fs::read(dir.join(n)).unwrap()))
        .collect();
    std::fs::remove_dir_all(&dir).unwrap();

    let out = run_with(caps, SCENE_ZONES, LIMITS);
    let mut scored: Vec<(f64, String)> = names
        .into_iter()
        .enumerate()
        .map(|(i, n)| (clarity(&out, i), n))
        .collect();
    assert!(scored.iter().all(|(c, _)| (0.0..=100.0).contains(c)));
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    assert!(scored.windows(2).all(|w| w[0].0 > w[1].0), "{scored:?}");
    let measured: Vec<String> = scored.into_iter().map(|(_, n)| n).collect();
    assert_eq!(measured, order);
}

#[test]
fn local_set_counts_agreeing_pairs() {
    let (caps, ranking) = ranked_set();
    let out = try_run(
        vec![("scene.png".into(), scene(0))],
        SCENE_ZONES,
        LIMITS,
        Some((caps.clone(), ranking.clone())),
    )
    .unwrap();
    let pairs = out.legibility.get("local_set_pairs").unwrap();
    assert_eq!(pairs.get("agreeing").and_then(Json::as_f64), Some(45.0));
    assert_eq!(pairs.get("total").and_then(Json::as_f64), Some(45.0));
    let wrong = r#"{"order":["missing.png"]}"#.to_string();
    let e = try_run(
        vec![("scene.png".into(), scene(0))],
        SCENE_ZONES,
        LIMITS,
        Some((caps.clone(), wrong)),
    );
    assert_eq!(e.err().unwrap().code(), "local-set");
    let e = try_run(
        vec![("scene.png".into(), scene(0))],
        SCENE_ZONES,
        LIMITS,
        Some((caps, "{}".into())),
    );
    assert_eq!(e.err().unwrap().code(), "local-set");
}

fn check_c5(r: &Json) {
    let Json::Obj(items) = r else {
        panic!("report must be an object")
    };
    let keys: Vec<&str> = items.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(
        keys,
        [
            "tool",
            "tool_version",
            "date",
            "inputs",
            "config_sha256",
            "verdict",
            "findings",
            "summary"
        ]
    );
    let hex = |s: &str| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    assert!(hex(r.get("config_sha256").and_then(Json::as_str).unwrap()));
    assert!(
        ["pass", "fail", "advisory", "not_measured"]
            .contains(&r.get("verdict").and_then(Json::as_str).unwrap())
    );
    let date = r.get("date").and_then(Json::as_str).unwrap();
    assert!(date.len() == 20 && date.ends_with('Z'));
    for i in r.get("inputs").and_then(Json::as_arr).unwrap() {
        let p = i.get("path").and_then(Json::as_str).unwrap();
        assert!(!p.is_empty() && p.len() <= 300 && !p.starts_with('/'));
        assert!(hex(i.get("sha256").and_then(Json::as_str).unwrap()));
    }
    for f in r.get("findings").and_then(Json::as_arr).unwrap() {
        let Json::Obj(fi) = f else {
            panic!("finding must be an object")
        };
        assert_eq!(fi.len(), 6);
        assert!(
            ["info", "warning", "error"]
                .contains(&f.get("severity").and_then(Json::as_str).unwrap())
        );
        for k in ["rule", "subject", "message"] {
            let s = f.get(k).and_then(Json::as_str).unwrap();
            assert!(!s.is_empty() && s.chars().count() <= 300);
        }
        for k in ["value", "limit"] {
            assert!(!matches!(f.get(k).unwrap(), Json::Arr(_) | Json::Obj(_)));
        }
    }
    let s = r.get("summary").and_then(Json::as_str).unwrap();
    assert!(!s.is_empty() && s.chars().count() <= 200 && !s.contains('\n'));
}

#[test]
fn reports_follow_the_c5_schema() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/docs/schemas/c5-tool-report.v1.schema.json"
    );
    let schema = Json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(schema.get("additionalProperties"), Some(&Json::Bool(false)));
    assert_eq!(
        schema.get("required").and_then(Json::as_arr).unwrap().len(),
        8
    );
    let a = run_with(vec![("scene.png".into(), scene(3))], SCENE_ZONES, LIMITS);
    let b = run_with(vec![], SCENE_ZONES, "{}");
    let c = run_with(
        vec![("x.jpg".into(), vec![0xFF, 0xD8, 0xFF])],
        SCENE_ZONES,
        LIMITS,
    );
    for out in [a, b, c] {
        check_c5(&out.report);
        assert!(!out.report.to_string().contains("/tmp"));
    }
}

fn props_image(colors: &[[u8; 3]]) -> Vec<u8> {
    png_of(40, 16, |x, y| {
        if y < 8 {
            colors[(x / 8).min(colors.len() - 1)]
        } else {
            [30, 30, 30]
        }
    })
}

fn props_zones(n: usize, reversed: bool) -> String {
    let mut v: Vec<String> = (0..n)
        .map(|i| {
            format!(
                r#"{{"kind":"unit","name":"u{i}","rect":[{},0,8,8]}}"#,
                i * 8
            )
        })
        .collect();
    v.push(r#"{"kind":"background","name":"bg","rect":[0,8,40,8]}"#.to_string());
    v.push(r#"{"kind":"path","name":"p","rect":[0,8,40,4]}"#.to_string());
    if reversed {
        v.reverse();
    }
    format!("{{\"regions\":[{}]}}", v.join(","))
}

proptest! {
    #[test]
    fn region_order_does_not_change_contrasts(colors in proptest::collection::vec(any::<[u8; 3]>(), 1..5)) {
        let img = decode(&props_image(&colors)).unwrap();
        let none = |_: &str| Err(Error::new("bad-path", "none"));
        let (lim, _) = read_limits(&Json::parse(LIMITS).unwrap()).unwrap();
        let fwd = parse_regions(&props_zones(colors.len(), false), &none).unwrap();
        let rev = parse_regions(&props_zones(colors.len(), true), &none).unwrap();
        let a = analyze(&img, &fwd, &lim).unwrap();
        let b = analyze(&img, &rev, &lim).unwrap();
        prop_assert_eq!(a.detail(), b.detail());
        prop_assert_eq!(a.index(), b.index());
    }

    #[test]
    fn contrast_is_symmetric_and_at_least_one(a in any::<[u8; 3]>(), b in any::<[u8; 3]>()) {
        let r = contrast_ratio(a, b);
        prop_assert!((1.0..=21.0 + 1e-9).contains(&r));
        prop_assert!((r - contrast_ratio(b, a)).abs() < 1e-12);
    }
}
