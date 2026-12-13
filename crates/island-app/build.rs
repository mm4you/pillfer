fn main() {
    #[cfg(target_os = "windows")]
    {
        if std::path::Path::new("assets/pillfer.ico").exists() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/pillfer.ico");
            if let Err(err) = res.compile() {
                println!("cargo:warning=winresource skipped: {err}");
            }
        }
    }
}
