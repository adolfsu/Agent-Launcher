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
    if let Some(result) = replacement::run_watcher() {
        return result;
    }
    let exe = std::env::current_exe()?;
    let arg = std::env::args_os().nth(1);
    if arg.as_deref() == Some("--silent".as_ref()) {
        assert!(fs::read(&exe)?.ends_with(A));
        return fs::write(exe.with_file_name("restored"), b"ready");
    }
    if arg.as_deref() == Some("--fixture-old".as_ref()) {
        assert!(fs::read(&exe)?.ends_with(A));
        // Also test rollback while the old image is still mapped by Windows.
        let mut invalid = tempfile::NamedTempFile::new_in(exe.parent().unwrap())?;
        invalid.write_all(b"not executable")?;
        let failure = replacement::replace_and_start(&exe, invalid, true).unwrap_err();
        assert!(
            fs::read(&exe)?.ends_with(A),
            "original image not restored: {failure}"
        );
        let mut staged = tempfile::NamedTempFile::new_in(exe.parent().unwrap())?;
        io::copy(
            &mut fs::File::open(exe.with_file_name("fixture-B.bin"))?,
            &mut staged,
        )?;
        return replacement::replace_and_start(&exe, staged, true);
    }
    if arg.as_deref() == Some("--after-portable-update".as_ref()) {
        let hang = exe.with_file_name("hang-init").is_file();
        let pending = if hang {
            replacement::wait_for_previous_with_timeout(500)?
        } else {
            replacement::wait_for_previous()?
        }
        .unwrap();
        assert!(std::env::args_os().any(|s| s == "--silent"));
        assert!(fs::read(&exe)?.ends_with(B));
        assert_eq!(fs::read(exe.with_file_name("config.json"))?, CONFIG);
        assert!(fs::read_dir(exe.parent().unwrap())?
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("previous-")));
        if exe.with_file_name("fail-init").is_file() {
            std::process::exit(23);
        }
        if hang {
            thread::sleep(Duration::from_secs(20));
            return Err(io::Error::other("unconfirmed update was not stopped"));
        }
        pending.confirm()?;
        fs::write(exe.with_file_name("new-ready"), b"ready")?;
        return Ok(());
    }
    let temp = tempfile::tempdir()?;
    for mode in ["success", "fail-init", "hang-init"] {
        let fail = mode != "success";
        let dir = temp.path().join(format!("路径 with spaces {mode}"));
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
        if fail {
            fs::write(dir.join(mode), b"")?;
        }
        assert!(Command::new(&original)
            .arg("--fixture-old")
            .creation_flags(0x08000000)
            .status()?
            .success());
        let deadline = Instant::now() + Duration::from_secs(15);
        let marker = dir.join(if fail { "restored" } else { "new-ready" });
        while (!marker.is_file()
            || fs::read_dir(&dir)?
                .flatten()
                .any(|e| e.file_name().to_string_lossy().contains("previous-")))
            && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(30));
        }
        assert_eq!(fs::read(marker)?, b"ready");
        assert!(fs::read(&original)?.ends_with(if fail { A } else { B }));
        assert!(!fs::read_dir(&dir)?
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("previous-")));
    }
    println!("portable_handoff: initialized update committed; crashed and stalled updates restored and relaunched at the original path");
    Ok(())
}
fn main() {
    exercise().unwrap();
}
