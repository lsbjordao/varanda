//! File type icons from Material Icon Theme (MIT, see icons/LICENSE).
use gtk::{cairo, gdk, gdk::prelude::*, gdk_pixbuf::Pixbuf, gio, glib, prelude::*};
use std::{cell::RefCell, collections::HashMap, path::Path};

const SIZE: i32 = 16;

macro_rules! icons {
    ($($name:literal,)*) => {
        &[$(($name, include_bytes!(concat!("icons/", $name, ".svg")))),*]
    };
}
const ICONS: &[(&str, &[u8])] = icons![
    "rust",
    "toml",
    "lock",
    "python",
    "r",
    "javascript",
    "typescript",
    "react",
    "react_ts",
    "json",
    "yaml",
    "markdown",
    "html",
    "css",
    "sass",
    "console",
    "c",
    "h",
    "cpp",
    "hpp",
    "go",
    "java",
    "kotlin",
    "swift",
    "csharp",
    "database",
    "table",
    "document",
    "word",
    "powerpoint",
    "pdf",
    "image",
    "svg",
    "zip",
    "jupyter",
    "lua",
    "ruby",
    "php",
    "xml",
    "vue",
    "svelte",
    "dart",
    "julia",
    "perl",
    "tex",
    "bibliography",
    "nix",
    "diff",
    "log",
    "cmake",
    "key",
    "terraform",
    "graphql",
    "proto",
    "haskell",
    "elixir",
    "zig",
    "audio",
    "video",
    "font",
    "settings",
    "git",
    "docker",
    "makefile",
    "license",
    "readme",
    "file",
    "folder",
];

/// Well-known names first, then the extension.
fn kind(file: &Path) -> &'static str {
    let lower = |s: Option<&std::ffi::OsStr>| s.map(|s| s.to_string_lossy().to_lowercase());
    let name = lower(file.file_name()).unwrap_or_default();
    let stem = name.split('.').next().unwrap_or_default();
    match name.as_str() {
        ".gitignore" | ".gitattributes" | ".gitmodules" | ".gitkeep" => return "git",
        "makefile" | "gnumakefile" | "justfile" => return "makefile",
        "cmakelists.txt" => return "cmake",
        "package-lock.json" | "pnpm-lock.yaml" => return "lock",
        ".bashrc" | ".bash_profile" | ".profile" | ".zshrc" => return "console",
        ".rprofile" => return "r",
        ".editorconfig" | ".env" => return "settings",
        _ if name.starts_with(".env.") => return "settings",
        _ => {}
    }
    match stem {
        "dockerfile" | "containerfile" | "docker-compose" => return "docker",
        "license" | "licence" | "copying" => return "license",
        "readme" => return "readme",
        _ => {}
    }
    match lower(file.extension()).unwrap_or_default().as_str() {
        "rs" => "rust",
        "toml" => "toml",
        "lock" => "lock",
        "py" | "pyi" | "pyw" => "python",
        "r" | "rmd" | "rproj" => "r",
        "js" | "mjs" | "cjs" => "javascript",
        "ts" | "mts" | "cts" => "typescript",
        "jsx" => "react",
        "tsx" => "react_ts",
        "json" | "jsonc" | "json5" | "jsonl" | "ndjson" | "geojson" => "json",
        "yaml" | "yml" => "yaml",
        "md" | "mdx" | "markdown" | "qmd" => "markdown",
        "html" | "htm" => "html",
        "css" => "css",
        "scss" | "sass" => "sass",
        "sh" | "bash" | "zsh" | "fish" => "console",
        "c" => "c",
        "h" => "h",
        "cpp" | "cc" | "cxx" => "cpp",
        "hpp" | "hh" | "hxx" => "hpp",
        "go" => "go",
        "java" | "jar" => "java",
        "kt" | "kts" => "kotlin",
        "swift" => "swift",
        "cs" => "csharp",
        "sql" | "db" | "sqlite" | "sqlite3" | "duckdb" | "parquet" => "database",
        "csv" | "tsv" | "xls" | "xlsx" | "ods" => "table",
        "txt" | "rtf" => "document",
        "doc" | "docx" | "odt" => "word",
        "ppt" | "pptx" | "odp" => "powerpoint",
        "pdf" => "pdf",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tif" | "tiff" | "avif" => {
            "image"
        }
        "svg" => "svg",
        "zip" | "gz" | "tgz" | "xz" | "bz2" | "zst" | "tar" | "7z" | "rar" => "zip",
        "ipynb" => "jupyter",
        "lua" => "lua",
        "rb" => "ruby",
        "php" => "php",
        "xml" | "xsd" | "xsl" => "xml",
        "vue" => "vue",
        "svelte" => "svelte",
        "dart" => "dart",
        "jl" => "julia",
        "pl" | "pm" => "perl",
        "tex" | "sty" | "cls" => "tex",
        "bib" => "bibliography",
        "nix" => "nix",
        "diff" | "patch" => "diff",
        "log" => "log",
        "cmake" => "cmake",
        "pem" | "key" | "pub" => "key",
        "tf" | "tfvars" => "terraform",
        "graphql" | "gql" => "graphql",
        "proto" => "proto",
        "hs" => "haskell",
        "ex" | "exs" => "elixir",
        "zig" => "zig",
        "mp3" | "wav" | "ogg" | "flac" | "m4a" => "audio",
        "mp4" | "mkv" | "webm" | "mov" | "avi" => "video",
        "ttf" | "otf" | "woff" | "woff2" => "font",
        "conf" | "cfg" | "ini" | "env" | "properties" => "settings",
        _ => "file",
    }
}

/// Renders each icon once, sharp on HiDPI displays.
pub struct Icons {
    scale: i32,
    cache: RefCell<HashMap<&'static str, Option<cairo::Surface>>>,
}

impl Icons {
    pub fn new(scale: i32) -> Self {
        Self {
            scale: scale.max(1),
            cache: RefCell::default(),
        }
    }

    pub fn get(&self, file: &Path, dir: bool) -> Option<cairo::Surface> {
        let name = if dir { "folder" } else { kind(file) };
        let mut cache = self.cache.borrow_mut();
        cache.entry(name).or_insert_with(|| self.load(name)).clone()
    }

    fn load(&self, name: &str) -> Option<cairo::Surface> {
        let size = SIZE * self.scale;
        let svg = ICONS.iter().find(|i| i.0 == name)?.1;
        let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_static(svg));
        Pixbuf::from_stream_at_scale(&stream, size, size, true, gio::Cancellable::NONE)
            .ok()
            // Without librsvg's image loader, use the desktop's plain icons.
            .or_else(|| {
                let plain = match name {
                    "folder" => "folder-symbolic",
                    _ => "text-x-generic-symbolic",
                };
                let theme = gtk::IconTheme::default()?;
                theme
                    .load_icon(plain, size, gtk::IconLookupFlags::FORCE_SIZE)
                    .ok()?
            })
            .and_then(|p| p.create_surface(self.scale, None::<&gdk::Window>))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_icons_by_name_then_extension() {
        for (file, icon) in [
            ("main.rs", "rust"),
            ("analysis.R", "r"),
            ("App.tsx", "react_ts"),
            ("Cargo.lock", "lock"),
            ("package-lock.json", "lock"),
            ("Dockerfile", "docker"),
            ("README.md", "readme"),
            ("LICENSE", "license"),
            (".gitignore", "git"),
            (".env.local", "settings"),
            ("Makefile", "makefile"),
            ("notes", "file"),
            ("license_check.py", "python"),
        ] {
            assert_eq!(kind(Path::new(file)), icon, "{file}");
        }
    }

    #[test]
    fn every_kind_has_an_icon() {
        // Each string literal `kind` returns must be bundled.
        let source = include_str!("icons.rs");
        let body = source.split("fn kind(").nth(1).unwrap();
        let body = body.split("/// Renders").next().unwrap();
        let mut found = 0;
        for line in body.lines() {
            let after = line.split("=>").nth(1).unwrap_or_default();
            if let Some(name) = after.split('"').nth(1) {
                assert!(ICONS.iter().any(|i| i.0 == name), "{name}");
                found += 1;
            }
        }
        assert!(found > 50);
    }
}
