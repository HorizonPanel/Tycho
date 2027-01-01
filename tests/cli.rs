use std::{fs, process::Command};

#[test]
fn update_contract() {
    let dir = std::env::temp_dir().join(format!(
        "Tycho тест {}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let file = dir.join("extensions/org.horizon.tycho.json");
    fs::create_dir(&dir).unwrap();
    let exe = env!("CARGO_BIN_EXE_horizon-tycho");
    let run = |args: &[&str]| {
        Command::new(exe)
            .env("HORIZON_HOME", &dir)
            .args(args)
            .output()
            .unwrap()
    };
    let response = run(&["--version"]);
    assert!(response.status.success());
    assert_eq!(
        String::from_utf8(response.stdout).unwrap().trim(),
        concat!("Tycho ", env!("CARGO_PKG_VERSION"))
    );
    for args in [
        ["--pipe", r"\\server\pipe\other"],
        ["--pipe", r"\\.\pipe\..\other"],
        ["--register", "--version"],
    ] {
        assert!(!run(&args).status.success());
    }
    assert!(!file.exists());
    for flag in ["--register-horizon", "--register"] {
        assert!(run(&[flag]).status.success());
        let data: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(data["executable"], exe);
        assert_eq!(data["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(
            data["updates"],
            serde_json::json!({"provider":"github","repository":"HorizonPanel/Tycho","asset":"horizon-tycho.exe","channel":"stable"})
        );
        fs::write(&file, b"old").unwrap();
    }
    fs::remove_dir_all(dir).unwrap();
}
