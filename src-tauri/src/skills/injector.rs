use super::{
    catalog_lock,
    models::SkillInjectResult,
    paths::{
        is_junction, is_reparse, pin_directory, pin_entry, regular_file, target_id, validate_id,
        Layout, Target,
    },
    scanner::{detected_agents, discover},
};
use std::{
    collections::HashSet,
    fs,
    io::{self, Read, Write},
    os::windows::{ffi::OsStrExt, fs::MetadataExt, io::AsRawHandle},
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::Win32::Storage::FileSystem::{
    FileDispositionInfo, GetFileInformationByHandle, GetVolumeInformationByHandleW, MoveFileExW,
    SetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DIRECTORY,
    FILE_DISPOSITION_INFO, FILE_GENERIC_READ,
};

const RECEIPT_PREFIX: &str = ".agent-launcher-copy-";

fn receipt_text(file: &fs::File, id: &str, target: &Target) -> io::Result<String> {
    // The receipt file stays in the same parent during publication. A copied receipt
    // in another installation gets a different file identity, even with identical bytes.
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    let created = (u64::from(info.ftCreationTime.dwHighDateTime) << 32)
        | u64::from(info.ftCreationTime.dwLowDateTime);
    Ok(format!(
        "Agent Launcher skill copy v1\n{}\n{}\n{:08x}:{index:016x}:{created:016x}\n",
        target.id,
        id.to_lowercase(),
        info.dwVolumeSerialNumber
    ))
}

fn write_receipt(dir: &Path, id: &str, target: &Target) -> io::Result<()> {
    let path = dir.join(format!("{RECEIPT_PREFIX}{}", uuid::Uuid::new_v4()));
    let mut file = fs::File::create_new(path)?;
    // Allocate the first cluster before recording the identity on FAT-family volumes.
    file.set_len(1)?;
    let text = receipt_text(&file, id, target)?;
    file.write_all(text.as_bytes())
}

fn owned_receipt(dest: &Path, id: &str, target: &Target) -> io::Result<Option<PathBuf>> {
    for entry in fs::read_dir(dest)? {
        let entry = entry?;
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with(RECEIPT_PREFIX)
            || !regular_file(&entry.path())
        {
            continue;
        }
        let file = pin_entry(&entry.path(), FILE_GENERIC_READ)?;
        if is_reparse(&file.metadata()?) {
            continue;
        }
        let expected = receipt_text(&file, id, target)?;
        let mut data = Vec::new();
        file.take(expected.len() as u64 + 1)
            .read_to_end(&mut data)?;
        if data == expected.as_bytes() {
            return Ok(Some(entry.path()));
        }
    }
    Ok(None)
}

fn ntfs_volume(dir: &fs::File) -> Option<u32> {
    let mut serial = 0;
    let mut name = [0u16; 32];
    // Query the actual mounted volume, including volumes mounted below a drive root.
    let ok = unsafe {
        GetVolumeInformationByHandleW(
            dir.as_raw_handle(),
            null_mut(),
            0,
            &mut serial,
            null_mut(),
            null_mut(),
            name.as_mut_ptr(),
            name.len() as u32,
        )
    };
    (ok != 0 && name.starts_with(&[b'N' as u16, b'T' as u16, b'F' as u16, b'S' as u16, 0]))
        .then_some(serial)
}

fn copy_directory(source: &Path, dest: &Path) -> io::Result<()> {
    let _source = pin_directory(source)?;
    fs::create_dir(dest)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        validate_id(
            name.to_str()
                .ok_or_else(|| io::Error::other("技能包文件名无法表示为 UTF-8"))?,
        )
        .map_err(io::Error::other)?;
        let path = entry.path();
        let out = dest.join(name);
        let meta = fs::symlink_metadata(&path)?;
        if is_reparse(&meta) {
            return Err(io::Error::other(format!(
                "技能包包含重解析点，无法安全复制：{}",
                path.display()
            )));
        }
        if meta.is_dir() {
            copy_directory(&path, &out)?;
        } else {
            let mut input = pin_entry(&path, FILE_GENERIC_READ)?;
            let meta = input.metadata()?;
            if !meta.is_file() || is_reparse(&meta) {
                return Err(io::Error::other("技能文件已改变"));
            }
            io::copy(&mut input, &mut fs::File::create_new(out)?)?;
        }
    }
    Ok(())
}

// Commit on the destination volume. With flags = 0 Windows never replaces an existing entry.
fn publish(staged: &Path, dest: &Path) -> io::Result<()> {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    if unsafe { MoveFileExW(wide(staged).as_ptr(), wide(dest).as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(super) fn publish_install(
    source: &Path,
    target: &Target,
    id: &str,
    try_link: bool,
) -> io::Result<&'static str> {
    let dest = target.dir.join(id);
    let staging = tempfile::tempdir_in(&target.dir)?;
    let link = staging.path().join("link");
    if try_link && junction::create(source, &link).is_ok() {
        if fs::canonicalize(&link).is_ok_and(|p| p == source) {
            if let Err(e) = publish(&link, &dest) {
                fs::remove_dir(&link)?;
                return Err(e);
            }
            return Ok("已创建目录联接");
        }
        fs::remove_dir(&link)?;
    }
    let copy = staging.path().join("copy");
    copy_directory(source, &copy)?;
    if !regular_file(&copy.join("SKILL.md")) {
        return Err(io::Error::other("复制期间技能源文件已改变"));
    }
    write_receipt(&copy, id, target)?;
    publish(&copy, &dest)?;
    Ok("已安装独立副本")
}

fn install_one(
    layout: &Layout,
    source: &Path,
    target: &Target,
    id: &str,
) -> io::Result<&'static str> {
    let _library = pin_directory(
        source
            .parent()
            .ok_or_else(|| io::Error::other("无效的技能源目录"))?,
    )?;
    let source_dir = pin_directory(source)?;
    if fs::canonicalize(source)? != source || !regular_file(&source.join("SKILL.md")) {
        return Err(io::Error::other("技能源目录已改变，请重新扫描"));
    }
    let roots = layout.pin_target_root(target, true)?;
    let dest = target.dir.join(id);
    match pin_entry(&dest, 0) {
        Ok(entry) => {
            let meta = entry.metadata()?;
            if is_reparse(&meta)
                && is_junction(&entry)?
                && fs::canonicalize(&dest).is_ok_and(|p| p == source)
            {
                return Ok("已联接此技能");
            }
            if !is_reparse(&meta)
                && meta.is_dir()
                && regular_file(&dest.join("SKILL.md"))
                && owned_receipt(&dest, id, target)?.is_some()
            {
                return Ok("已安装此技能的副本");
            }
            return Err(io::Error::other("目标已有同名条目，已保留原内容"));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    let try_link = source.components().next() == target.dir.components().next()
        && ntfs_volume(&source_dir).is_some_and(|v| Some(v) == ntfs_volume(roots.last().unwrap()));
    publish_install(source, target, id, try_link)
}

// Mark the pinned entry for nonrecursive deletion on close. A junction handle was
// opened with OPEN_REPARSE_POINT, so this cannot delete anything in its target.
fn delete_entry(entry: &fs::File) -> io::Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    if unsafe {
        SetFileInformationByHandle(
            entry.as_raw_handle(),
            FileDispositionInfo,
            (&raw const info).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn remove_owned_copy(
    dest: &Path,
    entry: &fs::File,
    receipt: &Path,
    id: &str,
    target: &Target,
) -> io::Result<()> {
    // Keep the receipt until every child is gone. A sharing violation can then be retried.
    for child in fs::read_dir(dest)? {
        let child = child?;
        if child.path() == receipt {
            continue;
        }
        let path = child.path();
        let meta = fs::symlink_metadata(&path)?;
        if is_reparse(&meta) && meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0 {
            fs::remove_dir(path)?;
        } else if meta.is_dir() {
            fs::remove_dir_all(path)?;
        } else {
            fs::remove_file(path)?;
        }
    }
    fs::remove_file(receipt)?;
    if let Err(e) = delete_entry(entry) {
        write_receipt(dest, id, target)?;
        return Err(e);
    }
    Ok(())
}

fn uninstall_one(layout: &Layout, target: &Target, id: &str) -> io::Result<&'static str> {
    let _roots = match layout.pin_target_root(target, false) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok("技能未安装"),
        result => result?,
    };
    let dest = target.dir.join(id);
    let entry = match pin_entry(&dest, DELETE) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok("技能未安装"),
        result => result?,
    };
    let meta = entry.metadata()?;
    if is_reparse(&meta) && is_junction(&entry)? {
        let link = fs::read_link(&dest)?;
        // Compare Win32 and verbatim spellings even after the source has been removed.
        let stored = crate::process::normalized_executable(&link.to_string_lossy());
        let physical = fs::canonicalize(&dest).ok();
        let points_to_library = layout.central.iter().any(|root| {
            stored == crate::process::normalized_executable(&root.join(id).to_string_lossy())
                || physical
                    .as_ref()
                    .is_some_and(|p| layout.skill_path(root, id, true).as_ref() == Some(p))
        });
        if !points_to_library {
            return Err(io::Error::other("同名联接指向其他位置，已保留"));
        }
        delete_entry(&entry)?;
        return Ok("已解除目录联接");
    }
    if is_reparse(&meta) || !meta.is_dir() {
        return Err(io::Error::other("目标已有其他同名条目，已保留"));
    }
    let receipt = owned_receipt(&dest, id, target)?
        .ok_or_else(|| io::Error::other("同名目录没有启动器副本记录，已保留"))?;
    let physical = fs::canonicalize(&dest)?;
    if layout
        .central
        .iter()
        .any(|r| fs::canonicalize(r.join(id)).is_ok_and(|p| p == physical))
    {
        return Err(io::Error::other("中央库正在引用此目录，已保留"));
    }
    remove_owned_copy(&dest, &entry, &receipt, id, target)?;
    Ok("已移除技能副本")
}

fn for_targets(
    layout: &Layout,
    id: &str,
    ids: &[String],
    action: impl Fn(&Target) -> io::Result<&'static str>,
) -> Vec<SkillInjectResult> {
    let mut seen = HashSet::new();
    ids.iter()
        .map(|v| target_id(v))
        .filter(|v| seen.insert(*v))
        .map(|agent| {
            let result = layout
                .targets
                .iter()
                .find(|t| t.id == agent)
                .ok_or_else(|| io::Error::other("该 Agent 没有已知的技能目录"))
                .and_then(&action);
            SkillInjectResult {
                skill_id: id.into(),
                agent_signature_id: agent.into(),
                success: result.is_ok(),
                message: match result {
                    Ok(m) => m.to_owned(),
                    Err(e) => e.to_string(),
                },
            }
        })
        .collect()
}

pub(super) fn inject_in(
    layout: &Layout,
    id: &str,
    ids: &[String],
) -> Result<Vec<SkillInjectResult>, String> {
    validate_id(id)?;
    let source = layout
        .find_skill(id, true)
        .ok_or_else(|| format!("中央技能库中未找到 {id}"))?;
    Ok(for_targets(layout, id, ids, |t| {
        install_one(layout, &source, t, id)
    }))
}

pub fn inject_skill(
    skill_id: &str,
    target_agent_ids: &[String],
) -> Result<Vec<SkillInjectResult>, String> {
    let _guard = catalog_lock()?;
    inject_in(&Layout::for_user()?, skill_id, target_agent_ids)
}

pub(super) fn unlink_in(
    layout: &Layout,
    id: &str,
    ids: &[String],
) -> Result<Vec<SkillInjectResult>, String> {
    validate_id(id)?;
    Ok(for_targets(layout, id, ids, |t| {
        uninstall_one(layout, t, id)
    }))
}

pub fn unlink_skill(
    skill_id: &str,
    target_agent_ids: &[String],
) -> Result<Vec<SkillInjectResult>, String> {
    let _guard = catalog_lock()?;
    unlink_in(&Layout::for_user()?, skill_id, target_agent_ids)
}

pub(super) fn inject_all_in(
    layout: &Layout,
    detected: &HashSet<String>,
) -> Result<Vec<SkillInjectResult>, String> {
    let ids: Vec<_> = layout
        .targets
        .iter()
        .filter(|t| detected.contains(t.id))
        .map(|t| t.id.to_owned())
        .collect();
    let mut results = Vec::new();
    if ids.is_empty() {
        return Ok(results);
    }
    for item in discover(layout, true)? {
        results.extend(for_targets(layout, &item.id, &ids, |t| {
            install_one(layout, &item.path, t, &item.id)
        }));
    }
    Ok(results)
}

pub fn inject_all_to_detected_agents() -> Result<Vec<SkillInjectResult>, String> {
    let detected = detected_agents()?;
    let _guard = catalog_lock()?;
    inject_all_in(&Layout::for_user()?, &detected)
}
