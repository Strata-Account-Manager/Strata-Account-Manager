//! Automated repository governance, security hygiene, and modularity audit test suite.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-15): Update built-in ToolRegistry assertion from 25 to 26 tools after adding OpenMultiBrowserTool.
//! - 1.0.2 (2026-12-14): Update built-in ToolRegistry assertion from 24 to 25 tools after adding CopyFullCredentialsTool.
//! - 1.0.1 (2026-12-13): Normalize HTML whitespace for disclaimer check and assert brand.app_name config key.
//! - 1.0.0 (2026-12-13): Initial automated audit checking file size caps, zero production panics, forbidden binaries, and required legal/branding files.

use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or(manifest_dir)
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if matches!(name, "target" | "node_modules" | "dist" | ".git") {
                continue;
            }
            collect_files(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

#[test]
fn all_production_rust_files_obey_line_cap_and_zero_unwrap_policy() {
    let root = repo_root();
    let mut rs_files = Vec::new();
    collect_files(&root.join("crates"), &mut rs_files);
    collect_files(&root.join("src-tauri").join("src"), &mut rs_files);

    rs_files.retain(|p| {
        p.extension().and_then(|e| e.to_str()) == Some("rs")
            && !p.to_string_lossy().contains(&format!("{}tests{}", std::path::MAIN_SEPARATOR, std::path::MAIN_SEPARATOR))
    });

    assert!(
        rs_files.len() >= 100,
        "Expected comprehensive modular crate layout, found only {} files",
        rs_files.len()
    );

    let mut violations = Vec::new();
    for path in rs_files {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let lines: Vec<&str> = content.lines().collect();
        let prod_end = lines
            .iter()
            .position(|l| {
                let trimmed = l.trim_start();
                trimmed.starts_with("#[cfg(test)]") || trimmed.starts_with("#[cfg(all(test")
            })
            .unwrap_or(lines.len());

        if prod_end > 300 {
            violations.push(format!(
                "File exceeds 300 production lines ({prod_end}): {}",
                path.display()
            ));
        }

        for (idx, line) in lines[..prod_end].iter().enumerate() {
            if line.contains(".unwrap(") || line.contains(".expect(") {
                violations.push(format!(
                    "Production panic call at {}:{}: {}",
                    path.display(),
                    idx + 1,
                    line.trim()
                ));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Governance audit failed:\n{}",
        violations.join("\n")
    );
}

#[test]
fn repository_contains_zero_embedded_binaries_or_forbidden_scripts() {
    let root = repo_root();
    let mut files = Vec::new();
    for sub in ["crates", "src-tauri/src", "assets", "ui/src", "docs"] {
        collect_files(&root.join(sub), &mut files);
    }

    let forbidden_exts = ["exe", "dll", "lua", "so", "dylib"];
    let mut bad = Vec::new();
    for path in files {
        if let Some(ext) = path.extension().and_then(|e| e.to_str())
            && forbidden_exts.contains(&ext.to_ascii_lowercase().as_str())
        {
            bad.push(path.display().to_string());
        }
    }

    assert!(
        bad.is_empty(),
        "Forbidden binary/script artifacts found in repository sources: {bad:?}"
    );
}

#[test]
fn required_legal_branding_and_public_documents_exist() {
    let root = repo_root();
    let required = [
        "LICENSE",
        "README.md",
        "TRADEMARK.md",
        "SECURITY.md",
        "THIRD-PARTY.md",
        "assets/branding/strata-logo.svg",
        "assets/branding/icons/favicon.ico",
        "docs/index.html",
        "docs/strata-logo.svg",
        "docs/guides/GETTING-STARTED.md",
        "docs/guides/MIGRATING-FROM-RAM.md",
        "docs/guides/LOCAL-API-AND-MOBILE.md",
        ".github/workflows/ci.yml",
        ".github/workflows/release.yml",
    ];

    for rel in required {
        assert!(
            root.join(rel).is_file(),
            "Required release file missing: {rel}"
        );
    }

    let readme = fs::read_to_string(root.join("README.md")).unwrap_or_default();
    assert!(
        readme.contains("not affiliated with, endorsed by, or sponsored by Roblox Corporation"),
        "README.md must include official trademark non-affiliation disclaimer"
    );

    let index_html = fs::read_to_string(root.join("docs/index.html")).unwrap_or_default();
    let normalized_html = index_html.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        normalized_html.contains("not affiliated with, endorsed by, or sponsored by Roblox Corporation"),
        "docs/index.html must include official trademark non-affiliation disclaimer"
    );
}

#[test]
fn config_registry_defaults_and_tool_registry_are_wired() {
    let cfg = sam_core::config::ConfigRegistry::with_defaults();
    assert!(cfg.get_str("brand.app_name").is_ok());
    assert!(cfg.get_str("roblox.auth_base_url").is_ok());
    assert!(cfg.get_bool("launch.shuffle_lowest_server").is_ok());

    let tools = sam_core::tools::ToolRegistry::with_builtin_tools();
    assert_eq!(tools.len(), 26);
    assert!(tools.list_password_only_tools().len() >= 3);
}
