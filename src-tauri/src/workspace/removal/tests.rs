use super::*;

#[test]
fn external_data_including_exact_names_requires_review_and_revalidation() {
    let temp = tempfile::tempdir().unwrap();
    let install = temp.path().join("Sample.old");
    let data = temp.path().join("Sample");
    let cache = temp.path().join("Sample-cache");
    for dir in [&data, &cache, &install] {
        fs::create_dir(dir).unwrap();
        fs::write(dir.join("prefs"), "saved").unwrap();
    }
    let candidates = data_candidates("sample", &display(&install), [temp.path().to_owned()]);
    assert_eq!(candidates.len(), 2);
    let exact = candidates.iter().find(|c| c.exact).unwrap();
    assert_eq!(exact.path, display(&data));
    assert_eq!((exact.info.files, exact.info.bytes), (1, 5));
    assert!(unchanged(exact));
    fs::write(data.join("new document"), "personal").unwrap();
    assert!(!unchanged(exact));
    assert!(candidates.iter().any(|c| c.path == display(&cache)));
}

#[test]
#[ignore = "只读检查本机卸载匹配，不调用任何卸载程序"]
fn check_plans_local() {
    let cfg: Value =
        serde_json::from_slice(&fs::read(crate::storage::config_path()).unwrap()).unwrap();
    let agents: Vec<AgentEntry> = serde_json::from_value(cfg["agents"].clone()).unwrap();
    let (raw, w) = run_software_discovery().unwrap();
    let c = merge(&agents, raw, w).unwrap();
    let records = inventory().unwrap();
    for i in c.items.iter().filter(|i| !i.component) {
        let plan = resolve(i, &records, &c.items);
        println!(
            "{} {} exclusive={} registration={}",
            i.name,
            plan.kind,
            plan.exclusive,
            plan.reg.is_some()
        );
    }
}

const INSTALL: &str = r#"
$dir=$inputData.dir
$name=$inputData.name
$exe=Join-Path $dir ($name+'.exe')
$uninstaller=Join-Path $dir 'Uninstall.exe'
$reg='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\'+$name
if (Test-Path -LiteralPath $reg) {throw 'fixture already exists'}
New-Item -Path $reg | Out-Null
$k=[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($reg.Substring(6),$true)
$k.SetValue('DisplayName',$name)
$k.SetValue('Publisher',$name+' Publisher')
$k.SetValue('DisplayVersion','1.0.0')
$k.SetValue('InstallLocation',$dir)
$k.SetValue('DisplayIcon',$exe)
$k.SetValue('UninstallString',('"'+$uninstaller+'" /SILENT'))
$k.Close()
$settings=[Microsoft.Win32.Registry]::CurrentUser.CreateSubKey(('Software\'+$name))
$settings.SetValue('InstallLocation',$dir)
$settings.SetValue('ExePath',$exe)
$settings.Close()
$p=Join-Path ([Environment]::GetFolderPath('Programs')) ($name+'.lnk')
$link=(New-Object -ComObject WScript.Shell).CreateShortcut($p)
$link.TargetPath=$exe
$link.Save()
[PSCustomObject]@{link=$p;reg=$reg;product=$name} | ConvertTo-Json -Compress
"#;
struct Sample {
    meta: Value,
    name: String,
}
impl Drop for Sample {
    fn drop(&mut self) {
        let _: Result<Value, _> = shell(
            r#"
        $path=$inputData.reg
        if ($path -match '^HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\NovaDisposable[0-9a-f]+$' -and (Test-Path -LiteralPath $path)) {
          $file=Join-Path $env:APPDATA ((Split-Path $path -Leaf)+'.reg')
          & "$env:SystemRoot\System32\reg.exe" export (Get-Item -LiteralPath $path).Name $file | Out-Null
          if ($LASTEXITCODE -eq 0) {Remove-Item -LiteralPath $path -Confirm:$false}
        }
        if ($inputData.product -match '^NovaDisposable[0-9a-f]{32}$') {
          $settings='HKCU:\Software\'+$inputData.product
          if(Test-Path -LiteralPath $settings) {
            $file=Join-Path $env:APPDATA ($inputData.product+'-settings.reg')
            & "$env:SystemRoot\System32\reg.exe" export (Get-Item -LiteralPath $settings).Name $file | Out-Null
            if ($LASTEXITCODE -eq 0) {Remove-Item -LiteralPath $settings -Confirm:$false}
          }
        }
        'true'
        "#,
            &self.meta,
        );
        if let Some(p) = self.meta["link"]
            .as_str()
            .filter(|p| p.contains(&self.name))
        {
            if !gone(p) {
                let _ = recycle(p);
            }
        }
    }
}

#[test]
#[ignore = "仅显式运行，使用隔离 APPDATA 和唯一的临时 HKCU 测试登记"]
fn disposable_removal() {
    let profile = PathBuf::from(std::env::var_os("APPDATA").unwrap());
    assert!(profile.ends_with(r"target\qa-removal"));
    let tmp = tempfile::tempdir().unwrap();
    let name = format!("NovaDisposable{}", uuid::Uuid::new_v4().simple());
    let dir = tmp.path().join(&name);
    fs::create_dir(&dir).unwrap();
    let exe = dir.join(format!("{name}.exe"));
    let uninstall = dir.join("Uninstall.exe");
    let fixture = tmp.path().join("fixture.cs");
    fs::write(
        &fixture,
        r#"using System;
using System.IO;
class DisposableApp {
 static int Main(){
  var dir = new DirectoryInfo(AppDomain.CurrentDomain.BaseDirectory);
  var exe = Path.Combine(dir.FullName,dir.Name+".exe");
  if (!dir.Name.StartsWith("NovaDisposable") || !File.Exists(exe)) return 51;
  if (Environment.GetCommandLineArgs().Length!=1) return 52;
  string mode = File.ReadAllText(Path.Combine(dir.FullName,"mode.txt"));
  if (mode=="cancel") return 1602;
  if (mode=="fail") return 42;
  if (mode=="busy") { System.Threading.Thread.Sleep(5000); return 0; }
  File.Move(exe,exe+".retired");
  return 0;
 }
}"#,
    )
    .unwrap();
    let compiler = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join(r"Microsoft.NET\Framework64\v4.0.30319\csc.exe");
    assert!(Command::new(compiler)
        .arg("/nologo")
        .arg("/target:winexe")
        .arg(format!("/out:{}", display(&uninstall)))
        .arg(fixture)
        .status()
        .unwrap()
        .success());
    fs::copy(&uninstall, &exe).unwrap();
    let meta: Value = shell(INSTALL, &json!({"name":name,"dir":dir})).unwrap();
    let sample = Sample {
        meta,
        name: name.clone(),
    };
    let config = profile.join(&name);
    let similar = profile.join(format!("{name}.old"));
    for p in [&config, &similar] {
        fs::create_dir(p).unwrap();
        fs::write(p.join("prefs.txt"), "settings").unwrap();
    }
    let row = RawSoftwareItem {
        name: name.clone(),
        path: display(&exe),
        version: None,
        publisher: None,
        args: String::new(),
        source: "开始菜单".into(),
    };
    let item = merge(&[], vec![row.clone()], vec![])
        .unwrap()
        .items
        .remove(0);
    update(vec![row], None, true).unwrap();
    let plan = resolve(&item, &inventory().unwrap(), &[]);
    assert_eq!(plan.kind, "official", "{plan:?}");
    assert!(plan.exclusive && plan.private_data && plan.official.as_ref().unwrap().args.is_empty());
    let mode = dir.join("mode.txt");
    fs::write(&mode, "busy").unwrap();
    let mut busy = Command::new(&exe).spawn().unwrap();
    let failed = execute(&plan, "clean", None, |_| {}).err().unwrap();
    assert!(failed.contains("运行"), "{failed}");
    assert!(busy.wait().unwrap().success());
    println!("running check passed");
    for action in ["cancel", "fail", "normal", "clean"] {
        fs::write(&mode, action).unwrap();
        let result = execute(
            &plan,
            if action == "normal" {
                "normal"
            } else {
                "clean"
            },
            None,
            |s| println!("{action}: {s}"),
        );
        let link = sample.meta["link"].as_str().unwrap();
        if action == "cancel" || action == "fail" {
            let err = result.err().unwrap();
            println!("{err}");
            assert!(err.contains(if action == "cancel" { "取消" } else { "42" }));
            assert!(exe.is_file() && find(&item.id).is_ok() && config.is_dir() && !gone(link));
        } else {
            let result = result.unwrap();
            println!(
                "{name} cleaned={} warnings={:?} review={}",
                result.cleaned,
                result.warnings,
                result.review.len()
            );
            assert!(!exe.exists() && Path::new(&result.backup).join("snapshot.json").is_file());
            if action == "normal" {
                assert!(dir.is_dir() && config.is_dir() && result.cleaned == 0 && !gone(link));
                fs::rename(dir.join(format!("{name}.exe.retired")), &exe).unwrap();
            } else {
                forget_removed(&item.path).unwrap();
                assert!(find(&item.id).is_err());
                assert!(!dir.exists() && config.exists() && gone(link) && similar.exists());
                assert_eq!(result.review.len(), 3);
                let selected = result
                    .review
                    .iter()
                    .position(|s| s.starts_with(&format!("{} （", display(&config))))
                    .unwrap();
                assert!(result.locked.is_empty());
                assert_eq!(
                    tauri::async_runtime::block_on(review_removal(result.token, vec![selected, 2]))
                        .unwrap(),
                    2
                );
                assert!(!config.exists() && similar.exists());
                assert!(inventory().unwrap().iter().all(|r| r.name != name));
                let export = fs::read_dir(&result.backup)
                    .unwrap()
                    .flatten()
                    .map(|e| e.path())
                    .find(|p| display(p).ends_with("-uninstall.reg"))
                    .unwrap();
                // Only re-import our unique temporary product registration.
                let bytes = fs::read(&export).unwrap();
                let text = String::from_utf16_lossy(
                    &bytes
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| u16::from_le_bytes(*b))
                        .collect::<Vec<_>>(),
                );
                assert!(
                    text.contains(&name)
                        && text.contains("UninstallString")
                        && text.lines().filter(|s| s.starts_with('[')).count() == 1
                );
                assert!(Command::new(system("reg.exe"))
                    .arg("import")
                    .arg(&export)
                    .status()
                    .unwrap()
                    .success());
                assert!(inventory().unwrap().iter().any(|r| r.name == name));
                println!("backup restored");
                let recycled:usize=shell(r#"
                $sid=[Security.Principal.WindowsIdentity]::GetCurrent().User.Value
                $found=0
                foreach($drive in $inputData.drives | Select-Object -Unique) {
                    $bin=Join-Path $drive ('$Recycle.Bin\'+$sid)
                    if (!(Test-Path -LiteralPath $bin)) {continue}
                    foreach($meta in [IO.Directory]::EnumerateFiles($bin,'$I*')){
                        if([IO.File]::GetLastWriteTime($meta) -lt (Get-Date).AddMinutes(-5)){continue}
                        $info=[Text.Encoding]::Unicode.GetString([IO.File]::ReadAllBytes($meta))
                        if($info.Contains($inputData.name)){$found++}
                    }
                }
                $found | ConvertTo-Json"#,&json!({"name":name,"drives":[&display(&dir)[..3],&display(&profile)[..3]]})).unwrap();
                println!("recycle bin count: {recycled}");
                assert!(recycled >= 3);
                recycle(&display(&similar)).unwrap();
                fs::create_dir(&dir).unwrap();
                fs::write(&exe, b"disposable").unwrap();
                let broken = resolve(&item, &inventory().unwrap(), &[]);
                assert_eq!(broken.kind, "broken");
                assert!(execute(&broken, "clean", None, |_| {}).is_err());
                let forced = execute(&broken, "force", None, |s| println!("force: {s}")).unwrap();
                assert_eq!(forced.cleaned, 2, "{:?}", forced.warnings);
                assert!(!dir.exists());
                fs::create_dir(&dir).unwrap();
                fs::write(&exe, b"portable").unwrap();
                let mut portable = item.clone();
                portable.source = "手动添加".into();
                let portable = resolve(&portable, &inventory().unwrap(), &[]);
                assert_eq!(portable.kind, "portable");
                assert!(
                    execute(&portable, "normal", None, |_| {})
                        .unwrap()
                        .list_only
                        && exe.exists()
                );
                let done =
                    execute(&portable, "clean", None, |s| println!("portable: {s}")).unwrap();
                assert_eq!(done.cleaned, 1);
                assert!(!dir.exists());
            }
        }
    }
}
