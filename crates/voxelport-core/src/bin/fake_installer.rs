//! A stand-in for an app installer, used only by the tests: it records that it ran, and with what arguments, in the file named by the
//! `VP_FAKE_INSTALL_MARK` environment variable, then exits like a quiet installer would.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Stand in for Java during server installation. Only accept the exact test fixtures.
    if args == ["-jar", "installer.jar", "--installServer"] {
        let dir = match std::fs::read_to_string("installer.jar").unwrap().as_str() {
            "forge" => "libraries/net/minecraftforge/forge/1.20.1-47.10.0",
            "neoforge" => "libraries/net/neoforged/neoforge/21.1.123",
            _ => panic!("unexpected installer"),
        };
        std::fs::create_dir_all(dir).unwrap();
        let file = if cfg!(windows) { "win_args.txt" } else { "unix_args.txt" };
        std::fs::write(std::path::Path::new(dir).join(file), "main").unwrap();
        return;
    }
    if let Ok(mark) = std::env::var("VP_FAKE_INSTALL_MARK") {
        let _ = std::fs::write(mark, format!("ran with: {}\n", args.join(" ")));
    }
}
