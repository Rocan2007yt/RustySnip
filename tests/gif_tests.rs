//! Exportación GIF (Hito 4): rutas de error sin romper nada.
//! La exportación feliz está cubierta por la verificación manual del
//! probe de grabación (MP4 real -> GIF 640x360).

#[test]
fn export_gif_missing_file_errors_gracefully() {
    let missing = std::env::temp_dir().join("rustysnip-no-existe-este-video.mp4");
    let out = std::env::temp_dir().join("rustysnip-no-deberia-crearse.gif");
    let _ = std::fs::remove_file(&missing);
    let _ = std::fs::remove_file(&out);
    let result = rustysnip::capture::gif::export_gif(&missing, &out);
    assert!(
        result.is_err(),
        "un MP4 inexistente debe dar error, no pánico"
    );
    assert!(!out.exists());
}

/// CI builds a synthetic H.264 + AAC MP4 from the very same pinned shared
/// libraries before testing Rust. No external ffmpeg CLI or screen permission.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn export_gif_from_pinned_media_fixture() {
    use image::AnimationDecoder;
    let Some(input) = std::env::var_os("RUSTYSNIP_MEDIA_TEST_MP4") else {
        return; // Local builds without the fixture retain the ordinary tests.
    };
    let dir = std::env::temp_dir().join(format!("rustysnip-media-fixture-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let out = dir.join("synthetic.gif");
    rustysnip::capture::gif::export_gif(std::path::Path::new(&input), &out).unwrap();
    let file = std::fs::File::open(&out).unwrap();
    let decoder = image::codecs::gif::GifDecoder::new(std::io::BufReader::new(file)).unwrap();
    let frames = decoder.into_frames().collect_frames().unwrap();
    assert!(frames.len() >= 12, "GIF must contain a playable sequence");
    for frame in &frames {
        assert_eq!(frame.buffer().dimensions(), (64, 64));
        let pixel = frame.buffer().get_pixel(32, 32);
        assert!(pixel[0] > 16, "synthetic scene must not be black");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
