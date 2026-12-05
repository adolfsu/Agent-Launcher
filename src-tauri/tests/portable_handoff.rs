// A separate test executable lets the original process really exit before the
// replacement takes over, without touching the user's launcher or profile.
#[path = "../src/replacement.rs"]
mod replacement;

use std::{
    fs,
    io::{self, Write},
    os::windows::process::CommandExt,
    process::Command,
    thread,
    time::{Duration, Instant},
};
const A: &[u8] = b"fixture build A";
const B: &[u8] = b"fixture build B";
const CONFIG: &[u8] = br#"{"agents":["existing"],"autostart":true}"#;

fn exercise() -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let arg = std::env::args_os().nth(1);
    if arg.as_deref() == Some("--fixture-old".as_ref()) {
        assert!(fs::read(&exe)?.ends_with(A));
        // Also test rollback while the old image is still mapped by Windows.
        let mut invalid = tempfile::NamedTempFile::new_in(exe.parent().unwrap())?;
        invalid.write_all(b"not executable")?;
        let failure = replacement::replace_and_start(&exe, invalid, true).unwrap_err();
        assert!(fs::read(&exe)?.ends_with(A), "original image not restored: {failure}");
        let mut staged = tempfile::NamedTempFile::new_in(exe.parent().unwrap())?;
        io::copy(
            &mut fs::File::open(exe.with_file_name("fixture-B.bin"))?,
            &mut staged,
        )?;
        return replacement::replace_and_start(&exe, staged, true);
    }
    if arg.as_deref() == Some("--after-portable-update".as_ref()) {
        replacement::wait_for_previous()?;
        assert!(std::env::args_os().any(|s| s == "--silent"));
        assert!(fs::read(&exe)?.ends_with(B));
        assert_eq!(fs::read(exe.with_file_name("config.json"))?, CONFIG);
        fs::write(exe.with_file_name("new-ready"), b"ready")?;
        return Ok(());
    }
    let temp = tempfile::tempdir()?;
    let dir = temp.path().join("路径 with spaces");
    fs::create_dir(&dir)?;
    let original = dir.join("改过名字.exe");
    let next = dir.join("fixture-B.bin");
    for (file, label) in [(&original, A), (&next, B)] {
        fs::copy(&exe, file)?;
        fs::OpenOptions::new()
            .append(true)
            .open(file)?
            .write_all(label)?;
    }
    fs::write(dir.join("config.json"), CONFIG)?;
    assert!(Command::new(&original)
        .arg("--fixture-old")
        .creation_flags(0x08000000)
        .status()?
        .success());
    let deadline = Instant::now() + Duration::from_secs(15);
    while !dir.join("new-ready").is_file() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(30));
    }
    assert_eq!(fs::read(dir.join("new-ready"))?, b"ready");
    assert_eq!(fs::read(&original)?, fs::read(next)?);
    assert!(!fs::read_dir(&dir)?
        .flatten()
        .any(|e| e.file_name().to_string_lossy().contains("previous-")));
    println!("portable_handoff: updated executable at its original path, old process exited, silent restart and config preserved");
    Ok(())
}
fn main() {
    exercise().unwrap();
}
