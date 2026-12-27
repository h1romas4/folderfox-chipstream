mod support;

use std::io::Write;

use flate2::{Compression, write::GzEncoder};
use serde_json::{Value, json};
use soundlog::chip::Chip;
use soundlog::mdx::command::{MdxRest, MdxTempo};
use soundlog::mdx::document::MdxBuilder;
use soundlog::mdx::pdx::PdxBuilder;
use soundlog::meta::Gd3;
use soundlog::s98::{S98Builder, S98Command, S98Device, S98DeviceType, S98Header, S98Version};
use soundlog::vgm::VgmBuilder;
use soundlog::vgm::command::{Instance, WaitSamples};
use soundlog::xgm::{XgmBuilder, XgmCommand, XgmTiming, XgmTrack};

use support::{Fixtures, path_string, run_plugin};

fn assert_properties(response: &Value, expected: &[Value]) {
    assert_eq!(response["type"], "previewresult");
    assert_eq!(response["error"], "");
    let properties = response["properties"].as_array().unwrap();
    for property in expected {
        assert!(properties.contains(property), "missing {property}");
    }
}

#[test]
fn vgm_and_vgz_previews_and_columns() {
    let fixtures = Fixtures::new();
    let mut builder = VgmBuilder::new();
    builder.set_version(0x172);
    builder.register_chip(Chip::Ym2612, Instance::Primary, 7_670_454);
    builder.register_chip(Chip::Sn76489, Instance::Primary, 3_579_545);
    builder
        .set_gd3(Gd3 {
            track_name_en: Some(" Track ".into()),
            game_name_origin: Some("Game".into()),
            author_name_en: Some("Artist".into()),
            notes: Some("Comment".into()),
            ..Gd3::default()
        })
        .add_vgm_command(WaitSamples(22_050))
        .set_loop_index(1)
        .add_vgm_command(WaitSamples(22_050));
    let bytes: Vec<u8> = builder.finalize().try_into().unwrap();
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&bytes).unwrap();
    let compressed = encoder.finish().unwrap();
    let vgm = fixtures.write("song.vgm", &bytes);
    let vgz = fixtures.write("song.VGZ", &compressed);
    let gzip_vgm = fixtures.write("compressed.vgm", &compressed);
    let mut untagged_builder = VgmBuilder::new();
    untagged_builder.set_version(0x101);
    let empty: Vec<u8> = untagged_builder.finalize().try_into().unwrap();
    let untagged = fixtures.write("untagged.vgm", &empty);
    let invalid = fixtures.write("bad.vgz", b"not gzip");
    let responses = run_plugin([
        json!({"type": "preview", "id": 1, "path": path_string(&vgm)}),
        json!({"type": "preview", "id": 2, "path": path_string(&vgz)}),
        json!({"type": "preview", "id": 3, "path": path_string(&gzip_vgm)}),
        json!({"type": "preview", "id": 4, "path": path_string(&untagged)}),
        json!({"type": "preview", "id": 5, "path": path_string(&invalid)}),
        json!({"type": "columns", "id": 6, "paths": [
            path_string(&vgm), path_string(&vgz), path_string(&gzip_vgm),
            path_string(&untagged), path_string(&invalid)
        ]}),
    ]);
    assert_eq!(responses.len(), 6);
    for response in &responses[..3] {
        assert_eq!(response["playback"], "chipstream");
        assert_eq!(response["title"], "Track");
        assert_eq!(response["body"], "Comment");
        assert_eq!(response["properties"][0], json!(["Format", "VGM"]));
        assert_eq!(response["properties"][1], json!(["Version", "1.72"]));
        assert_properties(
            response,
            &[
                json!(["Format", "VGM"]),
                json!(["Game", "Game"]),
                json!(["Artist", "Artist"]),
                json!(["Chips", "SN76489, YM2612"]),
                json!(["Length", "0:01.00 (loop 0:00.50)"]),
            ],
        );
    }
    assert_eq!(responses[3]["title"], "untagged.vgm");
    assert_eq!(responses[3]["properties"][1], json!(["Version", "1.01"]));
    assert_properties(&responses[3], &[json!(["Format", "VGM"])]);
    assert!(!responses[4]["error"].as_str().unwrap().is_empty());
    let rows = responses[5]["rows"].as_object().unwrap();
    assert_eq!(rows.len(), 4);
    for path in [&vgm, &vgz, &gzip_vgm] {
        assert_eq!(
            rows[path_string(path)],
            json!({
                "title": "Track",
                "game": "Game",
                "chips": "SN76489, YM2612",
                "length": "0:01.00 (loop 0:00.50)"
            })
        );
    }
    assert_eq!(rows[path_string(&untagged)]["title"], "");
}

#[test]
fn mdx_preview_columns_and_case_insensitive_pdx() {
    let fixtures = Fixtures::new();
    let mut builder = MdxBuilder::new();
    builder
        .set_title("MDX Track")
        .set_pdx_name(Some("bank"))
        .add_mdx_command(0, MdxTempo { value: 200 })
        .add_mdx_command(0, MdxRest { ticks: 3 });
    let mdx = fixtures.write("song.MDX", &builder.finalize().unwrap().to_bytes().unwrap());
    let mut pdx = PdxBuilder::new();
    pdx.set_sample(0, 0, vec![0x12; 256]).unwrap();
    fixtures.write("BANK.PDX", &pdx.finalize().to_bytes());
    let plain = fixtures.write(
        "untagged.mdx",
        &MdxBuilder::new().finalize().unwrap().to_bytes().unwrap(),
    );
    let invalid = fixtures.write("bad.mdx", b"not mdx");
    let responses = run_plugin([
        json!({"type": "preview", "id": 1, "path": path_string(&mdx)}),
        json!({"type": "preview", "id": 2, "path": path_string(&plain)}),
        json!({"type": "preview", "id": 3, "path": path_string(&invalid)}),
        json!({"type": "columns", "id": 4, "paths": [
            path_string(&mdx), path_string(&plain), path_string(&invalid)
        ]}),
    ]);
    assert_eq!(responses.len(), 4);
    assert_eq!(responses[0]["title"], "MDX Track");
    assert_eq!(responses[0]["playback"], "chipstream");
    assert_properties(
        &responses[0],
        &[
            json!(["Format", "MDX"]),
            json!(["System", "Sharp X68000"]),
            json!(["Chips", "YM2151, OKIM6258"]),
            json!(["PDX", "bank"]),
            json!(["Length", "0:00.04"]),
        ],
    );
    assert_eq!(responses[1]["title"], "untagged.mdx");
    assert!(
        !responses[1]["properties"]
            .as_array()
            .unwrap()
            .iter()
            .any(|property| property[0] == "Version")
    );
    assert_properties(
        &responses[1],
        &[json!(["Format", "MDX"]), json!(["Chips", "YM2151"])],
    );
    assert!(
        !responses[1]["properties"]
            .as_array()
            .unwrap()
            .iter()
            .any(|property| property[0] == "PDX" || property[0] == "Length")
    );
    assert!(!responses[2]["error"].as_str().unwrap().is_empty());
    let rows = responses[3]["rows"].as_object().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[path_string(&mdx)],
        json!({
            "title": "MDX Track", "game": "", "chips": "YM2151, OKIM6258",
            "length": "0:00.04"
        })
    );
    assert_eq!(rows[path_string(&plain)]["title"], "");

    fixtures.write("BANK.PDX", b"invalid pdx");
    let responses = run_plugin([json!({"type": "preview", "id": 5, "path": path_string(&mdx)})]);
    assert_eq!(responses.len(), 1);
    assert_eq!(responses[0]["error"], "");
    assert!(
        !responses[0]["properties"]
            .as_array()
            .unwrap()
            .iter()
            .any(|property| property[0] == "Length")
    );
}

#[test]
fn s98_metadata_devices_and_loop_length() {
    let fixtures = Fixtures::new();
    let mut header = S98Header::new(S98Version::V3);
    header.devices = vec![
        S98Device::new(S98DeviceType::Ym2203, 4_000_000),
        S98Device::new(S98DeviceType::Ym2203, 4_000_000),
        S98Device::new(S98DeviceType::Ym2151, 4_000_000),
    ];
    let mut builder = S98Builder::new(header);
    builder
        .set_tag(b"[S98]\xef\xbb\xbftitle=Song\ngame=Game\nartist=Artist\ncomment=Notes\n".to_vec())
        .push(S98Command::Wait(50))
        .mark_loop()
        .push(S98Command::Wait(50));
    let s98 = fixtures.write("song.s98", &builder.finalize().unwrap().to_bytes().unwrap());
    let mut default = S98Builder::new(S98Header::new(S98Version::V3));
    default.push(S98Command::Wait(100));
    let untagged = fixtures.write(
        "untagged.S98",
        &default.finalize().unwrap().to_bytes().unwrap(),
    );
    let mut custom_header = S98Header::new(S98Version::V3);
    custom_header.timer_numerator = 1;
    custom_header.timer_denominator = 50;
    let mut custom = S98Builder::new(custom_header);
    custom.push(S98Command::Wait(25));
    let custom = fixtures.write(
        "custom.s98",
        &custom.finalize().unwrap().to_bytes().unwrap(),
    );
    let invalid = fixtures.write("bad.s98", b"not s98");
    let responses = run_plugin([
        json!({"type": "preview", "id": 1, "path": path_string(&s98)}),
        json!({"type": "preview", "id": 2, "path": path_string(&untagged)}),
        json!({"type": "preview", "id": 3, "path": path_string(&custom)}),
        json!({"type": "preview", "id": 4, "path": path_string(&invalid)}),
        json!({"type": "columns", "id": 5, "paths": [
            path_string(&s98), path_string(&untagged), path_string(&invalid)
        ]}),
    ]);
    assert_eq!(responses.len(), 5);
    assert_eq!(responses[0]["title"], "Song");
    assert_eq!(responses[0]["playback"], "chipstream");
    assert_eq!(responses[0]["body"], "Notes");
    assert_properties(
        &responses[0],
        &[
            json!(["Format", "S98"]),
            json!(["Game", "Game"]),
            json!(["Artist", "Artist"]),
            json!(["Chips", "YM2203, YM2151"]),
            json!(["Length", "0:01.00 (loop 0:00.50)"]),
        ],
    );
    assert_eq!(responses[1]["title"], "untagged.S98");
    assert_properties(
        &responses[1],
        &[json!(["Chips", "YM2608"]), json!(["Length", "0:01.00"])],
    );
    assert_properties(&responses[2], &[json!(["Length", "0:00.50"])]);
    assert!(!responses[3]["error"].as_str().unwrap().is_empty());
    let rows = responses[4]["rows"].as_object().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[path_string(&s98)],
        json!({
            "title": "Song", "game": "Game", "chips": "YM2203, YM2151",
            "length": "0:01.00 (loop 0:00.50)"
        })
    );
    assert_eq!(rows[path_string(&untagged)]["title"], "");
}

fn xgm(timing: XgmTiming, looping: bool, gd3: Option<Gd3>) -> Vec<u8> {
    let mut builder = XgmBuilder::new(timing);
    let frames = if timing == XgmTiming::Ntsc { 60 } else { 50 };
    let mut commands = vec![XgmCommand::Frame; frames];
    commands.push(if looping {
        XgmCommand::Loop(frames / 2)
    } else {
        XgmCommand::End
    });
    builder.add_track(XgmTrack {
        commands,
        gd3: gd3.clone(),
    });
    if looping {
        builder.add_track(XgmTrack {
            commands: vec![XgmCommand::Frame, XgmCommand::End],
            gd3,
        });
    }
    builder.finalize().unwrap().to_bytes().unwrap()
}

#[test]
fn xgm_preview_columns_and_errors() {
    let fixtures = Fixtures::new();
    let looping = fixtures.write(
        "loop.XGM",
        &xgm(
            XgmTiming::Ntsc,
            true,
            Some(Gd3 {
                track_name_en: Some(" Track One ".into()),
                game_name_origin: Some("Game".into()),
                author_name_en: Some("Composer".into()),
                notes: Some("Notes".into()),
                ..Gd3::default()
            }),
        ),
    );
    let plain = fixtures.write("plain.xgm", &xgm(XgmTiming::Pal, false, None));
    let invalid = fixtures.write("invalid.xgm", b"XGM2");

    let responses = run_plugin([
        json!({"type": "preview", "id": 1, "path": path_string(&looping)}),
        json!({"type": "preview", "id": 2, "path": path_string(&plain)}),
        json!({"type": "preview", "id": 3, "path": path_string(&invalid)}),
        json!({"type": "columns", "id": 4, "paths": [
            path_string(&looping), path_string(&plain), path_string(&invalid)
        ]}),
    ]);
    assert_eq!(responses.len(), 4);
    assert_eq!(responses[0]["title"], "Track One");
    assert_eq!(responses[0]["playback"], "chipstream");
    assert_eq!(responses[0]["body"], "Notes");
    assert_properties(
        &responses[0],
        &[
            json!(["Format", "XGM"]),
            json!(["Game", "Game"]),
            json!(["Artist", "Composer"]),
            json!(["Chips", "YM2612, SN76489"]),
            json!(["Length", "0:01.00 (loop 0:00.50)"]),
            json!(["Tracks", "2"]),
        ],
    );
    assert_eq!(responses[1]["title"], "plain.xgm");
    assert_properties(&responses[1], &[json!(["Length", "0:01.00"])]);
    assert!(!responses[2]["error"].as_str().unwrap().is_empty());
    let rows = responses[3]["rows"].as_object().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[path_string(&looping)]["title"], "Track One");
    assert_eq!(rows[path_string(&looping)]["game"], "Game");
    assert_eq!(
        rows[path_string(&looping)]["length"],
        "0:01.00 (loop 0:00.50)"
    );
    assert_eq!(rows[path_string(&plain)]["title"], "");
}

#[test]
#[ignore = "requires gst-launch-1.0 and chipstreamsrc with S98 and XGM support"]
fn s98_and_xgm_play_through_gstreamer() {
    let fixtures = Fixtures::new();
    let mut s98 = S98Builder::new(S98Header::new(S98Version::V3));
    s98.push(S98Command::Wait(100));
    let s98 = fixtures.write("song.S98", &s98.finalize().unwrap().to_bytes().unwrap());
    let xgm = fixtures.write("song.XGM", &xgm(XgmTiming::Ntsc, false, None));

    for path in [&s98, &xgm] {
        let response = run_plugin([json!({"type": "preview", "id": 1, "path": path_string(path)})]);
        assert_eq!(response[0]["playback"], "chipstream");
        let output = std::process::Command::new("gst-launch-1.0")
            .args(["-q", "chipstreamsrc"])
            .arg(format!("location={}", path_string(path)))
            .args([
                "!",
                "audioconvert",
                "!",
                "audioresample",
                "!",
                "fakesink",
                "sync=false",
            ])
            .output()
            .expect("start gst-launch-1.0");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn plugin_registers_all_formats() {
    let manifest: Value = serde_json::from_str(include_str!("../plugin/plugin.json")).unwrap();
    for extension in ["vgm", "vgz", "mdx", "s98", "xgm"] {
        assert!(
            manifest["preview_ext"]
                .as_array()
                .unwrap()
                .contains(&json!(extension))
        );
        for column in manifest["columns"].as_array().unwrap() {
            assert!(
                column["ext"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(extension))
            );
        }
    }
}
