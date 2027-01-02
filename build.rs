//! Gives the plugin and the app their icon and version.

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-env-changed=LINKDROP_VERSION");
    println!("cargo:rerun-if-changed=logo/icon.ico");
    let version = std::env::var("LINKDROP_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").into());
    let number = version.split('.').chain(["0"]).fold(0, |all, part| all << 16 | part.parse().unwrap_or(0));

    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("logo/icon.ico");
    for name in ["ProductName", "FileDescription"] {
        resource.set(name, "Link Drop");
    }
    for name in ["ProductVersion", "FileVersion"] {
        resource.set(name, &version);
    }
    resource.set_version_info(winresource::VersionInfo::PRODUCTVERSION, number);
    resource.set_version_info(winresource::VersionInfo::FILEVERSION, number);
    resource.compile()
}
