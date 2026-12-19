// Su Windows incorpora nell'eseguibile l'icona e i dati del programma
// (quelli che si vedono in Esplora risorse -> Proprieta').
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico")
            .set("ProductName", "Drum Chopper")
            .set("FileDescription", "Drum Chopper - Sample Extractor")
            .set("InternalName", "drum-chopper")
            .set("OriginalFilename", "Drum Chopper.exe");
        if let Err(e) = res.compile() {
            println!("cargo:warning=icona Windows non incorporata: {e}");
        }
    }
}
