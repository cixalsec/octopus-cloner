fn main() {
    // Pasang ikon gurita + info produk ke file .exe Windows.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "OCTOPUS CLONER");
        res.set("FileDescription", "OCTOPUS CLONER - website cloner berbasis Rust");
        res.set("CompanyName", "Rudy Bule");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Gagal memasang ikon Windows: {e}");
        }
    }
    println!("cargo:rerun-if-changed=assets/icon.ico");
}
