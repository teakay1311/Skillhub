//! Developer-only builder. Cache public source archives, then validate with the app's parser.
//! cargo run --example build_marketplace_snapshot -- --fetch /tmp/catalog-sources /tmp/catalog.json
//! cargo run --example build_marketplace_snapshot -- /tmp/catalog-sources /tmp/catalog.json
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use skill_manager_lib::{
    core::validation::parse_and_validate_skill_md,
    services::catalog_cache::{
        entry_from_md, BundledCatalog, BundledRepo, LicenseNotice, CACHE_LIMIT, CURATED_REPOS,
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn read_json(path: impl AsRef<Path>) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

async fn fetch(cache: &Path) -> Result<()> {
    fs::create_dir_all(cache)?;
    let client = reqwest::Client::builder()
        .user_agent("Skillhub-Catalog-Builder")
        .timeout(std::time::Duration::from_secs(180))
        .build()?;
    for repo in CURATED_REPOS {
        let dir = cache.join(repo.replace('/', "-"));
        fs::create_dir_all(&dir)?;
        let meta: Value = client
            .get(format!("https://api.github.com/repos/{repo}"))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let branch = meta["default_branch"]
            .as_str()
            .ok_or("Missing default branch")?;
        let mut url = url::Url::parse(&format!("https://api.github.com/repos/{repo}/commits/"))?;
        url.path_segments_mut()
            .map_err(|_| "Bad URL")?
            .pop_if_empty()
            .push(branch);
        let commit: Value = client
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let sha = commit["sha"].as_str().ok_or("Missing commit")?;
        let tree: Value = client
            .get(format!(
                "https://api.github.com/repos/{repo}/git/trees/{sha}?recursive=1"
            ))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        if tree["truncated"].as_bool() != Some(false) {
            return Err("Incomplete source tree".into());
        }
        let zip = client
            .get(format!("https://codeload.github.com/{repo}/zip/{sha}"))
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        for (name, data) in [
            ("metadata.json", serde_json::to_vec_pretty(&meta)?),
            ("commit.json", serde_json::to_vec_pretty(&commit)?),
            ("tree.json", serde_json::to_vec_pretty(&tree)?),
            ("source.zip", zip.to_vec()),
        ] {
            fs::write(dir.join(name), data)?;
        }
        println!("Cached {repo}@{sha}");
    }
    Ok(())
}

fn license_file(path: &str) -> bool {
    matches!(
        path.rsplit('/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "license"
            | "license.md"
            | "license.txt"
            | "copying"
            | "notice"
            | "notice.txt"
            | "copyright"
    )
}

fn permissive(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    if lower.contains("permission is hereby granted, free of charge") {
        Some("MIT")
    } else if lower.contains("apache license") && lower.contains("version 2.0") {
        Some("Apache-2.0")
    } else {
        None
    }
}

fn declared_spdx(text: &str) -> Option<&'static str> {
    match text.trim().trim_matches('"') {
        "MIT" | "MIT License" => Some("MIT"),
        "Apache-2.0" => Some("Apache-2.0"),
        _ => None,
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    let online = args.first().is_some_and(|s| s == "--fetch");
    if online {
        args.remove(0);
    }
    if args.len() != 2 {
        return Err(
            "Usage: build_marketplace_snapshot [--fetch] <source-cache> <output.json>".into(),
        );
    }
    let cache = Path::new(&args[0]);
    let output = Path::new(&args[1]);
    if online {
        fetch(cache).await?;
    }
    let mut catalog = BundledCatalog {
        schema_version: 1,
        built_at: chrono::Utc::now().to_rfc3339(),
        repos: vec![],
        notices: vec![],
    };
    let mut report = vec![];
    for repo in CURATED_REPOS {
        let dir = cache.join(repo.replace('/', "-"));
        let meta = read_json(dir.join("metadata.json"))?;
        let commit = read_json(dir.join("commit.json"))?;
        let tree = read_json(dir.join("tree.json"))?;
        let sha = commit["sha"].as_str().ok_or("Missing commit SHA")?;
        let tree_sha = commit["commit"]["tree"]["sha"]
            .as_str()
            .ok_or("Missing tree SHA")?;
        if tree["truncated"].as_bool() != Some(false) {
            return Err("Source tree truncated".into());
        }
        let rows = tree["tree"].as_array().ok_or("Missing tree")?;
        let blob_rows = rows
            .iter()
            .filter(|r| r["type"] == "blob")
            .collect::<Vec<_>>();
        let zip_file = fs::File::open(dir.join("source.zip"))?;
        let mut archive = zip::ZipArchive::new(zip_file)?;
        let archive_root = archive
            .by_index(0)?
            .name()
            .split('/')
            .next()
            .ok_or("Empty archive")?
            .to_string();
        let mut contents = BTreeMap::new();
        for row in &blob_rows {
            let path = row["path"].as_str().ok_or("Missing path")?;
            if path == "SKILL.md"
                || path.ends_with("/SKILL.md")
                || license_file(path)
                || path == "README.md"
            {
                let file = archive.by_name(&format!("{archive_root}/{path}"))?;
                if file.size() > 2 * 1024 * 1024 {
                    return Err("Source declaration exceeds builder size limit".into());
                }
                let mut bytes = Vec::new();
                file.take(2 * 1024 * 1024).read_to_end(&mut bytes)?;
                contents.insert(path.to_string(), String::from_utf8(bytes)?);
            }
        }
        let mut entries = vec![];
        let mut excluded = vec![];
        let mut used_notices = BTreeSet::new();
        for row in &blob_rows {
            let full = row["path"].as_str().unwrap();
            let path = if full == "SKILL.md" {
                ""
            } else if let Some(p) = full.strip_suffix("/SKILL.md") {
                p
            } else {
                continue;
            };
            let md = contents.get(full).ok_or("Archive missing SKILL.md")?;
            let parsed = match parse_and_validate_skill_md(md) {
                Ok(p) => p,
                Err(_) => {
                    excluded.push(json!({"path":path,"reason":"invalid_skill_md"}));
                    continue;
                }
            };
            if parsed.license.as_deref().is_some_and(|s| {
                declared_spdx(s).is_none()
                    && !s
                        .trim()
                        .to_ascii_lowercase()
                        .starts_with("complete terms in license")
            }) {
                excluded.push(json!({"path":path,"reason":"explicit_license_requires_review"}));
                continue;
            }
            let mut ancestors = vec![path.to_string()];
            let mut cursor = path;
            while let Some((parent, _)) = cursor.rsplit_once('/') {
                ancestors.push(parent.into());
                cursor = parent;
            }
            if !ancestors.iter().any(|s| s.is_empty()) {
                ancestors.push(String::new());
            }
            let mut chosen: Option<(String, String)> = None;
            for ancestor in &ancestors {
                let candidates = contents
                    .iter()
                    .filter(|(file, _)| {
                        file.rsplit('/').next().is_some_and(|n| {
                            n.to_ascii_lowercase().starts_with("license")
                                || n.eq_ignore_ascii_case("copying")
                        }) && file.rsplit_once('/').map_or("", |(p, _)| p) == ancestor
                    })
                    .collect::<Vec<_>>();
                if !candidates.is_empty() {
                    for (file, text) in candidates {
                        if let Some(spdx) = permissive(text) {
                            chosen = Some((spdx.into(), file.clone()));
                            break;
                        }
                    }
                    // An unrecognized closer license must not inherit a broader ancestor grant.
                    if chosen.is_none() {
                        chosen = Some(("REQUIRES_REVIEW".into(), String::new()));
                    }
                    break;
                }
            }
            // A declared SPDX license is retained together with the upstream declaration.
            if chosen.is_none() {
                if let Some(spdx) = parsed.license.as_deref().and_then(declared_spdx) {
                    chosen = Some((spdx.into(), full.into()));
                } else if contents.get("README.md").is_some_and(|s| {
                    s.lines().collect::<Vec<_>>().windows(3).any(|w| {
                        w[0].trim().eq_ignore_ascii_case("## License") && w[2].trim() == "MIT"
                    })
                }) {
                    chosen = Some(("MIT".into(), "README.md".into()));
                } else if let Some(spdx) =
                    meta["license"]["spdx_id"].as_str().and_then(declared_spdx)
                {
                    if contents.contains_key("LICENSE") {
                        chosen = Some((spdx.into(), "LICENSE".into()));
                    }
                }
            }
            let Some((license, notice_path)) = chosen else {
                excluded.push(json!({"path":path,"reason":"distribution_license_unverified"}));
                continue;
            };
            if license == "REQUIRES_REVIEW" {
                excluded.push(json!({"path":path,"reason":"specific_license_requires_review"}));
                continue;
            }
            // A more specific explicit declaration must agree with the inherited grant.
            if let Some(declared) = parsed.license.as_deref().and_then(declared_spdx) {
                if declared != license {
                    excluded.push(json!({"path":path,"reason":"license_requires_review"}));
                    continue;
                }
            }
            let prefix = if path.is_empty() {
                String::new()
            } else {
                format!("{path}/")
            };
            let files = blob_rows
                .iter()
                .filter_map(|r| {
                    r["path"]
                        .as_str()?
                        .strip_prefix(&prefix)
                        .map(str::to_string)
                })
                .collect::<Vec<_>>();
            match entry_from_md(
                path,
                md,
                files,
                &license,
                row["sha"].as_str().map(str::to_string),
            ) {
                Ok(entry) => {
                    entries.push(entry);
                    used_notices.insert(notice_path);
                }
                Err(_) => excluded
                    .push(json!({"path":path,"reason":"content_or_path_safety_check_failed"})),
            }
        }
        // Keep the exact terms and notices from each included source; no private source paths.
        for path in used_notices {
            let text = contents.get(&path).ok_or("Missing license notice")?.clone();
            catalog.notices.push(LicenseNotice {
                repo: repo.into(),
                commit_sha: sha.into(),
                path,
                text,
            });
        }
        for (path, text) in &contents {
            if path.rsplit('/').next().is_some_and(|n| {
                n.eq_ignore_ascii_case("NOTICE") || n.eq_ignore_ascii_case("NOTICE.txt")
            }) {
                catalog.notices.push(LicenseNotice {
                    repo: repo.into(),
                    commit_sha: sha.into(),
                    path: path.clone(),
                    text: text.clone(),
                });
            }
        }
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        report.push(json!({"repo":repo,"commit":sha,"candidates":entries.len()+excluded.len(),"included":entries.len(),"excluded":excluded}));
        println!("Validated {repo}: {} included", entries.len());
        catalog.repos.push(BundledRepo {
            repo: repo.into(),
            commit_sha: sha.into(),
            tree_sha: tree_sha.into(),
            entries,
        });
    }
    // Include complete standard terms even when upstream only declares an SPDX identifier.
    let mit_source = cache.join("github-awesome-copilot/source.zip");
    let mut mit_zip = zip::ZipArchive::new(fs::File::open(mit_source)?)?;
    let root = mit_zip
        .by_index(0)?
        .name()
        .split('/')
        .next()
        .ok_or("Empty archive")?
        .to_string();
    let mut mit = String::new();
    mit_zip
        .by_name(&format!("{root}/LICENSE"))?
        .read_to_string(&mut mit)?;
    let permission = mit
        .find("Permission is hereby granted")
        .ok_or("Missing MIT terms")?;
    catalog.notices.push(LicenseNotice {
        repo: "Standard license terms".into(),
        commit_sha: String::new(),
        path: "MIT.txt".into(),
        text: mit[permission..].to_string(),
    });
    catalog.notices.push(LicenseNotice {
        repo: "Standard license terms".into(),
        commit_sha: String::new(),
        path: "Apache-2.0.txt".into(),
        text: include_str!("../../LICENSE").into(),
    });
    catalog.validate()?;
    let notices = catalog
        .notices
        .iter()
        .map(|n| {
            format!(
                "SOURCE: {}\nCOMMIT: {}\nFILE: {}\n\n{}\n\n",
                n.repo, n.commit_sha, n.path, n.text
            )
        })
        .collect::<String>();
    fs::write(output.with_file_name("marketplace-NOTICES.txt"), notices)?;
    let bytes = serde_json::to_vec(&catalog)?;
    if bytes.len() > CACHE_LIMIT {
        return Err("Snapshot exceeds existing cache budget".into());
    }
    fs::write(output, &bytes)?;
    fs::write(
        output.with_extension("sha256"),
        format!("{}\n", hex::encode(Sha256::digest(&bytes))),
    )?;
    fs::write(
        output.with_extension("report.json"),
        serde_json::to_vec_pretty(
            &json!({"schema_version":1,"built_at":catalog.built_at,"snapshot_bytes":bytes.len(),"sources":report}),
        )?,
    )?;
    println!("Snapshot: {} bytes", bytes.len());
    Ok(())
}
