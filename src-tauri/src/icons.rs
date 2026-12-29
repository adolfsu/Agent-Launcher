use crate::models::{AgentEntry, LaunchMode};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Deserialize;
use std::{
    collections::HashMap,
    ffi::OsStr,
    fs,
    io::Read,
    mem::size_of,
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::{Component, Path, PathBuf},
    process::Command,
    ptr,
    sync::{Arc, Mutex},
};
use windows_sys::Win32::{
    Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
    },
    System::Threading::CREATE_NO_WINDOW,
    UI::{
        Shell::ExtractIconExW,
        WindowsAndMessaging::{DestroyIcon, GetIconInfo, PrivateExtractIconsW, HICON, ICONINFO},
    },
};

const PNG_PREFIX: &str = "data:image/png;base64,";
const MAX_PNG_BYTES: u64 = 512 * 1024;
const MAX_LOGO_PIXELS: usize = 1024 * 1024;

fn logo_buffer_size(w: usize, h: usize) -> Option<usize> {
    let pixels = w.checked_mul(h)?;
    (pixels > 0 && pixels <= MAX_LOGO_PIXELS).then(|| pixels * 4)
}

#[derive(Clone, Default)]
pub struct IconCache {
    entries: Arc<Mutex<HashMap<String, Option<String>>>>,
}

pub fn collect_agent_icons(agents: &[AgentEntry], cache: &IconCache) -> HashMap<String, String> {
    agents
        .iter()
        .filter_map(|a| Some((a.id.clone(), agent_icon(a, cache)?)))
        .collect()
}

fn agent_icon(agent: &AgentEntry, cache: &IconCache) -> Option<String> {
    let path = agent.executable_path.trim();
    let appx = match agent.launch_mode {
        LaunchMode::Executable if extension_is(Path::new(path), "exe") => None,
        LaunchMode::Appx => Some(appx_identity(path)?),
        _ => return None,
    };
    let key = path.replace('/', "\\").to_lowercase();
    if let Some(hit) = cache.entries.lock().unwrap().get(&key).cloned() {
        return hit;
    }

    // Missing files and packages may be installed later. Only cache completed lookups.
    let icon = if let Some((family, app_id)) = appx {
        let package = query_package_logos(family, app_id)?;
        let root = package.root.canonicalize().ok()?;
        package
            .logos
            .iter()
            .find_map(|logo| resolve_logo(&root, logo))
    } else {
        let exe = Path::new(path);
        if !exe.is_file() {
            return None;
        }
        extract_exe_icon(exe)
    };
    cache.entries.lock().unwrap().insert(key, icon.clone());
    icon
}

fn extension_is(path: &Path, ext: &str) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

struct Icon(HICON);
struct Bitmap(HBITMAP);
struct MemoryDc(HDC);

impl Drop for Icon {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { DestroyIcon(self.0) };
        }
    }
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { DeleteObject(self.0) };
        }
    }
}
impl Drop for MemoryDc {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { DeleteDC(self.0) };
        }
    }
}

pub(crate) fn extract_exe_icon(path: &Path) -> Option<String> {
    // PrivateExtractIconsW can also read standalone ICO and BMP files, even if renamed.
    let mut magic = [0; 2];
    fs::File::open(path).ok()?.read_exact(&mut magic).ok()?;
    if &magic != b"MZ" {
        return None;
    }
    let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut icon = Icon(ptr::null_mut());
    let mut id = 0;
    let n = unsafe { PrivateExtractIconsW(wide.as_ptr(), 0, 64, 64, &mut icon.0, &mut id, 1, 0) };
    if n == 1 && !icon.0.is_null() {
        if let Some(png) = icon_png(&icon) {
            return Some(png);
        }
    }
    let mut fallback = Icon(ptr::null_mut());
    let n = unsafe { ExtractIconExW(wide.as_ptr(), 0, &mut fallback.0, ptr::null_mut(), 1) };
    if n != 1 || fallback.0.is_null() {
        return None;
    }
    icon_png(&fallback)
}

fn bitmap_size(bitmap: &Bitmap) -> Option<(u32, u32)> {
    let mut bm = BITMAP::default();
    let len = size_of::<BITMAP>() as i32;
    let copied = unsafe { GetObjectW(bitmap.0, len, (&mut bm as *mut BITMAP).cast()) };
    if copied != len || !(1..=512).contains(&bm.bmWidth) || !(1..=512).contains(&bm.bmHeight) {
        return None;
    }
    Some((bm.bmWidth as u32, bm.bmHeight as u32))
}

fn dib_pixels(dc: &MemoryDc, bitmap: &Bitmap, width: u32, height: u32) -> Option<Vec<u8>> {
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    // The bitmaps are never selected into the DC; each top-down 32bpp row is DWORD-aligned.
    let mut pixels = vec![0; (width * height * 4) as usize];
    let lines = unsafe {
        GetDIBits(
            dc.0,
            bitmap.0,
            0,
            height,
            pixels.as_mut_ptr().cast(),
            &mut info,
            DIB_RGB_COLORS,
        )
    };
    (lines == height as i32).then_some(pixels)
}

pub(crate) fn shell_bitmap_png(image: windows::Win32::Graphics::Gdi::HBITMAP) -> Option<String> {
    bitmap_png(Bitmap(image.0), None)
}

fn icon_png(icon: &Icon) -> Option<String> {
    let mut info = ICONINFO::default();
    let ok = unsafe { GetIconInfo(icon.0, &mut info) };
    // GetIconInfo gives the caller two separate bitmap handles, even when only one is used.
    let (color, mask) = (Bitmap(info.hbmColor), Bitmap(info.hbmMask));
    if ok == 0 || color.0.is_null() {
        return None;
    }
    bitmap_png(color, Some(mask))
}

fn bitmap_png(color: Bitmap, mask: Option<Bitmap>) -> Option<String> {
    let (w, h) = bitmap_size(&color)?;
    let dc = MemoryDc(unsafe { CreateCompatibleDC(ptr::null_mut()) });
    if dc.0.is_null() {
        return None;
    }
    bgra_png(w, h, dib_pixels(&dc, &color, w, h)?, || {
        let mask = mask?;
        if mask.0.is_null() || bitmap_size(&mask)? != (w, h) {
            return None;
        }
        dib_pixels(&dc, &mask, w, h)
    })
}

fn bgra_png(
    w: u32,
    h: u32,
    mut pixels: Vec<u8>,
    read_mask: impl FnOnce() -> Option<Vec<u8>>,
) -> Option<String> {
    if !(1..=512).contains(&w) || !(1..=512).contains(&h) || pixels.len() != (w * h * 4) as usize {
        return None;
    }
    if pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        let mask = read_mask()?;
        if mask.len() != pixels.len() {
            return None;
        }
        for (p, m) in pixels
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(mask.as_chunks::<4>().0.iter())
        {
            p[3] = if m[..3] == [0, 0, 0] { 255 } else { 0 };
        }
    }
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, w, h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&pixels).ok()?;
        writer.finish().ok()?;
    }
    Some(data_url(&png))
}

fn data_url(png: &[u8]) -> String {
    let mut url = String::from(PNG_PREFIX);
    STANDARD.encode_string(png, &mut url);
    url
}

pub(crate) fn appx_identity(path: &str) -> Option<(&str, &str)> {
    const PREFIX: &str = "shell:AppsFolder\\";
    if !path.get(..PREFIX.len())?.eq_ignore_ascii_case(PREFIX) {
        return None;
    }
    let (family, id) = path[PREFIX.len()..].split_once('!')?;
    let (name, publisher) = family.rsplit_once('_')?;
    let valid = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    (valid(name) && valid(publisher) && valid(id)).then_some((family, id))
}

#[derive(Deserialize)]
struct PackageLogos {
    root: PathBuf,
    logos: Vec<String>,
}

fn query_package_logos(family: &str, id: &str) -> Option<PackageLogos> {
    // Pass identifiers as data, never as PowerShell or XPath source.
    const QUERY: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$family = $env:AGENT_ICON_FAMILY
$name = $family.Substring(0, $family.LastIndexOf('_'))
$pkg = Get-AppxPackage -Name $name | Where-Object { $_.PackageFamilyName -eq $family } | Select-Object -First 1
if (!$pkg -or !$pkg.InstallLocation) { return }
$manifest = Get-AppxPackageManifest -Package $pkg.PackageFullName
$apps = $manifest.SelectNodes("/*[local-name()='Package']/*[local-name()='Applications']/*[local-name()='Application']")
$app = $apps | Where-Object { $_.GetAttribute('Id') -eq $env:AGENT_ICON_APP_ID } | Select-Object -First 1
if (!$app) { return }
$visual = $app.SelectSingleNode("./*[local-name()='VisualElements']")
$logos = @(
    if ($visual) { $visual.GetAttribute('Square44x44Logo'); $visual.GetAttribute('Square150x150Logo') }
    $logo = $manifest.SelectSingleNode("/*[local-name()='Package']/*[local-name()='Properties']/*[local-name()='Logo']")
    if ($logo) { $logo.InnerText }
)
[pscustomobject]@{root = $pkg.InstallLocation; logos = @($logos | Where-Object { $_ })} | ConvertTo-Json -Compress
"#;
    let powershell = PathBuf::from(std::env::var_os("SystemRoot")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let out = Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-Command", QUERY])
        .env("AGENT_ICON_FAMILY", family)
        .env("AGENT_ICON_APP_ID", id)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}

// Prefer scale-200, then an unplated shell icon near 64px, then scale-150/100 and the base PNG.
fn logo_priority(suffix: &str) -> Option<(u8, u32)> {
    match suffix {
        ".scale-200" => Some((0, 0)),
        ".scale-150" => Some((2, 0)),
        ".scale-100" => Some((3, 0)),
        "" => Some((4, 0)),
        _ => {
            if let Some(target) = suffix.strip_prefix(".targetsize-") {
                let (size, rank) = match target.split_once('_') {
                    Some((size, "altform-unplated")) => (size, 1),
                    None => (target, 5),
                    _ => return None,
                };
                Some((rank, size.parse::<u32>().ok()?.abs_diff(64)))
            } else {
                Some((
                    6,
                    suffix
                        .strip_prefix(".scale-")?
                        .parse::<u32>()
                        .ok()?
                        .abs_diff(200),
                ))
            }
        }
    }
}

fn resolve_logo(root: &Path, logo: &str) -> Option<String> {
    let rel = Path::new(logo);
    if !extension_is(rel, "png")
        || logo.contains(':')
        || !rel.components().all(|c| matches!(c, Component::Normal(_)))
    {
        return None;
    }
    let stem = rel.file_stem()?.to_str()?.to_lowercase();
    let dir = root.join(rel.parent()?).canonicalize().ok()?;
    if !dir.starts_with(root) {
        return None;
    }
    let mut candidates: Vec<_> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !extension_is(&path, "png") {
                return None;
            }
            let name = path.file_stem()?.to_str()?.to_lowercase();
            Some((logo_priority(name.strip_prefix(&stem)?)?, path))
        })
        .collect();
    candidates.sort_unstable();
    candidates.into_iter().find_map(|(_, path)| {
        let path = path.canonicalize().ok()?;
        if !path.starts_with(root) {
            return None;
        }
        let file = fs::File::open(path).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() || meta.len() > MAX_PNG_BYTES {
            return None;
        }
        let mut png = Vec::with_capacity(meta.len() as usize);
        file.take(MAX_PNG_BYTES + 1).read_to_end(&mut png).ok()?;
        if png.len() > MAX_PNG_BYTES as usize || !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return None;
        }
        let trimmed = trim_transparent_png(&png)?;
        Some(data_url(&trimmed))
    })
}

/// Trims excessive transparent padding (common in Windows Appx tile logos such as Codex)
/// so the visible icon fills the avatar nicely with a small balanced margin.
fn trim_transparent_png(raw: &[u8]) -> Option<std::borrow::Cow<'_, [u8]>> {
    use std::borrow::Cow;
    let mut decoder = png::Decoder::new(raw);
    let header = decoder.read_header_info().ok()?;
    let budget = logo_buffer_size(header.width as usize, header.height as usize)?;
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    if reader.output_buffer_size() > budget {
        return None;
    }
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Some(Cow::Borrowed(raw));
    }
    let w = info.width as usize;
    let h = info.height as usize;
    if w == 0 || h == 0 || buf.len() < w * h * 4 {
        return None;
    }

    let (mut min_x, mut min_y) = (w, h);
    let (mut max_x, mut max_y) = (0usize, 0usize);
    for y in 0..h {
        for x in 0..w {
            let alpha = buf[(y * w + x) * 4 + 3];
            if alpha > 12 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if min_x > max_x || min_y > max_y {
        return Some(Cow::Borrowed(raw));
    }

    let content_w = max_x - min_x + 1;
    let content_h = max_y - min_y + 1;
    let content_side = content_w.max(content_h);
    let orig_side = w.max(h);
    // Only re-encode when transparent padding wastes a noticeable portion of the canvas.
    if content_side * 100 >= orig_side * 78 {
        return Some(Cow::Borrowed(raw));
    }

    let pad = (content_side / 16).max(2);
    let out_side = content_side + pad * 2;
    let Some(size) = logo_buffer_size(out_side, out_side) else {
        return Some(Cow::Borrowed(raw));
    };
    let mut out = vec![0u8; size];
    let offset_x = (out_side - content_w) / 2;
    let offset_y = (out_side - content_h) / 2;

    for row in 0..content_h {
        let src_start = ((min_y + row) * w + min_x) * 4;
        let dst_start = ((offset_y + row) * out_side + offset_x) * 4;
        out[dst_start..dst_start + content_w * 4]
            .copy_from_slice(&buf[src_start..src_start + content_w * 4]);
    }

    let mut encoded = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut encoded, out_side as u32, out_side as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&out).ok()?;
        writer.finish().ok()?;
    }
    if encoded.len() > MAX_PNG_BYTES as usize {
        Some(Cow::Borrowed(raw))
    } else {
        Some(Cow::Owned(encoded))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AgentKind;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetGuiResources, GR_GDIOBJECTS, GR_USEROBJECTS,
    };

    #[test]
    fn logo_decode_and_square_crop_have_independent_pixel_limits() {
        fn encoded(w: u32, h: u32, opaque: usize) -> Vec<u8> {
            let mut raw = vec![0u8; w as usize * h as usize * 4];
            for px in raw.as_chunks_mut::<4>().0.iter_mut().take(opaque) {
                px[3] = 255;
            }
            let mut result = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut result, w, h);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                encoder
                    .write_header()
                    .unwrap()
                    .write_image_data(&raw)
                    .unwrap();
            }
            result
        }
        assert!(logo_buffer_size(usize::MAX, 2).is_none());
        let oversized = encoded(1025, 1024, 0);
        assert!(oversized.len() <= MAX_PNG_BYTES as usize);
        assert!(trim_transparent_png(&oversized).is_none());
        let narrow = encoded(4000, 1, 2000);
        assert!(matches!(
            trim_transparent_png(&narrow),
            Some(std::borrow::Cow::Borrowed(_))
        ));
        let normal = encoded(32, 32, 4);
        let trimmed = trim_transparent_png(&normal).unwrap();
        let (w, h) = png::Decoder::new(trimmed.as_ref())
            .read_info()
            .unwrap()
            .info()
            .size();
        assert_eq!((w, h), (8, 8));
    }

    fn exe_path() -> PathBuf {
        PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("explorer.exe")
    }

    fn agent(id: &str, launch_mode: LaunchMode, path: &str) -> AgentEntry {
        AgentEntry {
            id: id.into(),
            kind: AgentKind::Desktop,
            name: id.into(),
            launch_mode,
            executable_path: path.into(),
            signature_id: None,
            args: String::new(),
            working_dir: None,
            process_names: vec![],
            description: String::new(),
            tags: vec![],
            pinned: false,
            is_auto_detected: false,
        }
    }

    fn png_bytes(url: &str) -> Vec<u8> {
        STANDARD
            .decode(url.strip_prefix(PNG_PREFIX).unwrap())
            .unwrap()
    }

    fn decode_rgba(url: &str) -> (u32, u32, Vec<u8>) {
        let bytes = png_bytes(url);
        let mut reader = png::Decoder::new(bytes.as_slice()).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut pixels).unwrap();
        assert_eq!(
            (info.color_type, info.bit_depth),
            (png::ColorType::Rgba, png::BitDepth::Eight)
        );
        pixels.truncate(info.buffer_size());
        (info.width, info.height, pixels)
    }

    #[test]
    fn cli_and_command_agents_are_skipped() {
        let exe = exe_path();
        let path = exe.to_str().unwrap();
        let cache = IconCache::default();
        let agents = [
            agent("cli", LaunchMode::CliTerminal, path),
            agent("cmd", LaunchMode::Command, path),
            agent("blank", LaunchMode::Executable, "  "),
        ];
        assert!(collect_agent_icons(&agents, &cache).is_empty());
        assert!(cache.entries.lock().unwrap().is_empty());
        // Even a cache hit for a desktop entry must never leak into its CLI counterpart.
        cache
            .entries
            .lock()
            .unwrap()
            .insert(path.to_lowercase(), Some("cached".into()));
        assert!(collect_agent_icons(&agents, &cache).is_empty());
    }

    #[test]
    fn parse_appx_family_name() {
        assert_eq!(
            appx_identity(r"shell:AppsFolder\OpenAI.Codex_2p2nqsd0c76g0!App"),
            Some(("OpenAI.Codex_2p2nqsd0c76g0", "App"))
        );
        for bad in [
            "",
            r"C:\Codex.exe",
            r"shell:AppsFolder\Foo_Bar",
            r"shell:AppsFolder\!App",
            r"shell:AppsFolder\Foo_Bar!",
            r"shell:AppsFolder\Foo_Bar!App!Second",
            r"shell:AppsFolder\Foo';echo x_Bar!App",
            r"shell:AppsFolder\Foo_Bar!App$(whoami)",
            r"shell:AppsFolder\..\Foo_Bar!App",
            r"shell:AppsFolder\_Bar!App",
            r"shell:AppsFolder\Foo_!App",
        ] {
            assert!(appx_identity(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn bgra_to_rgba_and_png_encoding() {
        let bgra = vec![1, 2, 3, 0, 4, 5, 6, 128, 7, 8, 9, 255, 10, 11, 12, 0];
        let url = bgra_png(2, 2, bgra.clone(), || {
            panic!("native alpha does not use a mask")
        })
        .unwrap();
        assert_eq!(
            decode_rgba(&url),
            (
                2,
                2,
                vec![3, 2, 1, 0, 6, 5, 4, 128, 9, 8, 7, 255, 12, 11, 10, 0]
            )
        );
        let mut old = bgra;
        old.iter_mut().skip(3).step_by(4).for_each(|a| *a = 0);
        let mask = vec![0, 0, 0, 7, 255, 255, 255, 0, 255, 255, 255, 255, 0, 0, 0, 0];
        assert!(bgra_png(2, 2, old.clone(), || None).is_none());
        let url = bgra_png(2, 2, old, || Some(mask)).unwrap();
        assert_eq!(
            decode_rgba(&url),
            (
                2,
                2,
                vec![3, 2, 1, 255, 6, 5, 4, 0, 9, 8, 7, 0, 12, 11, 10, 255]
            )
        );
    }

    #[test]
    fn extract_icon_from_system_exe() {
        const CHILD: &str = "AGENT_LAUNCHER_ICON_HANDLE_TEST_CHILD";
        const COMPLETED: &str = "icon handle checks completed";
        // GetGuiResources counts every test thread in the process, including window tests.
        if std::env::var_os(CHILD).as_deref() != Some(OsStr::new("1")) {
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "icons::tests::extract_icon_from_system_exe",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .output()
                .expect("run isolated icon handle test");
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains(COMPLETED),
                "isolated icon handle test: {}\n{stdout}\n{}",
                output.status,
                String::from_utf8_lossy(&output.stderr),
            );
            return;
        }
        let exe = exe_path();
        let (w, h, rgba) =
            decode_rgba(&extract_exe_icon(&exe).expect("Explorer has an embedded icon"));
        assert!(w > 0 && h > 0 && rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
        let handles = |kind| unsafe { GetGuiResources(GetCurrentProcess(), kind) };
        let baseline = (handles(GR_GDIOBJECTS), handles(GR_USEROBJECTS));
        for _ in 0..24 {
            assert!(extract_exe_icon(&exe).is_some());
        }
        assert!(handles(GR_GDIOBJECTS) <= baseline.0 + 5);
        assert!(handles(GR_USEROBJECTS) <= baseline.1 + 5);
        println!("{COMPLETED}");
    }

    #[test]
    fn collection_caches_by_path_and_retries_missing_files() {
        let temp = tempfile::tempdir().unwrap();
        let missing = temp.path().join("App.exe");
        let no_icon = temp.path().join("NoIcon.exe");
        // A real PE with no resource directory forces both extractors down their no-icon path.
        let mut pe = fs::read(exe_path()).unwrap();
        let optional = u32::from_le_bytes(pe[0x3c..0x40].try_into().unwrap()) as usize + 24;
        let directories = match u16::from_le_bytes(pe[optional..optional + 2].try_into().unwrap()) {
            0x10b => 96,
            0x20b => 112,
            _ => panic!("unexpected PE header"),
        };
        let resource_dir = optional + directories + 2 * 8;
        pe[resource_dir..resource_dir + 8].fill(0);
        fs::write(&no_icon, pe).unwrap();

        let agents = [
            agent("new", LaunchMode::Executable, missing.to_str().unwrap()),
            agent(
                "alias",
                LaunchMode::Executable,
                &missing.to_str().unwrap().to_uppercase(),
            ),
            agent("no-icon", LaunchMode::Executable, no_icon.to_str().unwrap()),
            agent("cli", LaunchMode::CliTerminal, missing.to_str().unwrap()),
        ];
        let cache = IconCache::default();
        assert!(collect_agent_icons(&agents, &cache).is_empty());
        assert_eq!(cache.entries.lock().unwrap().len(), 1);
        assert_eq!(
            cache
                .entries
                .lock()
                .unwrap()
                .get(&no_icon.to_str().unwrap().to_lowercase()),
            Some(&None)
        );
        fs::copy(exe_path(), &missing).unwrap();
        let result = collect_agent_icons(&agents, &cache.clone());
        assert_eq!(result.len(), 2);
        assert_eq!(result["new"], result["alias"]);
        assert!(result["new"].starts_with(PNG_PREFIX));
        assert_eq!(cache.entries.lock().unwrap().len(), 2);
    }

    #[test]
    fn appx_logo_variants_stay_in_the_package_and_skip_bad_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let assets = root.join("Assets");
        fs::create_dir(&assets).unwrap();
        let logo = r"Assets\Logo.png";
        let make = |color| bgra_png(1, 1, vec![color, 0, 0, 255], || None).unwrap();
        let mut variants = Vec::new();
        for (name, value) in [
            ("Logo.png", 1),
            ("Logo.scale-100.png", 2),
            ("Logo.scale-150.png", 3),
            ("Logo.targetsize-48_altform-unplated.png", 4),
            ("Logo.scale-200.png", 5),
        ] {
            let path = assets.join(name);
            let url = make(value);
            fs::write(&path, png_bytes(&url)).unwrap();
            variants.push((path, url));
        }
        fs::write(assets.join("Logo2.scale-200.png"), png_bytes(&make(7))).unwrap();
        for (path, url) in variants.iter().rev() {
            assert_eq!(resolve_logo(&root, logo).as_ref(), Some(url));
            fs::write(path, b"not a png").unwrap();
        }
        let preferred = assets.join("Logo.scale-200.png");
        fs::write(&preferred, b"\x89PNG\r\n\x1a\n").unwrap();
        assert!(resolve_logo(&root, logo).is_none());
        let mut oversized = png_bytes(&make(8));
        oversized.resize(MAX_PNG_BYTES as usize + 1, 0);
        fs::write(&preferred, oversized).unwrap();
        assert!(resolve_logo(&root, logo).is_none());
        fs::write(&preferred, png_bytes(&make(9))).unwrap();
        assert!(resolve_logo(&root, r"Assets\..\Assets\Logo.png").is_none());
        assert!(resolve_logo(&root, assets.join("Logo.png").to_str().unwrap()).is_none());
    }

    #[test]
    #[ignore = "requires a known installed Store app; set AGENT_ICON_TEST_AUMID"]
    fn extract_icon_from_installed_appx() {
        let path = std::env::var("AGENT_ICON_TEST_AUMID").unwrap();
        let icons = collect_agent_icons(
            &[agent("store", LaunchMode::Appx, &path)],
            &IconCache::default(),
        );
        let bytes = png_bytes(&icons["store"]);
        assert!(bytes.len() <= MAX_PNG_BYTES as usize);
        let mut image = png::Decoder::new(bytes.as_slice()).read_info().unwrap();
        assert!(image
            .next_frame(&mut vec![0; image.output_buffer_size()])
            .is_ok());
    }
}
