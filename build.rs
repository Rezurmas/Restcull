// Embeds the icon and metadata in restcull.exe (Windows only; needs rc.exe from the Windows SDK, included in Visual Studio Build Tools).
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    // the UI is embedded at compile time: without this a rebuild after `npm run build` can ship the old UI
    println!("cargo:rerun-if-changed=ui/dist");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Restcull");
        res.set("FileDescription", "Restcull: JPG and RAW photo culling");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the icon: {e}");
        }
    }
}
