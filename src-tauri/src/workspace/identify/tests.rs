use super::*;

fn row(name: &str, path: &str, args: &str) -> RawSoftwareItem {
    RawSoftwareItem {
        link: None,
        name: name.into(),
        path: path.into(),
        args: args.into(),
        publisher: None,
        version: None,
        source: "开始菜单".into(),
    }
}
#[test]
fn keep_product_modes_and_discard_uninstallers() {
    let rows = vec![
        row(
            "夸克",
            r"D:\Quark\quark.exe",
            "--launch-from=startmenu --brand-quark",
        ),
        row("quark.exe", r"D:\Quark\quark.exe", ""),
        row("夸克网盘", r"D:\Quark\quark.exe", "--to-clouddrive"),
        row("夸克", r"D:\Quark\unins000.exe", ""),
        row("卸载千牛", r"D:\Ali\Ali.exe", ""),
        row("Other", r"D:\PDD\PddUninstall.exe", ""),
        row("Other", r"D:\Apps\Helper.exe", "--uninstall"),
        row("et.exe", r"D:\WPS Office\12.1.0\office6\wps.exe", ""),
        row(
            "WPS Office",
            r"D:\WPS Office\ksolaunch.exe",
            "/prometheus /fromksolaunch /from=startmenu",
        ),
        row("msedge.exe", r"C:\Edge\msedge.exe", ""),
        row("Microsoft Edge", r"C:\Edge\150.1.2\msedge.exe", ""),
    ];
    let c = merge(&[], rows, vec![]).unwrap();
    assert_eq!((c.filtered, c.merged, c.items.len()), (4, 3, 4));
    assert!(c.items.iter().all(|i| !i.name.ends_with(".exe")));
    assert!(c.items.iter().any(|i| i.name == "夸克网盘"));
}
#[test]
fn versions_are_numeric_and_distinct_installs_survive() {
    let c = merge(
        &[],
        vec![
            row("千牛工作台", r"D:\Ali\9.97.97N\AliWorkbench.exe", ""),
            row("千牛工作台", r"D:\Ali\9.100.00N\AliWorkbench.exe", ""),
            row("千牛工作台", r"E:\Ali\9.97.97N\AliWorkbench.exe", ""),
        ],
        vec![],
    )
    .unwrap();
    assert_eq!(c.items.len(), 2);
    assert!(c
        .items
        .iter()
        .any(|i| i.path.contains("9.100.00N") && i.old_versions.len() == 1));
}

#[test]
#[ignore = "只读核对两次本机实时扫描，要求扫描期间软件目录不变"]
fn local_discovery_is_stable() {
    let scan = || {
        let (rows, warnings) = run_software_discovery().unwrap();
        let catalog = merge(&[], rows, warnings).unwrap();
        assert!(!catalog.items.is_empty());
        serde_json::to_value(catalog.items).unwrap()
    };
    assert!(scan() == scan(), "两次软件扫描结果不一致");
}
