use crate::{Result, SiteInspection, SitesError};
use dom_query::Document;
use percent_encoding::percent_decode_str;
use std::{collections::BTreeMap, fs, io::Read, path::Path};
use tokio_util::sync::CancellationToken;
use url::Url;
use walkdir::WalkDir;

pub(super) struct Tree {
    pub files: BTreeMap<String, u64>,
    pub directories: Vec<String>,
    pub inspection: SiteInspection,
}

pub(super) fn regular_entry(path: &Path) -> Result<fs::Metadata> {
    let metadata = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(SitesError::InvalidPath);
        }
    }
    if metadata.is_file() || metadata.is_dir() {
        Ok(metadata)
    } else {
        Err(SitesError::InvalidPath)
    }
}

pub(super) fn directory(path: &Path) -> Result<()> {
    if !regular_entry(path)?.is_dir() {
        return Err(SitesError::InvalidPath);
    }
    Ok(())
}

pub(super) fn scan(root: &Path, cancel: &CancellationToken) -> Result<Tree> {
    directory(root)?;
    let mut files = BTreeMap::new();
    let mut directories = Vec::new();
    for entry in WalkDir::new(root).min_depth(1).follow_root_links(false) {
        super::check_cancelled(cancel)?;
        let entry = entry.map_err(std::io::Error::from)?;
        let metadata = regular_entry(entry.path())?;
        let relative = entry
            .path()
            .strip_prefix(root)
            .map_err(|_| SitesError::InvalidPath)?;
        let mut parts = Vec::new();
        for part in relative.iter() {
            let part = part.to_str().ok_or(SitesError::InvalidPath)?;
            if part.contains(['\\', ':']) || part.chars().any(char::is_control) {
                return Err(SitesError::InvalidPath);
            }
            parts.push(part);
        }
        let name = parts.join("/");
        if metadata.is_dir() {
            directories.push(name);
        } else if files.insert(name, metadata.len()).is_some() {
            return Err(SitesError::InvalidPath);
        }
    }
    if !files.contains_key("index.html") {
        return Err(SitesError::MissingEntry);
    }
    let inspection = inspect_html(root, &files)?;
    Ok(Tree {
        files,
        directories,
        inspection,
    })
}

// Only inspect the beginning of the entry document. A large inline payload
// should not dictate the memory cost of inspecting a site.
fn inspect_html(root: &Path, files: &BTreeMap<String, u64>) -> Result<SiteInspection> {
    let mut bytes = Vec::new();
    fs::File::open(root.join("index.html"))?
        .take(1024 * 1024)
        .read_to_end(&mut bytes)?;
    let doc = Document::from(String::from_utf8_lossy(&bytes).as_ref());
    let title = doc.select("title").first().text().trim().to_owned();
    let has_favicon = files.contains_key("favicon.ico") || doc.select("link[rel~=icon]").exists();
    let base = Url::parse("http://site.invalid/").unwrap();
    let document_base = doc
        .select("base[href]")
        .attr("href")
        .and_then(|href| base.join(&href).ok())
        .unwrap_or_else(|| base.clone());
    let mut missing_assets = Vec::new();
    for (selector, attr) in [
        ("script[src]", "src"),
        ("link[rel~=stylesheet][href]", "href"),
    ] {
        for link in doc.select(selector).iter() {
            let Some(reference) = link.attr(attr) else {
                continue;
            };
            let Ok(url) = document_base.join(&reference) else {
                continue;
            };
            if url.origin() != base.origin() {
                continue;
            }
            let path = percent_decode_str(url.path().trim_start_matches('/')).decode_utf8_lossy();
            if !files.contains_key(path.as_ref()) {
                missing_assets.push(path.into_owned());
            }
        }
    }
    Ok(SiteInspection {
        title: (!title.is_empty()).then_some(title),
        has_favicon,
        file_count: files.len() as u64,
        total_bytes: files.values().sum(),
        missing_assets,
    })
}
