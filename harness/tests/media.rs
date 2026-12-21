//! Tests of media tools: charts as escaped SVG, picture edits without metadata, audio edits, and checked video edits.

use cascade_cli::media::{self, AudioOp, Chart, ChartKind, ImageOp, ImageOut, Series, VideoOp};

fn chart(kind: ChartKind) -> Chart {
    Chart {
        kind,
        title: "Sales <2026>".into(),
        labels: vec!["Q1".into(), "Q2".into(), "Q3".into()],
        series: vec![
            Series { name: "North".into(), values: vec![3.0, 5.0, -1.0] },
            Series { name: "South".into(), values: vec![2.0, 4.5, 6.0] },
        ],
        x_label: "Quarter".into(),
        y_label: "Units".into(),
    }
}

#[test]
fn charts_render_as_escaped_svg() {
    for kind in [ChartKind::Bar, ChartKind::Line, ChartKind::Area, ChartKind::Scatter] {
        let svg = media::chart_svg(&chart(kind)).unwrap();
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
        assert!(svg.contains("Sales &lt;2026&gt;") && !svg.contains("<2026>"));
        assert!(svg.contains("North") && svg.contains("Quarter"));
    }
    let mut pie = chart(ChartKind::Pie);
    pie.series = vec![Series { name: "share".into(), values: vec![1.0, 1.0, 2.0] }];
    let svg = media::chart_svg(&pie).unwrap();
    assert!(svg.contains("50.0%") && svg.matches("<path").count() == 3);
    pie.series[0].values = vec![-1.0];
    assert!(media::chart_svg(&pie).is_err());
    let mut bad = chart(ChartKind::Line);
    bad.series[0].values = vec![f64::NAN];
    assert!(media::chart_svg(&bad).is_err());
    bad.series[0].values = Vec::new();
    assert!(media::chart_svg(&bad).is_err());
}

#[test]
fn images_are_edited_and_reencoded_without_metadata() {
    let picture = image::RgbImage::from_fn(400, 200, |x, _| image::Rgb([(x % 256) as u8, 10, 200]));
    let mut png = Vec::new();
    picture.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    let ops = vec![
        ImageOp::Crop { x: 0, y: 0, width: 200, height: 200 },
        ImageOp::Resize { width: 100, height: 100, keep_aspect: true },
        ImageOp::Rotate { degrees: 90 },
        ImageOp::Grayscale,
        ImageOp::Brighten { amount: 20 },
    ];
    let (jpeg, w, h) = media::edit_image(&png, &ops, ImageOut::Jpeg).unwrap();
    assert_eq!((w, h), (100, 100));
    assert!(jpeg.starts_with(&[0xff, 0xd8]));
    assert!(!jpeg.windows(4).any(|w| w == b"Exif"));
    assert!(media::edit_image(&png, &[ImageOp::Crop { x: 390, y: 0, width: 20, height: 20 }], ImageOut::Png).is_err());
    assert!(media::edit_image(&png, &[ImageOp::Rotate { degrees: 45 }], ImageOut::Png).is_err());
    let (webp, ..) = media::edit_image(&png, &[], ImageOut::Webp).unwrap();
    assert!(webp.starts_with(b"RIFF"));
}

#[test]
fn audio_is_trimmed_mixed_faded_and_summarized() {
    let rate = 8000;
    let samples: Vec<f32> = (0..rate * 2)
        .flat_map(|i| {
            let v = ((i as f32) * 0.05).sin() * 0.25;
            [v, -v]
        })
        .collect();
    let wav = media::write_wav(&media::Audio { rate: rate as u32, channels: 2, samples });
    let audio = media::read_wav(&wav).unwrap();
    assert_eq!((audio.channels, audio.rate), (2, 8000));
    assert!((audio.seconds() - 2.0).abs() < 1e-6);
    let edited = media::edit_audio(
        audio,
        &[
            AudioOp::Trim { start: 0.5, end: 1.5 },
            AudioOp::Mono,
            AudioOp::Normalize { peak: 0.9 },
            AudioOp::FadeIn { seconds: 0.1 },
            AudioOp::Gain { decibels: -6.0 },
            AudioOp::Reverse,
        ],
    )
    .unwrap();
    assert_eq!(edited.channels, 1);
    assert!((edited.seconds() - 1.0).abs() < 1e-3);
    let peaks = media::peaks(&edited, 50);
    assert_eq!(peaks.len(), 50);
    assert!(peaks.iter().all(|p| *p <= 1.0));
    assert!(media::read_wav(&media::write_wav(&edited)).is_ok());
    assert!(media::read_wav(b"RIFF0000WAVEjunk").is_err());
    assert!(media::edit_audio(edited, &[AudioOp::Trim { start: 2.0, end: 1.0 }]).is_err());
}

#[test]
fn video_edits_take_plain_names_and_times_in_range() {
    assert!(media::check_video(&VideoOp::Trim { start: 1.0, end: 3.5 }, "in.mp4", "out.mp4").is_ok());
    assert!(media::check_video(&VideoOp::Trim { start: 3.0, end: 1.0 }, "in.mp4", "out.mp4").is_err());
    assert!(media::check_video(&VideoOp::ToMp4, "-i", "out.mp4").is_err());
    assert!(media::check_video(&VideoOp::ToMp4, "http://x/in.m3u8", "out.mp4").is_err());
    assert!(media::check_video(&VideoOp::ToMp4, "../in.mp4", "out.mp4").is_err());
    assert!(media::check_video(&VideoOp::Gif { start: 0.0, seconds: 90.0, width: 320 }, "a.mp4", "a.gif").is_err());
}
