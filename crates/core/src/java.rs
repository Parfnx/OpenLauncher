use anyhow::{Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use walkdir::WalkDir;

use crate::downloader::{download_file_verified, extract_zip_safe};
use crate::{ProgressEvent, ProgressSink};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaRuntime {
    pub path: PathBuf,       // path to javaw.exe (or java.exe fallback)
    pub console_exe: PathBuf, // path to java.exe for live log capture
    pub version_str: String,
    pub major: u32,
    pub vendor: String,
    pub arch: String,
    pub is_64bit: bool,
    pub is_jdk: bool,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaCompatBucket {
    pub java_major: u32,
    pub mc_range_label: String,
    pub installed: bool,
    pub matched_runtime: Option<String>,
    pub sample_versions: Vec<String>,
    pub total_versions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaScanReport {
    pub runtimes: Vec<JavaRuntime>,
    pub installed_majors: Vec<u32>,
    pub buckets: Vec<JavaCompatBucket>,
    pub launchable_releases: Vec<String>,
}

/// Official Mojang minimum Java major requirements by release version.
pub fn required_java_major_for_mc(mc_version: &str) -> u32 {
    let parts = parse_mc_semver(mc_version);
    match parts {
        Some((1, minor, patch)) => {
            if minor >= 21 || (minor == 20 && patch >= 5) {
                21
            } else if minor >= 18 {
                17
            } else if minor == 17 {
                16
            } else {
                8
            }
        }
        Some((major, _, _)) if major >= 26 => 25,
        Some((major, _, _)) if major >= 2 => 21,
        _ => 25,
    }
}

/// Check if an installed Java major can reliably launch a given Minecraft version.
pub fn is_java_compatible(installed_major: u32, required_major: u32, mc_version: &str) -> bool {
    if required_major == 8 {
        // Legacy Minecraft (1.0 - 1.16.5) and especially Forge 1.7.10/1.12.2 require Java 8.
        return installed_major == 8;
    }
    if required_major == 16 {
        // 1.17.x runs on 16 or 17.
        return installed_major == 16 || installed_major == 17;
    }
    if required_major == 17 {
        // 1.18 - 1.20.4 runs best on 17 (occasionally 21 on vanilla, safer to match >=17 && <=21).
        if matches!(parse_mc_semver(mc_version), Some((1, m, _)) if m <= 20) {
            return installed_major == 17 || installed_major == 21;
        }
        return installed_major >= 17;
    }
    installed_major >= required_major
}

pub fn parse_mc_semver(ver: &str) -> Option<(u32, u32, u32)> {
    let clean = ver.trim().split('-').next()?;
    let mut it = clean.split('.');
    let major = it.next()?.parse::<u32>().ok()?;
    let minor = it.next()?.parse::<u32>().ok()?;
    let patch = it.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    Some((major, minor, patch))
}

pub fn parse_java_major(version_str: &str) -> Option<u32> {
    let trimmed = version_str.trim().trim_matches('"');
    if let Some(rest) = trimmed.strip_prefix("1.") {
        return rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok();
    }
    trimmed
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

pub fn find_best_runtime(
    runtimes: &[JavaRuntime],
    required_major: u32,
    mc_version: &str,
) -> Option<JavaRuntime> {
    // 1. Exact major match (prefer 64-bit)
    if let Some(rt) = runtimes
        .iter()
        .filter(|r| r.major == required_major)
        .max_by_key(|r| (r.is_64bit, r.is_jdk))
    {
        return Some(rt.clone());
    }
    // 2. Compatible fallback (prefer closest major, 64-bit)
    runtimes
        .iter()
        .filter(|r| is_java_compatible(r.major, required_major, mc_version))
        .min_by_key(|r| (r.major.abs_diff(required_major), !r.is_64bit))
        .cloned()
}

pub fn build_scan_report(
    runtimes: Vec<JavaRuntime>,
    release_versions: &[String],
) -> JavaScanReport {
    let installed_majors: Vec<u32> = runtimes
        .iter()
        .map(|r| r.major)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let bucket_defs: &[(u32, &str)] = &[
        (8, "1.0 – 1.16.5 (и старый Forge)"),
        (16, "1.17 – 1.17.1"),
        (17, "1.18 – 1.20.4"),
        (21, "1.20.5 – 1.21.x"),
        (25, "26.x+"),
    ];

    let mut grouped: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    let mut launchable_releases = Vec::new();
    for ver in release_versions {
        let req = required_java_major_for_mc(ver);
        grouped.entry(req).or_default().push(ver.clone());
        if find_best_runtime(&runtimes, req, ver).is_some() {
            launchable_releases.push(ver.clone());
        }
    }

    let buckets = bucket_defs
        .iter()
        .map(|(major, label)| {
            let list = grouped.get(major).cloned().unwrap_or_default();
            let sample_req = list.first().map(String::as_str).unwrap_or("1.21");
            let matched = find_best_runtime(&runtimes, *major, sample_req);
            JavaCompatBucket {
                java_major: *major,
                mc_range_label: (*label).to_string(),
                installed: matched.is_some(),
                matched_runtime: matched.map(|r| format!("Java {} ({})", r.major, r.vendor)),
                sample_versions: list.iter().take(10).cloned().collect(),
                total_versions: list.len(),
            }
        })
        .collect();

    JavaScanReport {
        runtimes,
        installed_majors,
        buckets,
        launchable_releases,
    }
}

pub fn discover_java_runtimes(
    shared_runtimes_dir: &Path,
    custom_paths: &[PathBuf],
) -> Vec<JavaRuntime> {
    let mut candidates: Vec<(PathBuf, String)> = Vec::new();

    // 1. Launcher-managed runtimes
    if shared_runtimes_dir.exists() {
        scan_dir_shallow_for_java(shared_runtimes_dir, 4, "OpenLauncher", &mut candidates);
    }

    // 2. User-provided custom paths
    for p in custom_paths {
        if p.is_file() {
            candidates.push((p.clone(), "Ручной путь".to_string()));
        } else if p.is_dir() {
            scan_dir_shallow_for_java(p, 4, "Ручная папка", &mut candidates);
        }
    }

    // 3. JAVA_HOME & PATH
    if let Ok(jh) = std::env::var("JAVA_HOME") {
        let p = PathBuf::from(jh).join("bin").join("javaw.exe");
        candidates.push((p, "JAVA_HOME".to_string()));
    }
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let javaw = dir.join("javaw.exe");
            let java = dir.join("java.exe");
            if javaw.is_file() {
                candidates.push((javaw, "PATH".to_string()));
            } else if java.is_file() {
                candidates.push((java, "PATH".to_string()));
            }
        }
    }

    // 4. Windows Registry vendor keys
    #[cfg(windows)]
    scan_windows_registry(&mut candidates);

    // 5. Common Windows JDK/JRE directories
    let env_dirs: Vec<(Option<String>, &[&str], &str)> = vec![
        (
            std::env::var("ProgramFiles").ok(),
            &[
                "Java",
                "Eclipse Adoptium",
                "Zulu",
                "BellSoft",
                "Microsoft",
                "Amazon Corretto",
                "Semeru",
                "SapMachine",
                "AdoptOpenJDK",
                "RedHat",
            ],
            "Program Files",
        ),
        (
            std::env::var("ProgramFiles(x86)").ok(),
            &["Java", "Eclipse Adoptium", "Zulu", "BellSoft"],
            "Program Files (x86)",
        ),
        (
            std::env::var("LOCALAPPDATA").ok(),
            &["Programs\\Eclipse Adoptium", "Programs\\Java", "Packages"],
            "LocalAppData",
        ),
        (
            std::env::var("APPDATA").ok(),
            &[
                ".minecraft\\runtime",
                "PrismLauncher\\java",
                "ATLauncher\\runtimes",
                "ModrinthApp\\meta\\java_versions",
            ],
            "Minecraft Runtime",
        ),
        (
            std::env::var("USERPROFILE").ok(),
            &["scoop\\apps", ".jdks", ".sdkman\\candidates\\java"],
            "User Profile",
        ),
    ];

    for (base_opt, subs, label) in env_dirs {
        let Some(base) = base_opt else { continue };
        let base_path = PathBuf::from(base);
        for sub in subs {
            let target = base_path.join(sub);
            if target.exists() {
                let depth = if sub.contains("runtime") || sub.contains("scoop") || sub.contains("Packages") {
                    5
                } else {
                    4
                };
                scan_dir_shallow_for_java(&target, depth, label, &mut candidates);
            }
        }
    }

    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut results = Vec::new();
    for (cand, source) in candidates {
        let Some(exe) = normalize_java_exe(&cand) else {
            continue;
        };
        let canon = std::fs::canonicalize(&exe).unwrap_or_else(|_| exe.clone());
        if !seen.insert(canon) {
            continue;
        }
        if let Some(rt) = probe_java_runtime(&exe, &source) {
            results.push(rt);
        }
    }

    results.sort_by(|a, b| {
        b.major
            .cmp(&a.major)
            .then_with(|| b.is_64bit.cmp(&a.is_64bit))
            .then_with(|| a.vendor.cmp(&b.vendor))
    });
    results
}

pub fn scan_folder_recursive(root: &Path, max_depth: usize) -> Vec<JavaRuntime> {
    let mut candidates = Vec::new();
    scan_dir_shallow_for_java(root, max_depth, "Глубокий скан", &mut candidates);
    let mut seen = HashSet::new();
    let mut results = Vec::new();
    for (cand, src) in candidates {
        let Some(exe) = normalize_java_exe(&cand) else {
            continue;
        };
        let canon = std::fs::canonicalize(&exe).unwrap_or_else(|_| exe.clone());
        if !seen.insert(canon) {
            continue;
        }
        if let Some(rt) = probe_java_runtime(&exe, &src) {
            results.push(rt);
        }
    }
    results.sort_by(|a, b| b.major.cmp(&a.major));
    results
}

fn scan_dir_shallow_for_java(
    dir: &Path,
    max_depth: usize,
    source: &str,
    out: &mut Vec<(PathBuf, String)>,
) {
    for entry in WalkDir::new(dir)
        .max_depth(max_depth)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if name.eq_ignore_ascii_case("javaw.exe") || name.eq_ignore_ascii_case("java.exe") {
            let path = entry.path();
            if path
                .parent()
                .and_then(|p| p.file_name())
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("bin"))
            {
                out.push((path.to_path_buf(), source.to_string()));
            }
        }
    }
}

#[cfg(windows)]
fn scan_windows_registry(out: &mut Vec<(PathBuf, String)>) {
    use winreg::enums::*;
    use winreg::RegKey;

    let keys = [
        r"SOFTWARE\JavaSoft\Java Runtime Environment",
        r"SOFTWARE\JavaSoft\Java Development Kit",
        r"SOFTWARE\JavaSoft\JDK",
        r"SOFTWARE\JavaSoft\JRE",
        r"SOFTWARE\Eclipse Adoptium\JDK",
        r"SOFTWARE\Eclipse Adoptium\JRE",
        r"SOFTWARE\Eclipse Foundation\JDK",
        r"SOFTWARE\Azul Systems\Zulu",
        r"SOFTWARE\BellSoft\Liberica",
        r"SOFTWARE\Microsoft\JDK",
        r"SOFTWARE\Amazon\Corretto",
    ];

    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    for key_path in keys {
        for flag in [KEY_READ | KEY_WOW64_64KEY, KEY_READ | KEY_WOW64_32KEY] {
            let Ok(root) = hklm.open_subkey_with_flags(key_path, flag) else {
                continue;
            };
            for sub_name in root.enum_keys().filter_map(Result::ok) {
                let Ok(sub) = root.open_subkey_with_flags(&sub_name, flag) else {
                    continue;
                };
                for value_name in ["JavaHome", "InstallationPath", "Path"] {
                    if let Ok(val) = sub.get_value::<String, _>(value_name) {
                        let p = PathBuf::from(val.trim()).join("bin").join("javaw.exe");
                        out.push((p, "Реестр Windows".to_string()));
                    }
                }
                if let Ok(msi) = sub.open_subkey_with_flags("hotspot\\MSI", flag) {
                    if let Ok(val) = msi.get_value::<String, _>("Path") {
                        let p = PathBuf::from(val.trim()).join("bin").join("javaw.exe");
                        out.push((p, "Реестр Windows".to_string()));
                    }
                }
            }
        }
    }
}

fn normalize_java_exe(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
        if name == "javaw.exe" {
            return Some(path.to_path_buf());
        }
        if name == "java.exe" {
            let sibling = path.with_file_name("javaw.exe");
            return Some(if sibling.is_file() {
                sibling
            } else {
                path.to_path_buf()
            });
        }
        return None;
    }
    if path.is_dir() {
        for rel in ["bin\\javaw.exe", "bin\\java.exe", "javaw.exe", "java.exe"] {
            let cand = path.join(rel);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

pub fn probe_java_runtime(javaw_or_java: &Path, source: &str) -> Option<JavaRuntime> {
    let exe = normalize_java_exe(javaw_or_java)?;
    let console_exe = {
        let sibling = exe.with_file_name("java.exe");
        if sibling.is_file() {
            sibling
        } else {
            exe.clone()
        }
    };
    let home = exe.parent()?.parent()?;
    let is_jdk = home.join("bin").join("javac.exe").is_file();

    // Fast path: parse <JAVA_HOME>/release
    let release_file = home.join("release");
    if let Ok(text) = std::fs::read_to_string(&release_file) {
        let mut version = None;
        let mut vendor = None;
        let mut arch = None;
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=') {
                let val = v.trim().trim_matches('"').to_string();
                match k.trim() {
                    "JAVA_VERSION" => version = Some(val),
                    "IMPLEMENTOR" => vendor = Some(val),
                    "OS_ARCH" => arch = Some(val),
                    _ => {}
                }
            }
        }
        if let Some(ver) = version {
            if let Some(major) = parse_java_major(&ver) {
                let arch_str = arch.unwrap_or_else(|| "x86_64".to_string());
                let is_64 = arch_str.contains("64");
                return Some(JavaRuntime {
                    path: exe,
                    console_exe,
                    version_str: ver,
                    major,
                    vendor: vendor.unwrap_or_else(|| "Unknown".to_string()),
                    arch: arch_str,
                    is_64bit: is_64,
                    is_jdk,
                    source: source.to_string(),
                });
            }
        }
    }

    // Fallback: invoke java -XshowSettings:properties -version
    let mut cmd = Command::new(&console_exe);
    cmd.arg("-XshowSettings:properties").arg("-version");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = cmd.output().ok()?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let combined = format!("{stderr}\n{stdout}");

    let mut version = None;
    let mut vendor = None;
    let mut arch = None;
    let mut bits = None;
    for line in combined.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("java.version =") {
            version = Some(v.trim().to_string());
        } else if let Some(v) = t.strip_prefix("java.vendor =") {
            vendor = Some(v.trim().to_string());
        } else if let Some(v) = t.strip_prefix("os.arch =") {
            arch = Some(v.trim().to_string());
        } else if let Some(v) = t.strip_prefix("sun.arch.data.model =") {
            bits = Some(v.trim().to_string());
        }
    }
    let ver = version?;
    let major = parse_java_major(&ver)?;
    let arch_str = arch.unwrap_or_else(|| "amd64".to_string());
    let is_64 = bits
        .as_deref()
        .map(|b| b == "64")
        .unwrap_or_else(|| arch_str.contains("64"));

    Some(JavaRuntime {
        path: exe,
        console_exe,
        version_str: ver,
        major,
        vendor: vendor.unwrap_or_else(|| "Unknown".to_string()),
        arch: arch_str,
        is_64bit: is_64,
        is_jdk,
        source: source.to_string(),
    })
}

/// Download & extract Eclipse Adoptium Temurin JRE for Windows x64 into `shared_runtimes_dir`.
pub async fn download_temurin_jre(
    client: &Client,
    major: u32,
    shared_runtimes_dir: &Path,
    progress: ProgressSink,
) -> Result<JavaRuntime> {
    let url = format!(
        "https://api.adoptium.net/v3/binary/latest/{major}/ga/windows/x64/jre/hotspot/normal/eclipse"
    );
    let target_root = shared_runtimes_dir.join(format!("temurin-{major}"));
    let zip_path = shared_runtimes_dir.join(format!("temurin-{major}.zip"));

    progress(ProgressEvent {
        task: "java_download".to_string(),
        message: format!("Скачивание Eclipse Temurin Java {major}..."),
        done: 1,
        total: 3,
    });

    download_file_verified(client, &url, &zip_path, None, None)
        .await
        .with_context(|| format!("Не удалось скачать Temurin Java {major}"))?;

    progress(ProgressEvent {
        task: "java_download".to_string(),
        message: format!("Распаковка Java {major}..."),
        done: 2,
        total: 3,
    });

    if target_root.exists() {
        let _ = std::fs::remove_dir_all(&target_root);
    }
    std::fs::create_dir_all(&target_root)?;

    let zip_clone = zip_path.clone();
    let root_clone = target_root.clone();
    tokio::task::spawn_blocking(move || extract_zip_safe(&zip_clone, &root_clone, None)).await??;
    let _ = std::fs::remove_file(&zip_path);

    let mut found = Vec::new();
    scan_dir_shallow_for_java(&target_root, 4, "OpenLauncher (Temurin)", &mut found);
    let rt = found
        .into_iter()
        .find_map(|(p, src)| probe_java_runtime(&p, &src))
        .with_context(|| format!("Java {major} распакована, но javaw.exe не найден"))?;

    progress(ProgressEvent {
        task: "java_download".to_string(),
        message: format!("Java {} готова", rt.version_str),
        done: 3,
        total: 3,
    });

    Ok(rt)
}
