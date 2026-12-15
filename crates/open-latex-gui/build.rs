fn main() {
    println!("cargo:rerun-if-changed=assets/app-icon.jpg");

    #[cfg(windows)]
    {
        use std::path::PathBuf;
        let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR missing"));
        let ico_path = out_dir.join("app-icon.ico");
        let src = PathBuf::from("assets/app-icon.jpg");

        if src.exists() {
            let img = image::open(&src)
                .expect("Failed to open assets/app-icon.jpg")
                .resize_exact(256, 256, image::imageops::FilterType::Lanczos3);
            img.save_with_format(&ico_path, image::ImageFormat::Ico)
                .expect("Failed to write app-icon.ico");

            let mut res = winresource::WindowsResource::new();
            res.set_icon(ico_path.to_str().expect("Non-UTF8 OUT_DIR"));
            res.set("ProductName", "Open-LaTeX");
            res.set(
                "FileDescription",
                "Open-LaTeX — Local LaTeX Studio & Agent IDE",
            );
            res.compile()
                .expect("Failed to embed Windows icon resource");
        }
    }
}
