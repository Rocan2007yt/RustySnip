//! Run only inside a dedicated synthetic X11 display (xvfb-run).
#![cfg(target_os = "linux")]

use image::{Rgba, RgbaImage};
use rustysnip::annotations::{Annotation, rasterize};
use rustysnip::capture::{RecordingSettings, RegionRecorder, RegionRequest, capture_all_monitors};
use rustysnip::geometry::{PhysicalPoint, PhysicalRect};
use std::time::{Duration, Instant};

#[test]
#[ignore = "requires dedicated synthetic X11 display and OCR data"]
fn synthetic_capture_ocr_record_gif() {
    assert!(
        std::env::var("RUSTYSNIP_SYNTHETIC_DISPLAY").as_deref() == Ok("1"),
        "run only on a dedicated synthetic display"
    );
    // Root window of the isolated Xvfb instance, never the user's desktop.
    let status = std::process::Command::new("xsetroot")
        .args(["-solid", "#335577"])
        .status()
        .unwrap();
    assert!(status.success());
    let captures = capture_all_monitors().expect("X11 monitor capture");
    let monitor = &captures[0];
    assert!(monitor.image.width() >= 320 && monitor.image.height() >= 240);
    let pixel = monitor.image.get_pixel(10, 10).0;
    assert_eq!(
        &pixel[..3],
        &[0x33, 0x55, 0x77],
        "captured root is synthetic color"
    );
    let dir = std::env::temp_dir().join(format!("rustysnip-e2e-{}", std::process::id()));
    let output = dir.join("new-directory").join("synthetic.mp4");
    let saved = rustysnip::storage::save_png(
        &image::DynamicImage::ImageRgba8(monitor.image.clone()),
        &dir,
        rustysnip::storage::DateTimeParts {
            year: 2026,
            month: 12,
            day: 31,
            hour: 12,
            minute: 0,
            second: 0,
        },
    )
    .unwrap();
    assert_eq!(image::open(saved).unwrap().to_rgba8(), monitor.image);
    rustysnip::clipboard::copy_image(&monitor.image).unwrap();
    let mut reader = arboard::Clipboard::new().unwrap();
    let copied = reader.get_image().unwrap();
    assert_eq!(
        (copied.width, copied.height),
        (
            monitor.image.width() as usize,
            monitor.image.height() as usize
        )
    );
    assert_eq!(copied.bytes.as_ref(), monitor.image.as_raw().as_slice());
    rustysnip::clipboard::copy_text("ROCAN 4827").unwrap();
    assert_eq!(reader.get_text().unwrap(), "ROCAN 4827");
    drop(reader);
    rustysnip::clipboard::release();
    let base = RgbaImage::from_pixel(640, 140, Rgba([255, 255, 255, 255]));
    let text_image = rasterize(
        &base,
        &[Annotation::Text {
            pos: PhysicalPoint::new(20, 92),
            text: "ROCAN 4827".to_string(),
            size: 60.0,
            color: [0, 0, 0, 255],
        }],
    );
    let result = rustysnip::ocr::recognize(&text_image).expect("actual Tesseract OCR");
    assert!(
        result.full_text().to_uppercase().contains("ROCAN 4827"),
        "{:?}",
        result.full_text()
    );
    let bounds = monitor.info.bounds;
    let recorder = RegionRecorder::start(RegionRequest {
        rect: PhysicalRect::new(bounds.x, bounds.y, 320, 240),
        monitor: monitor.info.clone(),
        monitor_index: 0,
        settings: RecordingSettings {
            fps: 15,
            microphone: false,
            system_audio: false,
            include_cursor: false,
        },
        output_path: output.clone(),
    })
    .expect("first recording in nonexistent directory");
    let deadline = Instant::now() + Duration::from_secs(30);
    while recorder.stats().media_elapsed < Duration::from_secs(2) && !recorder.is_finished() {
        assert!(Instant::now() < deadline, "recording didn't progress");
        std::thread::sleep(Duration::from_millis(100));
    }
    recorder.request_stop();
    while !recorder.is_finished() {
        assert!(Instant::now() < deadline, "recording didn't stop");
        std::thread::sleep(Duration::from_millis(100));
    }
    recorder.wait().expect("valid MP4");
    assert!(output.metadata().unwrap().len() > 0);
    {
        let mut movie = ffmpeg_next::format::input(&output).unwrap();
        let stream = movie
            .streams()
            .best(ffmpeg_next::media::Type::Audio)
            .expect("AAC track");
        let index = stream.index();
        let mut decoder =
            ffmpeg_next::codec::context::Context::from_parameters(stream.parameters())
                .unwrap()
                .decoder()
                .audio()
                .unwrap();
        let mut decoded_samples = 0usize;
        for (stream, packet) in movie.packets() {
            if stream.index() == index {
                decoder.send_packet(&packet).unwrap();
                let mut frame = ffmpeg_next::frame::Audio::empty();
                while decoder.receive_frame(&mut frame).is_ok() {
                    decoded_samples += frame.samples();
                }
            }
        }
        assert!(decoded_samples >= 48_000, "expected decodable AAC stream");
    }
    let gif = dir.join("synthetic.gif");
    rustysnip::capture::gif::export_gif(&output, &gif).expect("real GIF export of recorded clip");
    use image::AnimationDecoder;
    let decoder = image::codecs::gif::GifDecoder::new(std::io::BufReader::new(
        std::fs::File::open(gif).unwrap(),
    ))
    .unwrap();
    let frames = decoder.into_frames().collect_frames().unwrap();
    assert!(frames.len() >= 12, "expected playable multi-frame GIF");
    assert_eq!(frames[0].buffer().dimensions(), (320, 240));
    std::fs::remove_dir_all(dir).unwrap();
    eprintln!("synthetic X11 capture, real OCR and 2-second MP4 → GIF passed");
}
