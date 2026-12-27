//! FolderFox plugin: VGM/VGZ/MDX/S98/XGM metadata columns and preview via chipstream.
//! Speaks the FolderFox JSON-lines plugin protocol (api 1) on stdin/stdout.

use std::collections::BTreeMap;
use std::io::{BufRead, Read, Write};
use std::path::Path;

use chipstream::metadata::{TrackMetadata, VgmMetadataLanguage, probe_mdx_bytes, probe_vgm_bytes};
use chipstream::sequencer::{
    MdxSequencerOptions, PlaybackOptions, XgmSequencerOptions, measure_mdx_duration_frames,
    measure_xgm_duration_frames,
};
use serde_json::{Value, json};
use soundlog::chip::Chip;
use soundlog::mdx::compat::normalize_mdx_for_playback;
use soundlog::mdx::header::MdxHeader;
use soundlog::mdx::package::MdxPackage;
use soundlog::s98::{S98Command, S98DeviceType, S98Document};
use soundlog::vgm::header::VgmHeader;
use soundlog::xgm::XgmDocument;

/// Display names matching NDDRV's `Track::chip_name`.
fn chip_name(chip: &Chip) -> &'static str {
    match chip {
        Chip::Sn76489 => "SN76489",
        Chip::Ym2413 => "YM2413",
        Chip::Ym2612 => "YM2612",
        Chip::Ym2151 => "YM2151",
        Chip::SegaPcm => "Sega PCM",
        Chip::Rf5c68 => "RF5C68",
        Chip::Ym2203 => "YM2203",
        Chip::Ym2608 => "YM2608",
        Chip::Ym2610b => "YM2610/B",
        Chip::Ym3812 => "YM3812",
        Chip::Ym3526 => "YM3526",
        Chip::Y8950 => "Y8950",
        Chip::Ymf262 => "YMF262",
        Chip::Ymf278b => "YMF278B",
        Chip::Ymf271 => "YMF271",
        Chip::Ymz280b => "YMZ280B",
        Chip::Rf5c164 => "RF5C164",
        Chip::Pwm => "PWM",
        Chip::Ay8910 => "AY8910",
        Chip::GbDmg => "Game Boy DMG",
        Chip::NesApu => "NES APU",
        Chip::MultiPcm => "MultiPCM",
        Chip::Upd7759 => "uPD7759",
        Chip::Okim6258 => "OKIM6258",
        Chip::Okim6295 => "OKIM6295",
        Chip::K051649 => "K051649",
        Chip::K054539 => "K054539",
        Chip::Huc6280 => "HuC6280",
        Chip::C140 => "C140",
        Chip::K053260 => "K053260",
        Chip::Pokey => "POKEY",
        Chip::Qsound => "QSound",
        Chip::Scsp => "SCSP",
        Chip::WonderSwan => "WonderSwan",
        Chip::Vsu => "VSU",
        Chip::Saa1099 => "SAA1099",
        Chip::Es5503 => "ES5503",
        Chip::Es5505 => "ES5505",
        Chip::Es5506U8 | Chip::Es5506U16 => "ES5506",
        Chip::X1010 => "X1-010",
        Chip::C352 => "C352",
        Chip::Ga20 => "GA20",
        Chip::Mikey => "Mikey",
    }
}

fn s98_device_name(kind: S98DeviceType) -> Option<String> {
    Some(match kind {
        S98DeviceType::None => return None,
        S98DeviceType::Ym2149 => "YM2149".into(),
        S98DeviceType::Ym2203 => "YM2203".into(),
        S98DeviceType::Ym2612 => "YM2612".into(),
        S98DeviceType::Ym2608 => "YM2608".into(),
        S98DeviceType::Ym2151 => "YM2151".into(),
        S98DeviceType::Ym2413 => "YM2413".into(),
        S98DeviceType::Ym3526 => "YM3526".into(),
        S98DeviceType::Ym3812 => "YM3812".into(),
        S98DeviceType::Ymf262 => "YMF262".into(),
        S98DeviceType::Ay8910 => "AY8910".into(),
        S98DeviceType::Sn76489 => "SN76489".into(),
        S98DeviceType::Unknown(raw) => format!("Unknown ({raw})"),
    })
}

fn fmt_secs(secs: f64) -> String {
    format!("{}:{:05.2}", (secs / 60.0) as u32, secs % 60.0)
}

#[derive(Default)]
struct Info {
    metadata: TrackMetadata,
    chips: Vec<String>,
    length: Option<String>,
    format: &'static str,
    version: Option<String>,
    extra: Vec<(&'static str, String)>,
}

fn fmt_time(samples: u32) -> String {
    let secs = samples as f64 / 44_100.0;
    format!("{}:{:05.2}", (secs / 60.0) as u32, secs % 60.0)
}

/// Resolve the PDX file named in the MDX header next to the MDX file,
/// matching case-insensitively like NDDRV does. Returns its bytes, if found.
fn sibling_pdx(path: &Path, pdx_name: &str) -> Option<Vec<u8>> {
    let name = pdx_name.rsplit(['/', '\\']).next().unwrap_or("");
    if name.is_empty() || name == "." || name == ".." {
        return None;
    }
    let mut names = vec![name.to_owned()];
    if Path::new(name).extension().is_none() {
        names.push(format!("{name}.pdx"));
    }
    let dir = path.parent()?;
    for entry in std::fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        if entry.file_type().ok()?.is_file()
            && names
                .iter()
                .any(|n| entry.file_name().to_string_lossy().eq_ignore_ascii_case(n))
        {
            return std::fs::read(entry.path()).ok();
        }
    }
    None
}

/// MDX length via chipstream's bounded duration scan (no audio rendered):
/// one traversal, plus the loop portion from a second traversal when the
/// song actually loops. Any failure just leaves the length blank.
fn mdx_length(path: &Path, normalized: &[u8], pdx_name: Option<&str>) -> Option<String> {
    let pdx = pdx_name.and_then(|name| sibling_pdx(path, name));
    length_with_loop(|loop_count| {
        let package = MdxPackage::parse(normalized, pdx.as_deref()).ok()?;
        let options = MdxSequencerOptions {
            playback: PlaybackOptions {
                loop_count: Some(loop_count),
                ..Default::default()
            },
            ..Default::default()
        };
        measure_mdx_duration_frames(package, 44_100, options)
            .ok()?
            .finite_frames()
    })
}

fn xgm_length(document: &XgmDocument) -> Option<String> {
    length_with_loop(|loop_count| {
        let options = XgmSequencerOptions {
            playback: PlaybackOptions {
                loop_count: Some(loop_count),
                ..Default::default()
            },
            ..Default::default()
        };
        measure_xgm_duration_frames(document.clone(), 44_100, options)
            .ok()?
            .finite_frames()
    })
}

fn length_with_loop(measure: impl Fn(u32) -> Option<u32>) -> Option<String> {
    let total = measure(1)?;
    if total == 0 {
        return None;
    }
    if let Some(twice) = measure(2) {
        let loop_frames = twice.saturating_sub(total);
        if loop_frames > 0 && loop_frames < total {
            return Some(format!(
                "{} (loop {})",
                fmt_time(total),
                fmt_time(loop_frames)
            ));
        }
    }
    Some(fmt_time(total))
}

fn probe(path: &Path) -> Result<Info, String> {
    let raw = std::fs::read(path).map_err(|e| e.to_string())?;
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "xgm" => {
            let document = XgmDocument::parse(&raw).map_err(|e| e.to_string())?;
            let metadata = document.tracks[0]
                .gd3
                .as_ref()
                .map(|gd3| TrackMetadata::from_gd3(gd3, VgmMetadataLanguage::English))
                .unwrap_or_default();
            let length = xgm_length(&document);
            let extra = if document.tracks.len() > 1 {
                vec![("Tracks", document.tracks.len().to_string())]
            } else {
                Vec::new()
            };
            Ok(Info {
                metadata,
                chips: vec!["YM2612".into(), "SN76489".into()],
                length,
                format: "XGM",
                version: None,
                extra,
            })
        }
        "mdx" => {
            let metadata = probe_mdx_bytes(&raw).map_err(|e| e.to_string())?;
            let normalized = normalize_mdx_for_playback(&raw).map_err(|e| e.to_string())?;
            let (header, _) = MdxHeader::parse(normalized.as_ref()).map_err(|e| e.to_string())?;
            let mut chips = vec!["YM2151".to_string()];
            let mut extra = Vec::new();
            if let Some(pdx) = &header.pdx_name {
                chips.push("OKIM6258".into());
                extra.push(("PDX", pdx.clone()));
            }
            let length = mdx_length(path, normalized.as_ref(), header.pdx_name.as_deref());
            Ok(Info {
                metadata,
                chips,
                length,
                format: "MDX",
                version: None,
                extra,
            })
        }
        "s98" => {
            let document = S98Document::parse(&raw).map_err(|e| e.to_string())?;
            let metadata = TrackMetadata::from_s98(&document).map_err(|e| e.to_string())?;
            let mut chips: Vec<String> = Vec::new();
            for device in document.header.effective_devices() {
                if let Some(name) = s98_device_name(device.kind)
                    && !chips.contains(&name)
                {
                    chips.push(name);
                }
            }
            // Tick duration; zero fields mean the S98 default of 10/1000 s.
            let numerator = if document.header.timer_numerator == 0 {
                10
            } else {
                document.header.timer_numerator
            } as f64;
            let denominator = if document.header.timer_denominator == 0 {
                1000
            } else {
                document.header.timer_denominator
            } as f64;
            let tick_secs = numerator / denominator;
            let waits = |commands: &[S98Command]| -> u64 {
                commands
                    .iter()
                    .map(|c| match c {
                        S98Command::Wait(n) => u64::from(*n),
                        S98Command::Write { .. } => 0,
                    })
                    .sum()
            };
            let total = waits(&document.commands);
            let length = (total > 0).then(|| {
                let total_secs = total as f64 * tick_secs;
                match document.loop_index {
                    Some(idx) if idx < document.commands.len() => {
                        let loop_ticks = total - waits(&document.commands[..idx]);
                        if loop_ticks > 0 && loop_ticks < total {
                            format!(
                                "{} (loop {})",
                                fmt_secs(total_secs),
                                fmt_secs(loop_ticks as f64 * tick_secs)
                            )
                        } else {
                            fmt_secs(total_secs)
                        }
                    }
                    _ => fmt_secs(total_secs),
                }
            });
            Ok(Info {
                metadata,
                chips,
                length,
                format: "S98",
                version: None,
                extra: Vec::new(),
            })
        }
        "vgm" | "vgz" => {
            let bytes = if ext == "vgz" || raw.starts_with(&[0x1f, 0x8b]) {
                let mut out = Vec::new();
                flate2::read::GzDecoder::new(&raw[..])
                    .read_to_end(&mut out)
                    .map_err(|e| e.to_string())?;
                out
            } else {
                raw
            };
            let metadata = probe_vgm_bytes(&bytes).map_err(|e| e.to_string())?;
            let header = VgmHeader::from_bytes(&bytes).map_err(|e| e.to_string())?;
            let mut chips: Vec<String> = Vec::new();
            for (_, chip, _) in header.chip_instances() {
                let name = chip_name(&chip).to_string();
                if !chips.contains(&name) {
                    chips.push(name);
                }
            }
            let length = (header.total_samples > 0).then(|| {
                if header.loop_samples > 0 {
                    format!(
                        "{} (loop {})",
                        fmt_time(header.total_samples),
                        fmt_time(header.loop_samples)
                    )
                } else {
                    fmt_time(header.total_samples)
                }
            });
            Ok(Info {
                metadata,
                chips,
                length,
                format: "VGM",
                version: Some(format!(
                    "{:x}.{:02x}",
                    header.version >> 8,
                    header.version & 0xff
                )),
                extra: Vec::new(),
            })
        }
        _ => Err(format!("unsupported extension: {ext}")),
    }
}

fn send(msg: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{msg}");
    let _ = out.flush();
}

fn preview(id: &Value, path: &Path) {
    match probe(path) {
        Ok(info) => {
            let m = &info.metadata;
            let mut properties: Vec<Value> = vec![json!(["Format", info.format])];
            if let Some(version) = &info.version {
                properties.push(json!(["Version", version]));
            }
            for (label, value) in [
                ("Title", &m.title),
                ("Game", &m.album),
                ("Artist", &m.artist),
                ("System", &m.system_name),
                ("Release", &m.release_date),
            ] {
                if let Some(v) = value {
                    properties.push(json!([label, v]));
                }
            }
            if !info.chips.is_empty() {
                properties.push(json!(["Chips", info.chips.join(", ")]));
            }
            if let Some(length) = &info.length {
                properties.push(json!(["Length", length]));
            }
            for (label, value) in &info.extra {
                properties.push(json!([label, value]));
            }
            send(&json!({
                "type": "previewresult",
                "id": id,
                "title": m.title.clone().unwrap_or_else(|| {
                    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
                }),
                "body": m.comment.clone().unwrap_or_default(),
                "properties": properties,
                "playback": if matches!(info.format, "VGM" | "MDX" | "S98" | "XGM") { Some("chipstream") } else { None },
                "truncated": false,
                "error": "",
            }));
        }
        Err(e) => send(&json!({"type": "previewresult", "id": id, "error": e})),
    }
}

fn columns(id: &Value, paths: &[Value]) {
    let mut rows = BTreeMap::new();
    for p in paths {
        let Some(path_str) = p.as_str() else { continue };
        let Ok(info) = probe(Path::new(path_str)) else {
            continue;
        };
        let m = &info.metadata;
        rows.insert(
            path_str.to_owned(),
            json!({
                "title": m.title.clone().unwrap_or_default(),
                "game": m.album.clone().unwrap_or_default(),
                "chips": info.chips.join(", "),
                "length": info.length.clone().unwrap_or_default(),
            }),
        );
    }
    send(&json!({"type": "columnsresult", "id": id, "rows": rows, "error": ""}));
}

fn main() {
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        match msg.get("type").and_then(Value::as_str) {
            Some("preview") => {
                if let Some(path) = msg.get("path").and_then(Value::as_str) {
                    preview(&msg["id"], Path::new(path));
                }
            }
            Some("columns") => {
                let paths = msg
                    .get("paths")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                columns(&msg["id"], &paths);
            }
            _ => {}
        }
    }
}
