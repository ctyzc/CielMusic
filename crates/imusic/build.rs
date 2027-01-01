fn git(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (out.status.success() && !text.is_empty()).then_some(text)
}

/// `branch (commit)` for Settings and bug reports. A build without git just says less.
fn build_id() {
    println!("cargo:rerun-if-env-changed=IMUSIC_COMMIT");
    println!("cargo:rerun-if-env-changed=GITHUB_REF_TYPE");
    // An unpacked source archive can lie inside someone else's repository.
    let ours = git(&["rev-parse", "--show-prefix"]).as_deref() == Some("crates/imusic/");
    let git = |args: &[&str]| ours.then(|| git(args)).flatten();
    // HEAD moves with a checkout, its log with every commit. In a worktree git knows where they are.
    for file in ["HEAD", "logs/HEAD"] {
        if let Some(path) = git(&["rev-parse", "--git-path", file]).filter(|p| std::path::Path::new(p).exists()) {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    // A build without a repository can pass the commit.
    let commit = std::env::var("IMUSIC_COMMIT").ok().filter(|c| !c.is_empty()).or_else(|| git(&["rev-parse", "HEAD"]));
    let commit = commit.map(|c| format!("({})", c.chars().take(7).collect::<String>()));
    // CI checks a release tag out without a branch. The tag would only repeat the version.
    let release = ours && std::env::var("GITHUB_REF_TYPE").as_deref() == Ok("tag");
    let branch = git(&["symbolic-ref", "--short", "-q", "HEAD"]).or_else(|| release.then(|| "release".into()));
    let id: Vec<String> = branch.into_iter().chain(commit).collect();
    println!("cargo:rustc-env=IMUSIC_BUILD={}", id.join(" "));
}

/// In GitHub Actions the digits of the build number: build 38 is `0.3.8`, build 40 `0.4.0` and build
/// 100 `1.0.0`, so a later build is always a newer version. The version of Cargo.toml anywhere else.
fn version() -> String {
    println!("cargo:rerun-if-env-changed=IMUSIC_BUILD_NUMBER");
    let package = std::env::var("CARGO_PKG_VERSION").expect("package version");
    let number = std::env::var("IMUSIC_BUILD_NUMBER").ok().filter(|n| n.parse::<u16>().is_ok());
    let version = match number.as_ref().and_then(|n| n.parse::<u16>().ok()) {
        Some(n) => format!("{}.{}.{}", n / 100, n / 10 % 10, n % 10),
        None => package,
    };
    println!("cargo:rustc-env=IMUSIC_VERSION={version}");
    println!("cargo:rustc-env=IMUSIC_NUMBER={}", number.unwrap_or_default());
    version
}

fn main() {
    build_id();
    let version = version();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir");
    let icon = std::path::Path::new(&manifest)
        .join("../../assets/cielmusic.ico")
        .canonicalize()
        .expect("assets/cielmusic.ico");
    println!("cargo:rerun-if-changed={}", icon.display());

    let mut res = winresource::WindowsResource::new();
    res.set_language(0x0409);
    let packed = version.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).chain([0]).take(4).fold(0, |all, p| all << 16 | p);
    for (name, info) in [("FileVersion", winresource::VersionInfo::FILEVERSION), ("ProductVersion", winresource::VersionInfo::PRODUCTVERSION)] {
        res.set(name, &version);
        res.set_version_info(info, packed);
    }
    res.set_icon(icon.to_str().expect("icon path"));
    res.set("ProductName", "CielMusic");
    res.set("FileDescription", "CielMusic");
    res.set("OriginalFilename", "CielMusic.exe");
    res.set("InternalName", "CielMusic");
    res.set("CompanyName", "CielMusic");
    res.set("LegalCopyright", "Copyright (c) 2026 CielMusic");
    res.set("Comments", "CielMusic - unofficial client for Yandex Music");
    res.compile().expect("compile Windows resources");
}
