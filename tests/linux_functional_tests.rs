//! Run only inside a dedicated synthetic X11 display (xvfb-run).
#![cfg(target_os = "linux")]

use image::{Rgba, RgbaImage};
use rustysnip::annotations::{Annotation, rasterize};
use rustysnip::capture::{RecordingSettings, RegionRecorder, RegionRequest, capture_all_monitors};
use rustysnip::geometry::{PhysicalPoint, PhysicalRect};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Fixture(Child);

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start_fixture() -> Fixture {
    let binary = std::env::var_os("RUSTYSNIP_PATTERN_BIN").expect("path to compiled X11 fixture");
    let mut fixture = Fixture(
        Command::new(binary)
            .stdout(Stdio::piped())
            .spawn()
            .expect("start persistent synthetic X11 window"),
    );
    let mut line = String::new();
    BufReader::new(fixture.0.stdout.take().unwrap())
        .read_line(&mut line)
        .expect("fixture readiness");
    assert_eq!(line.trim(), "ready");
    // Its X connection remains alive until the test (including video/GIF)
    // finishes. xsetroot alone disconnects and the server may reset.
    fixture
}

fn assert_color(actual: &[u8], expected: [u8; 3], tolerance: u8) {
    assert!(
        actual[..3]
            .iter()
            .zip(expected)
            .all(|(&got, want)| got.abs_diff(want) <= tolerance),
        "captured pixel {:?}, expected {:?} (tolerance {})",
        &actual[..3],
        expected,
        tolerance
    );
}

#[test]
#[ignore = "requires dedicated synthetic X11 display and OCR data"]
fn synthetic_capture_ocr_record_gif() {
    assert!(
        std::env::var("RUSTYSNIP_SYNTHETIC_DISPLAY").as_deref() == Ok("1"),
        "run only on a dedicated synthetic display"
    );
    let _fixture = start_fixture();
    let captures = capture_all_monitors().expect("X11 monitor capture");
    let monitor = &captures[0];
    assert!(monitor.image.width() >= 400 && monitor.image.height() >= 300);
    // Exact color tests on two different patches prove capture contains
    // the actual synthetic window, not black/empty frames or a known image.
    assert_color(&monitor.image.get_pixel(80, 80).0, [0x33, 0x55, 0x77], 0);
    assert_color(&monitor.image.get_pixel(260, 80).0, [0x99, 0x66, 0x33], 0);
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
    // H.264 YUV420 and GIF quantization can differ slightly from RGB.
    for frame in [frames.first().unwrap(), frames.last().unwrap()] {
        assert_color(&frame.buffer().get_pixel(80, 80).0, [0x33, 0x55, 0x77], 20);
        assert_color(&frame.buffer().get_pixel(260, 80).0, [0x99, 0x66, 0x33], 20);
    }
    std::fs::remove_dir_all(dir).unwrap();
    eprintln!("synthetic X11 capture, real OCR and 2-second MP4 → GIF passed");
}
