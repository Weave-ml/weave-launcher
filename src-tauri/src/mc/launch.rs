use super::install::{
    download_to, ensure_assets, ensure_fabric, ensure_java, ensure_neoforge, ensure_vanilla,
    Manifest, Progress,
};
use super::{
    allowed, library_file, native_jar, read_version_json, McPaths, StringOrVec, VersionJson,
};
use crate::store::{Account, Profile};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};

pub struct Prepared {
    pub java: PathBuf,
    pub args: Vec<String>,
    pub game_dir: PathBuf,
    pub log_file: PathBuf,
    pub version_id: String,
}

fn expand(args: &[super::ArgValue]) -> Vec<String> {
    let mut out = Vec::new();
    for arg in args {
        match arg {
            super::ArgValue::Plain(value) => out.push(value.clone()),
            super::ArgValue::Conditional { rules, value } => {
                if allowed(rules) {
                    match value {
                        StringOrVec::One(one) => out.push(one.clone()),
                        StringOrVec::Many(many) => out.extend(many.iter().cloned()),
                    }
                }
            }
        }
    }
    out
}

fn substitute(arg: &str, vars: &[(&str, String)]) -> String {
    let mut result = arg.to_string();
    for (key, value) in vars {
        result = result.replace(&format!("${{{key}}}"), value);
    }
    result
}

fn java_path_separator() -> char {
    if cfg!(windows) {
        ';'
    } else {
        ':'
    }
}

fn is_native_file(name: &str) -> bool {
    matches!(
        Path::new(name)
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .as_deref(),
        Some("so") | Some("dll") | Some("dylib") | Some("jnilib")
    )
}

/// The directories Java will search for native libraries. The version JSON
/// decides: 26.3 points `java.library.path` at `<natives>/java`, 1.21.1 at
/// `<natives>`. Extracting to the wrong one is exactly the `liblwjgl.so` crash
/// that stopped every profile from launching.
fn native_targets(args: &[String], natives_dir: &Path) -> Vec<PathBuf> {
    let separator = java_path_separator();
    let mut targets: Vec<PathBuf> = Vec::new();
    for arg in args {
        let Some(value) = arg.strip_prefix("-Djava.library.path=") else {
            continue;
        };
        for part in value.split(separator) {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let path = PathBuf::from(part);
            if !targets.contains(&path) {
                targets.push(path);
            }
        }
    }
    // Legacy version JSONs get `-Djava.library.path=${natives_directory}` from
    // this function's caller; the fallback also covers unparseable jvm args.
    if targets.is_empty() {
        targets.push(natives_dir.to_path_buf());
    }
    targets
}

/// Extracts the shared libraries from every native jar into the directories
/// Java searches. The files have to be flat: `java.library.path` is not
/// recursive, while LWJGL's modern jars keep the .so under `linux/x64/org/...`.
fn extract_natives(
    libraries: &[super::Library],
    paths: &McPaths,
    targets: &[PathBuf],
) -> Result<usize, String> {
    for target in targets {
        std::fs::create_dir_all(target).map_err(|e| {
            format!(
                "cannot create the natives directory {}: {e}",
                target.display()
            )
        })?;
    }
    let mut written = 0usize;
    for lib in libraries {
        let Some((rel, _url, _sha1)) = native_jar(lib) else {
            continue;
        };
        let jar = paths.libraries().join(&rel);
        if !jar.exists() {
            return Err(format!(
                "native library {} is missing; reinstall this profile",
                jar.display()
            ));
        }
        let exclusions: Vec<String> = lib
            .extract
            .as_ref()
            .map(|e| e.exclude.clone())
            .unwrap_or_default();
        let file = std::fs::File::open(&jar)
            .map_err(|e| format!("cannot open native jar {}: {e}", jar.display()))?;
        let mut archive = zip::ZipArchive::new(file)
            .map_err(|e| format!("invalid native jar {}: {e}", jar.display()))?;
        for index in 0..archive.len() {
            let mut entry = match archive.by_index(index) {
                Ok(entry) => entry,
                Err(_) => continue,
            };
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().to_string();
            if name.starts_with("META-INF")
                || exclusions.iter().any(|ex| name.starts_with(ex.as_str()))
                || !is_native_file(&name)
            {
                continue;
            }
            let Some(file_name) = Path::new(&name).file_name().map(|name| name.to_owned()) else {
                continue;
            };
            let mut bytes = Vec::new();
            if entry.read_to_end(&mut bytes).is_err() {
                continue;
            }
            for target in targets {
                let dest = target.join(&file_name);
                std::fs::write(&dest, &bytes)
                    .map_err(|e| format!("cannot write native {}: {e}", dest.display()))?;
            }
            written += 1;
        }
    }
    Ok(written)
}

/// The Java major a version needs. A missing javaVersion (older releases) uses
/// 21; a parsed `major_version` of 0 means the field did not map, so it must not
/// be used as a requirement either (that started 26.3 on any Java found).
fn required_java(version: &VersionJson) -> u32 {
    version
        .java_version
        .as_ref()
        .map(|java| java.major_version)
        .filter(|major| *major > 0)
        .unwrap_or(21)
}

fn merged_libraries(base: &VersionJson, overlay: Option<&VersionJson>) -> Vec<super::Library> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<super::Library> = Vec::new();
    // Keep the classifier in the key. A version lists `lwjgl`, then
    // `lwjgl:natives-linux`, `lwjgl:natives-windows`…; keying on group:artifact
    // alone dropped every native jar (and with it every .so) before launch.
    // Versions still replace each other per classifier, so an overlay can
    // update the plain jar without leaving the base's natives behind.
    let group_key = |name: &str| -> String {
        let mut parts = name.split(':');
        match (parts.next(), parts.next()) {
            (Some(group), Some(artifact)) => {
                let _version = parts.next();
                let classifier = parts.next().unwrap_or("");
                format!("{group}:{artifact}:{classifier}")
            }
            _ => name.to_string(),
        }
    };
    for lib in overlay
        .map(|o| o.libraries.as_slice())
        .unwrap_or(&[])
        .iter()
        .chain(base.libraries.iter())
    {
        let key = group_key(&lib.name);
        if seen.insert(key) {
            out.push(lib.clone());
        }
    }
    out
}

pub async fn ensure_installed(
    http: &reqwest::Client,
    paths: &McPaths,
    profile: &Profile,
    manifest: &Manifest,
    concurrency: usize,
    java_override: Option<&str>,
    progress: Progress<'_>,
) -> Result<(VersionJson, Option<VersionJson>, String), String> {
    let base = ensure_vanilla(
        http,
        paths,
        manifest,
        &profile.minecraft,
        concurrency,
        progress,
    )
    .await?;

    let mut overlay = None;
    let mut version_id = profile.minecraft.clone();
    match profile.loader.as_str() {
        "fabric" => {
            let (id, loader) = ensure_fabric(
                http,
                paths,
                &profile.minecraft,
                profile.loader_version.as_deref(),
                progress,
            )
            .await?;
            version_id = id.clone();
            overlay = Some(read_version_json(paths, &id)?);
            progress(&format!("Fabric {loader} ready"));
        }
        // Weave currently installs on top of NeoForge; the Fabric runtime is
        // added by the loader's weave-runtime module (M2).
        "neoforge" | "weave" => {
            let required = required_java(&base);
            progress(&format!("Checking Java {required}"));
            let data = paths.root.parent().unwrap_or(&paths.root);
            let java = ensure_java(http, data, required, java_override).await?;
            let (id, version) = ensure_neoforge(
                http,
                paths,
                &profile.minecraft,
                profile.loader_version.as_deref(),
                &java,
                progress,
            )
            .await?;
            version_id = id.clone();
            overlay = Some(read_version_json(paths, &id)?);
            progress(&format!("NeoForge {version} ready"));
        }
        _ => {}
    }

    Ok((base, overlay, version_id))
}

/// NeoForge excludes its own game jar from module discovery with
/// `-DignoreList=...,${version_name}.jar`. Passing the vanilla jar under its
/// plain Minecraft name (`1.21.1.jar`) misses that list, so securejarhandler
/// also turns it into `_1._21._1` and the game ends up with two modules that
/// export `net.minecraft.server`. Give it a copy named after the loader
/// version instead; the contents are the same verified vanilla jar.
async fn loader_game_jar(
    paths: &McPaths,
    loader: &str,
    mc: &str,
    version_id: &str,
) -> Result<PathBuf, String> {
    let vanilla = paths.version_dir(mc).join(format!("{mc}.jar"));
    if !matches!(loader, "neoforge" | "weave") || !vanilla.exists() {
        return Ok(vanilla);
    }

    let target = paths
        .version_dir(version_id)
        .join(format!("{version_id}.jar"));
    let vanilla_size = tokio::fs::metadata(&vanilla)
        .await
        .map(|m| m.len())
        .map_err(|e| format!("cannot read {}: {e}", vanilla.display()))?;
    let current_ok = tokio::fs::metadata(&target)
        .await
        .map(|m| m.len() == vanilla_size && vanilla_size > 0)
        .unwrap_or(false);
    if !current_ok {
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        tokio::fs::copy(&vanilla, &target)
            .await
            .map_err(|e| format!("cannot prepare NeoForge game jar: {e}"))?;
    }
    Ok(target)
}

pub async fn prepare(
    http: &reqwest::Client,
    paths: &McPaths,
    profile: &Profile,
    account: &Account,
    manifest: &Manifest,
    data: &Path,
    concurrency: usize,
    java_override: Option<&str>,
    server: Option<&str>,
    progress: Progress<'_>,
) -> Result<Prepared, String> {
    let (base, overlay, version_id) = ensure_installed(
        http,
        paths,
        profile,
        manifest,
        concurrency,
        java_override,
        progress,
    )
    .await?;

    let game_dir = profile
        .game_dir
        .as_ref()
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| super::instance_dir(data, profile));
    tokio::fs::create_dir_all(&game_dir)
        .await
        .map_err(|e| format!("cannot create game dir: {e}"))?;
    let mods_dir = game_dir.join("mods");
    tokio::fs::create_dir_all(&mods_dir).await.ok();

    // log4j configuration is required by modern versions
    if let Some(client) = base.logging.as_ref().and_then(|l| l.client.clone()) {
        if let Some(file) = client.file {
            if !file.url.is_empty() {
                let dest = paths.assets().join("log_configs").join(&file.id);
                download_to(http, &file.url, &dest, file.sha1.as_deref()).await?;
            }
        }
    }

    let libraries = merged_libraries(&base, overlay.as_ref());
    let natives_dir = super::instance_dir(data, profile).join("natives");

    let mut classpath: Vec<String> = Vec::new();
    for lib in &libraries {
        if super::uses_natives(lib)
            && lib
                .downloads
                .as_ref()
                .and_then(|d| d.artifact.clone())
                .is_none()
        {
            continue;
        }
        if let Some((rel, _, _)) = library_file(lib) {
            let path = paths.libraries().join(rel);
            if path.exists() {
                classpath.push(path.display().to_string());
            }
        }
    }
    let client_jar =
        loader_game_jar(paths, &profile.loader, &profile.minecraft, &version_id).await?;
    if client_jar.exists() {
        classpath.push(client_jar.display().to_string());
    }
    let classpath = classpath.join(":");

    let main_class = overlay
        .as_ref()
        .and_then(|o| o.main_class.clone())
        .or_else(|| base.main_class.clone())
        .ok_or("version metadata has no main class")?;

    let java_required = required_java(&base);
    let java = ensure_java(
        http,
        data,
        java_required,
        profile
            .java_path
            .as_deref()
            .filter(|p| !p.is_empty())
            .or(java_override),
    )
    .await?;

    let memory = if profile.memory_mb > 0 {
        profile.memory_mb
    } else {
        4096
    };

    let assets_root = paths.assets().display().to_string();
    let assets_index = base
        .asset_index
        .as_ref()
        .map(|a| a.id.clone())
        .or_else(|| base.assets.clone())
        .unwrap_or_else(|| "legacy".into());

    let vars: Vec<(&str, String)> = vec![
        ("natives_directory", natives_dir.display().to_string()),
        ("launcher_name", "WeaveLauncher".into()),
        ("launcher_version", env!("CARGO_PKG_VERSION").into()),
        ("classpath", classpath.clone()),
        ("classpath_separator", ":".into()),
        ("library_directory", paths.libraries().display().to_string()),
        ("version_name", version_id.clone()),
        ("version_type", "release".into()),
        ("game_directory", game_dir.display().to_string()),
        ("assets_root", assets_root.clone()),
        (
            "game_assets",
            paths.assets().join("virtual/legacy").display().to_string(),
        ),
        ("assets_index_name", assets_index),
        ("auth_player_name", account.name.clone()),
        ("auth_uuid", account.uuid.replace('-', "")),
        (
            "auth_access_token",
            account.access_token.clone().unwrap_or_else(|| "0".into()),
        ),
        (
            "auth_session",
            format!("token:{}", account.access_token.clone().unwrap_or_default()),
        ),
        (
            "auth_xuid",
            account.xuid.clone().unwrap_or_else(|| "0".into()),
        ),
        ("clientid", "00000000402b5328".into()),
        (
            "user_type",
            if account.kind == "msa" {
                "msa".into()
            } else {
                "legacy".into()
            },
        ),
        ("user_properties", "{}".into()),
        ("primary_jar", client_jar.display().to_string()),
    ];

    let mut args: Vec<String> = Vec::new();
    if memory >= 1024 {
        args.push(format!("-Xms{}M", (memory / 2).max(512)));
        args.push(format!("-Xmx{}M", memory));
    }
    if let Some(logging) = base.logging.as_ref().and_then(|l| l.client.clone()) {
        if let Some(file) = logging.file {
            let path = paths.assets().join("log_configs").join(&file.id);
            if path.exists() {
                // Mojang's argument is -Dlog4j.configurationFile=${path}.
                let mut logging_vars = vars.clone();
                logging_vars.push(("path", path.display().to_string()));
                args.push(substitute(&logging.argument, &logging_vars));
            }
        }
    }
    if let Some(arguments) = base.arguments.as_ref() {
        for arg in expand(&arguments.jvm) {
            args.push(substitute(&arg, &vars));
        }
    } else {
        args.push("-Djava.library.path=${natives_directory}".into());
        args.push("-cp".into());
        args.push("${classpath}".into());
        args = args.into_iter().map(|a| substitute(&a, &vars)).collect();
    }
    if let Some(overlay) = overlay.as_ref().and_then(|o| o.arguments.as_ref()) {
        for arg in expand(&overlay.jvm) {
            args.push(substitute(&arg, &vars));
        }
    }
    args.push(main_class);

    if let Some(arguments) = base.arguments.as_ref() {
        for arg in expand(&arguments.game) {
            args.push(substitute(&arg, &vars));
        }
    } else if let Some(legacy) = base.minecraft_arguments.clone() {
        for arg in legacy.split_whitespace() {
            args.push(substitute(arg, &vars));
        }
    }
    if let Some(overlay) = overlay.as_ref().and_then(|o| o.arguments.as_ref()) {
        for arg in expand(&overlay.game) {
            args.push(substitute(&arg, &vars));
        }
    }

    // one-click join from the Servers tab
    if let Some(address) = server.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let modern = profile
            .minecraft
            .strip_prefix("1.")
            .and_then(|rest| rest.split('.').next())
            .and_then(|minor| minor.parse::<u32>().ok())
            .map(|minor| minor >= 20)
            .unwrap_or(true);
        if modern {
            args.push("--quickPlayMultiplayer".into());
            args.push(address.to_string());
        } else {
            let (host, port) = match address.rsplit_once(':') {
                Some((host, port)) => (host.to_string(), port.to_string()),
                None => (address.to_string(), "25565".to_string()),
            };
            args.push("--server".into());
            args.push(host);
            args.push("--port".into());
            args.push(port);
        }
    }

    let extra = profile.jvm_args.trim();
    if !extra.is_empty() {
        let mut merged: Vec<String> = extra.split_whitespace().map(|s| s.to_string()).collect();
        merged.extend(args);
        args = merged;
    }

    progress("Extracting native libraries");
    let targets = native_targets(&args, &natives_dir);
    extract_natives(&libraries, paths, &targets)?;

    let logs = super::instance_dir(data, profile).join("logs");
    tokio::fs::create_dir_all(&logs).await.ok();
    // Milliseconds keep two launches in the same second from sharing a log.
    let log_file = logs.join(format!("launcher-{}.log", crate::store::now()));

    Ok(Prepared {
        java,
        args,
        game_dir,
        log_file,
        version_id,
    })
}

pub fn spawn(prepared: &Prepared) -> Result<tokio::process::Child, String> {
    let mut command = tokio::process::Command::new(&prepared.java);
    command
        .args(&prepared.args)
        .current_dir(&prepared.game_dir)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .stdin(std::process::Stdio::null());
    command
        .spawn()
        .map_err(|e| format!("could not start Java ({}): {e}", prepared.java.display()))
}

/// Rewrites the assets for a version that needs the legacy virtual folder.
pub async fn ensure_virtual_assets(paths: &McPaths, index_id: &str) -> Result<(), String> {
    let index_path = paths.asset_indexes().join(format!("{index_id}.json"));
    if !index_path.exists() {
        return Ok(());
    }
    let raw = tokio::fs::read(&index_path)
        .await
        .map_err(|e| format!("cannot read asset index: {e}"))?;
    #[derive(serde::Deserialize)]
    struct Index {
        #[serde(default)]
        objects: std::collections::HashMap<String, Obj>,
    }
    #[derive(serde::Deserialize)]
    struct Obj {
        hash: String,
    }
    let index: Index = serde_json::from_slice(&raw).unwrap_or(Index {
        objects: Default::default(),
    });
    let virtual_dir = paths.assets().join("virtual").join(index_id);
    for (name, object) in index.objects {
        let src = paths
            .asset_objects()
            .join(&object.hash[..2.min(object.hash.len())])
            .join(&object.hash);
        let dest = virtual_dir.join(&name);
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent).await.ok();
        }
        if src.exists() && !dest.exists() {
            let _ = tokio::fs::copy(&src, &dest).await;
        }
    }
    Ok(())
}

/// Quick check used by the UI: is the version already on disk?
pub fn is_installed(paths: &McPaths, profile: &Profile) -> bool {
    let jar = paths
        .version_dir(&profile.minecraft)
        .join(format!("{}.jar", profile.minecraft));
    let json = paths.version_json_path(&profile.minecraft);
    if !jar.exists() || !json.exists() {
        return false;
    }
    match profile.loader.as_str() {
        "fabric" => profile
            .loader_version
            .as_ref()
            .map(|v| {
                paths
                    .version_dir(&format!("fabric-loader-{v}-{}", profile.minecraft))
                    .exists()
            })
            .unwrap_or(false),
        _ => true,
    }
}

pub async fn reinstall_assets(
    http: &reqwest::Client,
    paths: &McPaths,
    version: &VersionJson,
    concurrency: usize,
    progress: Progress<'_>,
) -> Result<(), String> {
    ensure_assets(http, paths, version, concurrency, progress).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A modern natives jar stores its `.so` under `linux/x64/org/...`, but
    /// `java.library.path` is not recursive. Extraction must flatten the file
    /// into the exact directory from the version's jvm arguments.
    #[test]
    fn modern_native_jars_are_flattened_into_the_java_library_path() {
        use std::io::Write;

        let dir = std::env::temp_dir().join(format!(
            "weave-natives-test-{}",
            crate::store::new_id().replace('-', "")
        ));
        let paths = McPaths::new(&dir);
        let lib_dir = paths.libraries().join("org/lwjgl/lwjgl/3.4.3");
        std::fs::create_dir_all(&lib_dir).unwrap();
        let jar_path = lib_dir.join("lwjgl-3.4.3-natives-linux.jar");
        {
            let file = std::fs::File::create(&jar_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            zip.start_file("linux/x64/org/lwjgl/liblwjgl.so", options)
                .unwrap();
            zip.write_all(b"native-binary").unwrap();
            zip.start_file("META-INF/linux/x64/org/lwjgl/liblwjgl.so.sha1", options)
                .unwrap();
            zip.write_all(b"not-a-native").unwrap();
            zip.finish().unwrap();
        }
        let lib: crate::mc::Library = serde_json::from_str(
            r#"{
                "name": "org.lwjgl:lwjgl:3.4.3:natives-linux",
                "downloads": {
                    "artifact": {
                        "path": "org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3-natives-linux.jar",
                        "url": "https://example.invalid/lwjgl-natives.jar",
                        "sha1": null
                    }
                },
                "rules": [{ "action": "allow", "os": { "name": "linux" } }]
            }"#,
        )
        .unwrap();
        let target = dir.join("instances/p/natives/java");
        assert_eq!(
            extract_natives(&[lib], &paths, std::slice::from_ref(&target)).unwrap(),
            1
        );
        assert_eq!(
            std::fs::read(target.join("liblwjgl.so")).unwrap(),
            b"native-binary"
        );
        assert!(!target.join("liblwjgl.so.sha1").exists());

        let args = vec!["-Djava.library.path=/x/natives/java".to_string()];
        assert_eq!(
            native_targets(&args, &dir.join("natives")),
            vec![PathBuf::from("/x/natives/java")]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Exercises the real extractor against an installed 26.3 (the unit test
    /// above uses a synthetic jar). Set WEAVE_TEST_DATA to the launcher's
    /// data dir to run it; it only writes to a temp directory.
    #[test]
    #[ignore = "needs an installed 26.3; set WEAVE_TEST_DATA to the launcher data dir"]
    fn installed_26_3_natives_land_in_java_25_library_path() {
        let Ok(data) = std::env::var("WEAVE_TEST_DATA") else {
            return;
        };
        let paths = McPaths::new(Path::new(&data));
        let version = read_version_json(&paths, "26.3").expect("26.3 must be installed");
        let dir = std::env::temp_dir().join(format!(
            "weave-real-natives-{}",
            crate::store::new_id().replace('-', "")
        ));
        let natives = dir.join("natives");
        let args = vec![format!(
            "-Djava.library.path={}",
            natives.join("java").display()
        )];
        let targets = native_targets(&args, &natives);
        let libraries = merged_libraries(&version, None);
        assert!(
            libraries
                .iter()
                .any(|lib| lib.name.contains(":natives-linux")),
            "the version merge dropped the native classifier libraries"
        );
        let count = extract_natives(&libraries, &paths, &targets).unwrap();
        assert!(count >= 5, "only {count} native files extracted");
        assert!(
            natives.join("java").join("liblwjgl.so").exists(),
            "liblwjgl.so was not extracted into java.library.path"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every platform native variant has the same group:artifact as the normal
    /// jar; the merge must keep the classifier or LWJGL has no .so to extract.
    #[test]
    fn merging_keeps_every_native_classifier() {
        let base: VersionJson = serde_json::from_str(
            r#"{
                "libraries": [
                    { "name": "org.lwjgl:lwjgl:3.4.3" },
                    { "name": "org.lwjgl:lwjgl:3.4.3:natives-linux" },
                    { "name": "org.lwjgl:lwjgl:3.4.3:natives-windows" },
                    { "name": "org.lwjgl:lwjgl:3.4.3:natives-macos" }
                ]
            }"#,
        )
        .unwrap();
        let merged = merged_libraries(&base, None);
        assert_eq!(merged.len(), 4);
        assert!(merged
            .iter()
            .any(|lib| lib.name.ends_with(":natives-linux")));

        // An overlay with its own native classifier replaces the base one.
        let overlay: VersionJson = serde_json::from_str(
            r#"{ "libraries": [ { "name": "org.lwjgl:lwjgl:3.4.4:natives-linux" } ] }"#,
        )
        .unwrap();
        let merged = merged_libraries(&base, Some(&overlay));
        let linux: Vec<&str> = merged
            .iter()
            .map(|lib| lib.name.as_str())
            .filter(|name| name.contains(":natives-linux"))
            .collect();
        assert_eq!(linux, vec!["org.lwjgl:lwjgl:3.4.4:natives-linux"]);
    }

    #[tokio::test]
    async fn neoforge_gets_a_game_jar_named_after_its_version() {
        let root = std::env::temp_dir().join(format!(
            "weave-loader-jar-test-{}",
            crate::store::new_id().replace('-', "")
        ));
        let paths = McPaths::new(&root);
        let vanilla = paths.version_dir("1.21.1").join("1.21.1.jar");
        std::fs::create_dir_all(vanilla.parent().unwrap()).unwrap();
        std::fs::write(&vanilla, b"vanilla-jar").unwrap();

        let jar = loader_game_jar(&paths, "neoforge", "1.21.1", "neoforge-21.1.268")
            .await
            .unwrap();
        assert_eq!(jar.file_name().unwrap(), "neoforge-21.1.268.jar");
        assert_eq!(std::fs::read(&jar).unwrap(), b"vanilla-jar");

        // Fabric has no loader-named jar; it launches the vanilla jar directly.
        let jar = loader_game_jar(&paths, "fabric", "1.21.1", "fabric-loader-0.16.10-1.21.1")
            .await
            .unwrap();
        assert_eq!(jar, vanilla);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_or_zero_java_requirement_falls_back_to_21() {
        let mut version = VersionJson::default();
        assert_eq!(required_java(&version), 21);
        version.java_version = Some(crate::mc::JavaVersion {
            component: "java-runtime-epsilon".into(),
            major_version: 0,
        });
        assert_eq!(required_java(&version), 21);
        version.java_version = Some(crate::mc::JavaVersion {
            component: "java-runtime-epsilon".into(),
            major_version: 25,
        });
        assert_eq!(required_java(&version), 25);
    }
}
