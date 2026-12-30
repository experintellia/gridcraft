//! Fork-only fixes that live in pages, manifests, build profiles and scripts rather than in Rust
//! logic. They break silently when an upstream merge rewrites one of these files, so they are pinned
//! here. Behaviour that needs a browser or a phone is in docs/fork-patches.md as a manual check.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> String {
    std::fs::read_to_string(root().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// 5cf5676d: no double-tap zoom, so a second tap on a cell types into it; the on-screen keyboard resizes the page.
#[test]
fn pages_turn_off_double_tap_zoom_and_resize_for_the_keyboard() {
    for page in ["apps/gridcraft-web/index.html", "apps/gridcraft-web/webxdc.html"] {
        let html = read(page);
        assert!(html.contains("touch-action: manipulation"), "{page}: touch-action");
        assert!(html.contains("user-scalable=no"), "{page}: user-scalable");
        assert!(html.contains("interactive-widget=resizes-content"), "{page}: interactive-widget");
    }
}

/// 529ca4bf: the web builds use the size profile (opt-level s, fat LTO).
#[test]
fn web_builds_use_the_size_profile() {
    for page in ["apps/gridcraft-web/index.html", "apps/gridcraft-web/webxdc.html"] {
        assert!(read(page).contains(r#"data-cargo-profile="wasm-release""#), "{page}");
    }
    let manifest = read("Cargo.toml");
    let profile = manifest.split("[profile.wasm-release]").nth(1).expect("[profile.wasm-release] in Cargo.toml");
    let profile = profile.split("\n[").next().unwrap_or_default();
    for line in ["inherits = \"release\"", "opt-level = \"s\"", "lto = \"fat\"", "codegen-units = 1"] {
        assert!(profile.contains(line), "wasm-release profile: {line}");
    }
}

/// 14c6440f: render with WebGL2 through glow, not wgpu.
#[test]
fn the_web_build_renders_with_glow() {
    let manifest = read("apps/gridcraft-web/Cargo.toml");
    let eframe = manifest.lines().find(|l| l.trim_start().starts_with("eframe")).expect("eframe dependency");
    assert!(eframe.contains("\"glow\""), "{eframe}");
    assert!(!eframe.contains("wgpu"), "{eframe}");
}

/// f76681bc, 4049db41: the webxdc page loads the messenger's API and is what the .xdc ships.
#[test]
fn the_webxdc_page_loads_the_messengers_api() {
    assert!(read("apps/gridcraft-web/webxdc.html").contains(r#"<script src="webxdc.js"></script>"#));
    let script = read("packaging/webxdc/package.sh");
    assert!(script.contains("trunk build webxdc.html"), "package.sh builds webxdc.html");
}

/// 11c3b132, d60e9bce: the .xdc stores the wasm gzipped and points at the fork's source.
#[test]
fn the_xdc_stores_gzipped_wasm_and_names_the_fork() {
    let script = read("packaging/webxdc/package.sh");
    assert!(script.contains("gzip -9 -n"), "wasm is gzipped");
    assert!(script.contains("DecompressionStream"), "the page gunzips it");
    assert!(script.contains("zip -qr -n .gz"), ".gz entries are stored, not deflated again");
    assert!(script.contains(r#"source_code_url = "https://github.com/experintellia/gridcraft""#));
    assert!(script.contains("name = \"GridCraft\""));
}

/// 91cc99d4, a1cc0e47, 824652da: the fork releases gridcraft.xdc, previews it on every PR, and
/// skips upstream-only jobs.
#[test]
fn fork_ci_releases_the_xdc_not_native_bundles() {
    let workflows = root().join(".github/workflows");
    assert!(workflows.join("release-webxdc.yml").exists());
    assert!(workflows.join("webxdc-preview.yml").exists());
    for native in ["release.yml", "freebsd.yml", "windows-arm64.yml"] {
        assert!(!workflows.join(native).exists(), "upstream's {native} came back with a merge");
    }
    assert!(read(".github/workflows/release-webxdc.yml").contains("package.sh"));
    let sonar = read(".github/workflows/sonarcloud.yml");
    assert!(sonar.contains("github.repository == 'storytold/gridcraft'"), "SonarCloud runs upstream only");
    assert!(read(".github/workflows/ci.yml").contains("branches: [main, webxdc]"), "CI runs on pushes to the fork's default branch");
    let lint = read(".github/workflows/packaging-lint.yml");
    assert!(lint.contains("github.repository == 'storytold/gridcraft'"), "upstream's nightly contracts run upstream only");
    let notify = read(".github/workflows/notify-services.yml");
    assert!(notify.contains("github.repository == 'storytold/gridcraft'"), "a fork release notifies no upstream service");
}

/// 422b3057, bcabebc7, 0e7c66d1: agents open PRs and issues on the fork and never ask for upstream access.
#[test]
fn fork_docs_keep_agents_on_the_fork() {
    let claude = read("CLAUDE.md");
    assert!(claude.contains("experintellia/gridcraft"));
    assert!(claude.contains("Never request push or write access"));
    assert!(read("README.md").contains("webxdc"));
}

/// 27ef3e49 and after (typing on phones): the text input laid over the active cell and text fields takes the tap,
/// so the browser focuses it natively and the on-screen keyboard comes up. eframe's text agent ignores the pointer
/// since egui 0.37, which broke a tap on the active cell until the shell turned it back on over a zone.
#[test]
fn the_text_input_over_a_zone_takes_the_tap() {
    let web = read("apps/gridcraft-web/src/web.rs");
    let cover = web.split("fn cover(").nth(1).and_then(|f| f.split("\nfn ").next()).unwrap_or_default();
    assert!(cover.contains(r#"set_property("pointer-events", "auto")"#), "over a zone the input takes the tap");
    assert!(cover.contains(r#"set_property("pointer-events", "none")"#), "with no zone it lets the canvas have it");
}

/// Branding: a modified version must not carry ArtCraft's logo or pass as its product. `check-branding.sh` looks
/// inside the built .xdc; this catches a merge that brings the files or links back before anything is built.
#[test]
fn the_artcraft_branding_stays_out() {
    assert!(!root().join("docs/brand").exists(), "upstream's brand files came back with a merge");
    assert!(read("packaging/webxdc/package.sh").contains("check-branding.sh"), "package.sh checks the built .xdc");
    let readme = read("README.md");
    let intro = readme.split("\n## ").next().unwrap_or_default();
    assert!(intro.contains("Unofficial webxdc port, based on GridCraft by the ArtCraft team"));
    for vendor in ["Microsoft", "Excel", "Adobe"] {
        assert!(!intro.contains(vendor), "README intro names {vendor}");
    }
    let mut dirs = vec![root().join("crates"), root().join("apps/gridcraft/src"), root().join("apps/gridcraft-web/src")];
    let mut files = vec![root().join("README.md"), root().join("NOTICE"), root().join("ATTRIBUTION.md")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).expect("source directory").flatten() {
            let path = entry.path();
            if path.is_dir() {
                // Tests name the links to say they are gone.
                if path.file_name().is_some_and(|n| n != "tests") {
                    dirs.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap_or_default().to_lowercase();
        for link in ["getartcraft", "discord.gg", "part of artcraft", "docs/brand"] {
            assert!(!text.contains(link), "{} has {link}", file.display());
        }
    }
}
