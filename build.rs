//! Incrusta el icono propio y el manifiesto DPI Per-Monitor V2 en el .exe.

fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/rusty-snip.ico")
            .set_manifest_file("assets/app.manifest")
            .set("ProductName", "RustySnip")
            .set(
                "FileDescription",
                "RustySnip - Capturas de pantalla locales",
            )
            .set("CompanyName", "RustySnip")
            .set("OriginalFilename", "rustysnip.exe");
        // Solo fallar el build si estamos en Windows y el recurso es imprescindible:
        // sin icono el .exe seguiría funcionando, pero perdería la identidad.
        if let Err(e) = res.compile() {
            eprintln!("warning: no se pudo incrustar el icono/manifiesto: {e}");
        }
    }
    println!("cargo:rerun-if-changed=assets/rusty-snip.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=build.rs");
}
