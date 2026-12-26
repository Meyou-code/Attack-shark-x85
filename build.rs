fn main() {
    slint_build::compile("ui/app.slint").unwrap();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("ui/icon.ico");
        // Sans compilateur de ressources, l'appli marche quand même, juste sans icône.
        if let Err(e) = r.compile() {
            println!("cargo:warning=icône non intégrée : {e}");
        }
    }
}
