fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=icons/icon.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("icons/icon.ico");
    res.set_manifest_file("app.manifest");
    if let Err(e) = res.compile() {
        println!("cargo:warning=winresource failed: {e}");
    }
}
