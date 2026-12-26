fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../native/assets/app-icons/icon.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        if let Some(sdk_dir) = find_windows_sdk_bin_dir() {
            res.set_toolkit_path(&sdk_dir);
        }
        res.set_icon("../native/assets/app-icons/icon.ico");
        res.set("ProductName", "Cadenza Setup");
        res.set("FileDescription", "Cadenza Desktop Installer");
        res.set("InternalName", "CadenzaSetup");
        res.set("OriginalFilename", "CadenzaSetup.exe");
        res.compile().expect("failed to compile installer Windows resources");
    }
}

#[cfg(windows)]
fn find_windows_sdk_bin_dir() -> Option<String> {
    let arch = if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86") {
        "x86"
    } else {
        "x64"
    };
    let root = std::path::Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<_> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join(arch).join("rc.exe").exists())
        .collect();
    versions.sort();
    versions.last().map(|p| p.join(arch).to_string_lossy().into_owned())
}
