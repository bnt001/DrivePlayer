fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=assets/drive-player.ico");
    println!("cargo:rerun-if-env-changed=DRIVE_PLAYER_UPDATE_REPOSITORY");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }

    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("assets/drive-player.ico")
        .set("FileDescription", "Drive Player")
        .set("ProductName", "Drive Player")
        .set("OriginalFilename", "DrivePlayer.exe");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
        && std::env::var_os("HOST") != std::env::var_os("TARGET")
    {
        resource
            .set_toolkit_path(".")
            .set_windres_path("x86_64-w64-mingw32-windres")
            .set_ar_path("x86_64-w64-mingw32-ar");
    }
    resource.compile()
}
