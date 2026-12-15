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
