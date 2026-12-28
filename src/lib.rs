//! Mesin clone website OCTOPUS CLONER.
//!
//! Ditulis dari nol dengan Rust: crawl BFS satu host, unduh halaman +
//! aset (CSS/JS/gambar/font, termasuk aset dari host lain seperti CDN),
//! lalu tulis ulang link menjadi relatif supaya hasil clone bisa dibuka
//! offline. Menghormati robots.txt secara default dan memberi jeda antar
//! request supaya tidak membebani server tujuan.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use regex::Regex;
use scraper::{Html, Selector};
use url::Url;

const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;
const USER_AGENT: &str = "OctopusCloner/0.1 (+website cloner; hormati robots.txt)";

#[derive(Debug, Clone)]
pub struct CloneOptions {
    pub start_url: String,
    pub output_dir: PathBuf,
    /// Kedalaman mengikuti link halaman (0 = hanya halaman awal).
    pub max_depth: u32,
    /// Batas total file yang diunduh.
    pub max_files: usize,
    /// Jeda antar request dalam milidetik.
    pub delay_ms: u64,
    /// Ikut unduh aset dari host lain (CDN gambar/font/dll).
    pub include_external_assets: bool,
    /// Hormati robots.txt host tujuan.
    pub respect_robots: bool,
    /// Lanjutkan/update: pakai ulang file yang sudah ada di folder hasil
    /// bila server menyatakan tidak berubah (ETag/Last-Modified).
    pub update_existing: bool,
}

impl Default for CloneOptions {
    fn default() -> Self {
        Self {
            start_url: String::new(),
            output_dir: PathBuf::from("hasil-clone"),
            max_depth: 3,
            max_files: 500,
            delay_ms: 200,
            include_external_assets: true,
            respect_robots: true,
            update_existing: true,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CloneReport {
    pub start_url: String,
    pub output_root: PathBuf,
    pub index_file: Option<PathBuf>,
    pub pages: usize,
    pub assets: usize,
    pub total_bytes: u64,
    pub skipped_robots: usize,
    /// File yang dipakai ulang dari clone sebelumnya (tidak diunduh lagi).
    pub reused: usize,
    pub failures: Vec<String>,
    pub cancelled: bool,
}

#[derive(Debug, Clone)]
pub enum Progress {
    Log(String),
    Stats {
        done: usize,
        queued: usize,
        pages: usize,
        assets: usize,
        bytes: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Page,
    Asset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextKind {
    None,
    Html,
    Css,
    Js,
}

#[derive(Debug, Clone)]
struct Downloaded {
    local_rel: PathBuf,
    text_kind: TextKind,
    text: Option<String>,
}

struct QueueItem {
    url: Url,
    depth: u32,
    kind: Kind,
}

/// Catatan clone sebelumnya untuk fitur lanjutkan/update.
/// Disimpan di `_octopus-manifest.tsv` pada folder hasil dan diperbarui
/// setiap ada file selesai, jadi clone yang terputus bisa dilanjutkan.
#[derive(Debug, Clone)]
struct ManifestEntry {
    local_rel: PathBuf,
    text_kind: TextKind,
    kind: Kind,
    etag: String,
    last_modified: String,
    size: u64,
}

fn manifest_path(output_root: &Path) -> PathBuf {
    output_root.join("_octopus-manifest.tsv")
}

fn load_manifest(output_root: &Path) -> HashMap<String, ManifestEntry> {
    let mut map = HashMap::new();
    let Ok(text) = fs::read_to_string(manifest_path(output_root)) else {
        return map;
    };
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 7 {
            continue;
        }
        let text_kind = match f[2] {
            "html" => TextKind::Html,
            "css" => TextKind::Css,
            "js" => TextKind::Js,
            _ => TextKind::None,
        };
        let kind = if f[3] == "page" { Kind::Page } else { Kind::Asset };
        map.insert(
            f[0].to_string(),
            ManifestEntry {
                local_rel: f[1].split('/').collect(),
                text_kind,
                kind,
                etag: f[4].to_string(),
                last_modified: f[5].to_string(),
                size: f[6].parse().unwrap_or(0),
            },
        );
    }
    map
}

fn save_manifest(output_root: &Path, map: &HashMap<String, ManifestEntry>) {
    let mut lines: Vec<String> = map
        .iter()
        .map(|(url, e)| {
            let rel = e
                .local_rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let tk = match e.text_kind {
                TextKind::Html => "html",
                TextKind::Css => "css",
                TextKind::Js => "js",
                TextKind::None => "bin",
            };
            let kind = if e.kind == Kind::Page { "page" } else { "asset" };
            format!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}",
                url.replace('\t', "%09"),
                rel,
                tk,
                kind,
                e.etag.replace('\t', " "),
                e.last_modified.replace('\t', " "),
                e.size
            )
        })
        .collect();
    lines.sort();
    let _ = fs::write(manifest_path(output_root), lines.join("\n") + "\n");
}

pub fn normalize_url(input: &str) -> Result<Url, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("URL masih kosong".to_string());
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let mut url = Url::parse(&with_scheme).map_err(|e| format!("URL tidak valid: {e}"))?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return Err("Hanya URL http:// atau https:// yang didukung".to_string());
    }
    if url.host_str().is_none() {
        return Err("URL tidak punya host".to_string());
    }
    url.set_fragment(None);
    Ok(url)
}

fn url_key(url: &Url) -> String {
    let mut u = url.clone();
    u.set_fragment(None);
    u.to_string()
}

#[allow(clippy::too_many_arguments)]
fn enqueue_links(
    links: Vec<(Url, Kind)>,
    item_depth: u32,
    start_host: &str,
    opts: &CloneOptions,
    downloaded_len: usize,
    queue: &mut VecDeque<QueueItem>,
    visited: &mut HashSet<String>,
) {
    for (link, link_kind) in links {
        if link.scheme() != "http" && link.scheme() != "https" {
            continue;
        }
        let same_host = link.host_str() == Some(start_host);
        let next_depth = match link_kind {
            Kind::Page => {
                if !same_host || item_depth >= opts.max_depth {
                    continue;
                }
                item_depth + 1
            }
            Kind::Asset => {
                if !same_host && !opts.include_external_assets {
                    continue;
                }
                item_depth
            }
        };
        if downloaded_len + queue.len() >= opts.max_files {
            continue;
        }
        let link_key = url_key(&link);
        if visited.insert(link_key) {
            queue.push_back(QueueItem {
                url: link,
                depth: next_depth,
                kind: link_kind,
            });
        }
    }
}

pub fn clone_site(
    opts: &CloneOptions,
    progress: &mut dyn FnMut(Progress),
    cancel: &AtomicBool,
) -> Result<CloneReport, String> {
    let start = normalize_url(&opts.start_url)?;
    let start_host = start.host_str().unwrap_or_default().to_string();
    let output_root = opts.output_dir.clone();
    fs::create_dir_all(&output_root)
        .map_err(|e| format!("Tidak bisa membuat folder output: {e}"))?;

    let mut agent_builder = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(25))
        .redirects(10)
        .user_agent(USER_AGENT);
    // Hormati proxy dari environment (HTTPS_PROXY dll) bila ada,
    // kecuali host tujuan masuk daftar NO_PROXY / localhost.
    let no_proxy = std::env::var("NO_PROXY")
        .or_else(|_| std::env::var("no_proxy"))
        .unwrap_or_default();
    let bypass_proxy = start_host == "localhost"
        || start_host == "127.0.0.1"
        || no_proxy
            .split(',')
            .any(|h| h.trim().trim_start_matches('.') == start_host);
    for var in if bypass_proxy {
        &[][..]
    } else {
        &["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy", "HTTP_PROXY", "http_proxy"][..]
    } {
        if let Ok(proxy_url) = std::env::var(var) {
            if let Ok(proxy) = ureq::Proxy::new(&proxy_url) {
                agent_builder = agent_builder.proxy(proxy);
                progress(Progress::Log("Memakai proxy dari environment.".to_string()));
                break;
            }
        }
    }
    let agent = agent_builder.build();

    // --- robots.txt -------------------------------------------------------
    let mut robots_rules: Vec<(bool, String)> = Vec::new();
    if opts.respect_robots {
        if let Ok(robots_url) = start.join("/robots.txt") {
            if let Ok(resp) = agent.get(robots_url.as_str()).call() {
                if resp.status() == 200 {
                    if let Ok(text) = resp.into_string() {
                        robots_rules = parse_robots(&text);
                        if !robots_rules.is_empty() {
                            progress(Progress::Log(format!(
                                "robots.txt dibaca ({} aturan)",
                                robots_rules.len()
                            )));
                        }
                    }
                }
            }
        }
        if !robots_allowed(&robots_rules, start.path()) {
            return Err(format!(
                "robots.txt melarang clone halaman awal {}. \
                 Matikan opsi 'Hormati robots.txt' hanya untuk website milikmu sendiri.",
                start.path()
            ));
        }
    }

    let mut report = CloneReport {
        start_url: start.to_string(),
        output_root: output_root.clone(),
        ..Default::default()
    };

    let mut queue: VecDeque<QueueItem> = VecDeque::new();
    let mut visited: HashSet<String> = HashSet::new();
    let mut downloaded: HashMap<String, Downloaded> = HashMap::new();
    let mut local_owner: HashMap<PathBuf, String> = HashMap::new();
    // Fitur lanjutkan/update: catatan clone sebelumnya di folder yang sama.
    let mut manifest: HashMap<String, ManifestEntry> = if opts.update_existing {
        load_manifest(&output_root)
    } else {
        HashMap::new()
    };
    if opts.update_existing && !manifest.is_empty() {
        progress(Progress::Log(format!(
            "Mode lanjutkan/update: {} file dari clone sebelumnya akan diperiksa, yang tidak berubah tidak diunduh lagi.",
            manifest.len()
        )));
    }

    let start_key = url_key(&start);
    visited.insert(start_key.clone());
    queue.push_back(QueueItem {
        url: start.clone(),
        depth: 0,
        kind: Kind::Page,
    });
    let mut final_start_key: Option<String> = None;
    let mut first_request = true;

    progress(Progress::Log(format!("Mulai clone {start}")));
    progress(Progress::Log(format!(
        "Output: {} | kedalaman {} | maks {} file",
        output_root.display(),
        opts.max_depth,
        opts.max_files
    )));

    while let Some(item) = queue.pop_front() {
        if cancel.load(Ordering::Relaxed) {
            report.cancelled = true;
            progress(Progress::Log("Dibatalkan oleh pengguna.".to_string()));
            break;
        }
        if downloaded.len() >= opts.max_files {
            progress(Progress::Log(format!(
                "Batas {} file tercapai, berhenti.",
                opts.max_files
            )));
            break;
        }
        let key = url_key(&item.url);
        if downloaded.contains_key(&key) {
            continue;
        }
        if opts.respect_robots
            && item.url.host_str() == Some(start_host.as_str())
            && !robots_allowed(&robots_rules, item.url.path())
        {
            report.skipped_robots += 1;
            continue;
        }
        if !item.url.username().is_empty() || item.url.password().is_some() {
            continue;
        }

        if !first_request && opts.delay_ms > 0 {
            std::thread::sleep(Duration::from_millis(opts.delay_ms));
        }
        first_request = false;

        // Lanjutkan/update: bila file ini sudah ada dari clone sebelumnya,
        // tanya server apakah berubah (ETag/Last-Modified).
        let cached: Option<ManifestEntry> = if opts.update_existing {
            manifest
                .get(&key)
                .filter(|e| output_root.join(&e.local_rel).exists())
                .cloned()
        } else {
            None
        };
        let mut request = agent.get(item.url.as_str());
        if let Some(entry) = &cached {
            if !entry.etag.is_empty() {
                request = request.set("If-None-Match", &entry.etag);
            }
            if !entry.last_modified.is_empty() {
                request = request.set("If-Modified-Since", &entry.last_modified);
            }
        }
        let resp = match request.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(code, _)) => {
                report
                    .failures
                    .push(format!("HTTP {code} {}", item.url));
                progress(Progress::Log(format!("GAGAL HTTP {code} {}", item.url)));
                continue;
            }
            Err(e) => {
                report.failures.push(format!("{e} {}", item.url));
                progress(Progress::Log(format!("GAGAL {e} {}", item.url)));
                continue;
            }
        };

        // Server menyatakan tidak berubah: pakai ulang file lokal.
        if resp.status() == 304 {
            if let Some(entry) = cached.clone() {
                let local_path = output_root.join(&entry.local_rel);
                let text = if entry.text_kind != TextKind::None {
                    let cache_path = output_root
                        .join("_octopus-cache")
                        .join(&entry.local_rel);
                    fs::read_to_string(&cache_path)
                        .or_else(|_| fs::read_to_string(&local_path))
                        .ok()
                } else {
                    None
                };
                if entry.text_kind == TextKind::None || text.is_some() {
                    report.reused += 1;
                    match entry.kind {
                        Kind::Page => report.pages += 1,
                        Kind::Asset => report.assets += 1,
                    }
                    local_owner.insert(entry.local_rel.clone(), key.clone());
                    progress(Progress::Log(format!(
                        "[{}] TIDAK BERUBAH, pakai ulang {}",
                        downloaded.len() + 1,
                        entry.local_rel.display()
                    )));
                    let links: Vec<(Url, Kind)> = match (entry.text_kind, &text) {
                        (TextKind::Html, Some(t)) => extract_html_links(t, &item.url),
                        (TextKind::Css, Some(t)) => extract_css_links(t, &item.url),
                        (TextKind::Js, Some(t)) => extract_js_links(t, &item.url),
                        _ => Vec::new(),
                    };
                    downloaded.insert(
                        key.clone(),
                        Downloaded {
                            local_rel: entry.local_rel.clone(),
                            text_kind: entry.text_kind,
                            text,
                        },
                    );
                    if key == start_key {
                        final_start_key = Some(key.clone());
                    }
                    enqueue_links(
                        links,
                        item.depth,
                        &start_host,
                        opts,
                        downloaded.len(),
                        &mut queue,
                        &mut visited,
                    );
                    progress(Progress::Stats {
                        done: downloaded.len(),
                        queued: queue.len(),
                        pages: report.pages,
                        assets: report.assets,
                        bytes: report.total_bytes,
                    });
                    continue;
                }
            }
        }

        let final_url = Url::parse(resp.get_url()).unwrap_or_else(|_| item.url.clone());
        let final_key = url_key(&final_url);
        visited.insert(final_key.clone());
        let content_type = resp
            .header("content-type")
            .unwrap_or("")
            .to_ascii_lowercase();
        let etag = resp.header("etag").unwrap_or("").to_string();
        let last_modified = resp.header("last-modified").unwrap_or("").to_string();

        let text_kind = detect_text_kind(&final_url, &content_type, item.kind);
        let effective_kind = if text_kind == TextKind::Html {
            Kind::Page
        } else {
            item.kind
        };

        let mut local_rel = local_path_for(&final_url, &content_type, effective_kind);
        // Hindari tabrakan nama file dari URL berbeda.
        let mut suffix = 2;
        while let Some(owner) = local_owner.get(&local_rel) {
            if owner == &final_key {
                break;
            }
            local_rel = add_suffix(&local_path_for(&final_url, &content_type, effective_kind), suffix);
            suffix += 1;
        }
        local_owner.insert(local_rel.clone(), final_key.clone());

        let mut buf: Vec<u8> = Vec::new();
        let read_result = resp
            .into_reader()
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut buf);
        if let Err(e) = read_result {
            report.failures.push(format!("Baca gagal {e} {}", item.url));
            continue;
        }
        if buf.len() as u64 > MAX_FILE_BYTES {
            report.failures.push(format!(
                "File terlalu besar (>32 MB), dilewati: {}",
                item.url
            ));
            progress(Progress::Log(format!("LEWATI terlalu besar {}", item.url)));
            continue;
        }

        report.total_bytes += buf.len() as u64;
        match effective_kind {
            Kind::Page => report.pages += 1,
            Kind::Asset => report.assets += 1,
        }

        let text = if text_kind != TextKind::None {
            // Tulis versi mentah sekarang juga (bukan hanya di akhir),
            // supaya clone yang terputus bisa dilanjutkan. Salinan mentah
            // di _octopus-cache dipakai untuk ekstraksi link saat update,
            // karena file hasil akhir link-nya sudah ditulis ulang.
            let dest = output_root.join(&local_rel);
            if let Some(parent) = dest.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(&dest, &buf);
            let cache_dest = output_root.join("_octopus-cache").join(&local_rel);
            if let Some(parent) = cache_dest.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(&cache_dest, &buf);
            Some(String::from_utf8_lossy(&buf).into_owned())
        } else {
            let dest = output_root.join(&local_rel);
            if let Some(parent) = dest.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Err(e) = fs::write(&dest, &buf) {
                report
                    .failures
                    .push(format!("Tulis gagal {e} {}", dest.display()));
            }
            None
        };

        progress(Progress::Log(format!(
            "[{}] {} -> {} ({} KB)",
            downloaded.len() + 1,
            final_url,
            local_rel.display(),
            buf.len() / 1024
        )));

        // Ekstrak link sebelum text dipindah ke map.
        let links: Vec<(Url, Kind)> = match (text_kind, &text) {
            (TextKind::Html, Some(t)) => extract_html_links(t, &final_url),
            (TextKind::Css, Some(t)) => extract_css_links(t, &final_url),
            (TextKind::Js, Some(t)) => extract_js_links(t, &final_url),
            _ => Vec::new(),
        };

        let entry = Downloaded {
            local_rel,
            text_kind,
            text,
        };
        downloaded.insert(final_key.clone(), entry.clone());
        if key != final_key {
            downloaded.insert(key.clone(), entry.clone());
        }
        // Catat ke manifest dan simpan segera, supaya terputus pun
        // clone berikutnya bisa melanjutkan dari file yang sudah ada.
        manifest.insert(
            final_key.clone(),
            ManifestEntry {
                local_rel: entry.local_rel.clone(),
                text_kind,
                kind: effective_kind,
                etag,
                last_modified,
                size: buf.len() as u64,
            },
        );
        if key != final_key {
            let alias = manifest.get(&final_key).cloned();
            if let Some(alias) = alias {
                manifest.insert(key.clone(), alias);
            }
        }
        save_manifest(&output_root, &manifest);
        if key == start_key {
            final_start_key = Some(final_key.clone());
        }

        enqueue_links(
            links,
            item.depth,
            &start_host,
            opts,
            downloaded.len(),
            &mut queue,
            &mut visited,
        );

        progress(Progress::Stats {
            done: downloaded.len(),
            queued: queue.len(),
            pages: report.pages,
            assets: report.assets,
            bytes: report.total_bytes,
        });
    }

    // --- Tulis ulang link di file teks ------------------------------------
    let mut written: HashSet<PathBuf> = HashSet::new();
    for (key, entry) in &downloaded {
        if !written.insert(entry.local_rel.clone()) {
            continue;
        }
        let Some(text) = &entry.text else { continue };
        let Ok(base) = Url::parse(key) else { continue };
        let rewritten = match entry.text_kind {
            TextKind::Html => rewrite_html(text, &base, &entry.local_rel, &downloaded),
            TextKind::Css => rewrite_css(text, &base, &entry.local_rel, &downloaded),
            TextKind::Js => rewrite_js(text, &base, &entry.local_rel, &downloaded),
            TextKind::None => text.clone(),
        };
        let dest = output_root.join(&entry.local_rel);
        if let Some(parent) = dest.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Err(e) = fs::write(&dest, rewritten) {
            report
                .failures
                .push(format!("Tulis gagal {e} {}", dest.display()));
        }
    }

    let index_key = final_start_key.unwrap_or(start_key);
    report.index_file = downloaded
        .get(&index_key)
        .map(|e| output_root.join(&e.local_rel));

    // --- Laporan ------------------------------------------------------------
    let report_text = format!(
        "OCTOPUS CLONER - laporan clone\n\
         URL awal   : {}\n\
         Halaman    : {}\n\
         Aset       : {}\n\
         Total      : {:.2} MB\n\
         Dilewati robots.txt: {}\n\
         Dipakai ulang (tidak berubah): {}\n\
         Gagal      : {}\n{}\n",
        report.start_url,
        report.pages,
        report.assets,
        report.total_bytes as f64 / 1_048_576.0,
        report.skipped_robots,
        report.reused,
        report.failures.len(),
        report
            .failures
            .iter()
            .map(|f| format!("  - {f}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let _ = fs::write(output_root.join("_octopus-report.txt"), report_text);

    progress(Progress::Log(format!(
        "Selesai: {} halaman, {} aset, {:.2} MB, {} dipakai ulang, {} gagal.",
        report.pages,
        report.assets,
        report.total_bytes as f64 / 1_048_576.0,
        report.reused,
        report.failures.len()
    )));
    Ok(report)
}

// ---------------------------------------------------------------------------
// Pemetaan URL -> path lokal
// ---------------------------------------------------------------------------

fn detect_text_kind(url: &Url, content_type: &str, kind: Kind) -> TextKind {
    let path = url.path().to_ascii_lowercase();
    if content_type.contains("text/html")
        || path.ends_with(".html")
        || path.ends_with(".htm")
        || (kind == Kind::Page && !path.contains('.'))
    {
        TextKind::Html
    } else if content_type.contains("text/css") || path.ends_with(".css") {
        TextKind::Css
    } else if content_type.contains("javascript")
        || path.ends_with(".js")
        || path.ends_with(".mjs")
    {
        TextKind::Js
    } else {
        TextKind::None
    }
}

fn extension_for_content_type(content_type: &str) -> Option<&'static str> {
    let ct = content_type.split(';').next().unwrap_or("").trim();
    Some(match ct {
        "text/html" => "html",
        "text/css" => "css",
        "text/javascript" | "application/javascript" => "js",
        "application/json" => "json",
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/svg+xml" => "svg",
        "image/webp" => "webp",
        "image/avif" => "avif",
        "image/x-icon" | "image/vnd.microsoft.icon" => "ico",
        "font/woff2" => "woff2",
        "font/woff" => "woff",
        "font/ttf" => "ttf",
        "application/pdf" => "pdf",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "audio/mpeg" => "mp3",
        _ => return None,
    })
}

fn sanitize_segment(raw: &str) -> String {
    let decoded = percent_encoding::percent_decode_str(raw).decode_utf8_lossy();
    let mut s: String = decoded
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    s = s.trim_end_matches(['.', ' ']).to_string();
    if s.is_empty() || s == "." || s == ".." {
        return "_".to_string();
    }
    // Nama terlarang di Windows.
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    ) {
        s.push('_');
    }
    if s.chars().count() > 140 {
        s = s.chars().take(140).collect();
    }
    s
}

fn local_path_for(url: &Url, content_type: &str, kind: Kind) -> PathBuf {
    let host = url.host_str().unwrap_or("site");
    let host_dir = match url.port() {
        Some(port) => format!("{host}_{port}"),
        None => host.to_string(),
    };
    let mut path = PathBuf::from(sanitize_segment(&host_dir));

    let segments: Vec<&str> = url
        .path_segments()
        .map(|s| s.collect())
        .unwrap_or_default();
    let (dirs, file_part): (&[&str], Option<&str>) = match segments.last() {
        None => (&[], None),
        Some(last) if last.is_empty() => (&segments[..segments.len() - 1], None),
        Some(last) => (&segments[..segments.len() - 1], Some(last)),
    };
    for dir in dirs {
        if !dir.is_empty() {
            path.push(sanitize_segment(dir));
        }
    }

    let mut filename = match file_part {
        None => "index.html".to_string(),
        Some(name) => {
            let clean = sanitize_segment(name);
            if clean.contains('.') {
                clean
            } else {
                let ext = extension_for_content_type(content_type).unwrap_or(match kind {
                    Kind::Page => "html",
                    Kind::Asset => "bin",
                });
                format!("{clean}.{ext}")
            }
        }
    };

    if let Some(query) = url.query() {
        if !query.is_empty() {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            query.hash(&mut hasher);
            let hash = format!("{:08x}", hasher.finish() as u32);
            filename = match filename.rsplit_once('.') {
                Some((stem, ext)) => format!("{stem}_q{hash}.{ext}"),
                None => format!("{filename}_q{hash}"),
            };
        }
    }
    path.push(filename);
    path
}

fn add_suffix(path: &Path, n: usize) -> PathBuf {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let name = match path.extension() {
        Some(ext) => format!("{stem}_{n}.{}", ext.to_string_lossy()),
        None => format!("{stem}_{n}"),
    };
    path.with_file_name(name)
}

/// Path relatif dari file `from_rel` ke file `to_rel` (keduanya relatif
/// terhadap root output), dengan '/' sebagai pemisah untuk URL.
fn relative_link(from_rel: &Path, to_rel: &Path) -> String {
    let from_dir: Vec<String> = from_rel
        .parent()
        .map(|p| {
            p.components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    let to_parts: Vec<String> = to_rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let mut common = 0;
    while common < from_dir.len()
        && common < to_parts.len()
        && from_dir[common] == to_parts[common]
    {
        common += 1;
    }
    let mut parts: Vec<String> = vec!["..".to_string(); from_dir.len() - common];
    parts.extend(to_parts[common..].iter().cloned());
    let joined = parts.join("/");
    joined
        .replace(' ', "%20")
        .replace('#', "%23")
        .replace('?', "%3F")
        .replace('"', "%22")
        .replace('\'', "%27")
}

// ---------------------------------------------------------------------------
// Ekstraksi link
// ---------------------------------------------------------------------------

fn resolve(base: &Url, raw: &str) -> Option<Url> {
    let raw = raw.trim();
    if raw.is_empty()
        || raw.starts_with('#')
        || raw.starts_with("data:")
        || raw.starts_with("mailto:")
        || raw.starts_with("tel:")
        || raw.starts_with("javascript:")
        || raw.starts_with("blob:")
    {
        return None;
    }
    let mut url = base.join(raw).ok()?;
    url.set_fragment(None);
    Some(url)
}

fn parse_srcset(srcset: &str) -> Vec<String> {
    srcset
        .split(',')
        .filter_map(|entry| entry.trim().split_whitespace().next().map(|s| s.to_string()))
        .filter(|s| !s.starts_with("data:"))
        .collect()
}

fn extract_html_links(html: &str, base: &Url) -> Vec<(Url, Kind)> {
    let doc = Html::parse_document(html);
    let mut assets: Vec<(Url, Kind)> = Vec::new();
    let mut pages: Vec<(Url, Kind)> = Vec::new();

    let asset_selectors: &[(&str, &str)] = &[
        ("img[src]", "src"),
        ("script[src]", "src"),
        ("source[src]", "src"),
        ("video[src]", "src"),
        ("audio[src]", "src"),
        ("embed[src]", "src"),
        ("input[src]", "src"),
        ("track[src]", "src"),
        ("video[poster]", "poster"),
    ];
    for (sel, attr) in asset_selectors {
        if let Ok(selector) = Selector::parse(sel) {
            for el in doc.select(&selector) {
                if let Some(raw) = el.value().attr(attr) {
                    if let Some(url) = resolve(base, raw) {
                        assets.push((url, Kind::Asset));
                    }
                }
            }
        }
    }
    // <link> hanya untuk stylesheet/icon/manifest/preload.
    if let Ok(selector) = Selector::parse("link[href]") {
        for el in doc.select(&selector) {
            let rel = el.value().attr("rel").unwrap_or("").to_ascii_lowercase();
            if rel.contains("stylesheet")
                || rel.contains("icon")
                || rel.contains("manifest")
                || rel.contains("preload")
                || rel.contains("modulepreload")
            {
                if let Some(raw) = el.value().attr("href") {
                    if let Some(url) = resolve(base, raw) {
                        assets.push((url, Kind::Asset));
                    }
                }
            }
        }
    }
    for sel in ["img[srcset]", "source[srcset]"] {
        if let Ok(selector) = Selector::parse(sel) {
            for el in doc.select(&selector) {
                if let Some(srcset) = el.value().attr("srcset") {
                    for raw in parse_srcset(srcset) {
                        if let Some(url) = resolve(base, &raw) {
                            assets.push((url, Kind::Asset));
                        }
                    }
                }
            }
        }
    }
    if let Ok(selector) = Selector::parse("meta[content]") {
        for el in doc.select(&selector) {
            let key = el
                .value()
                .attr("property")
                .or_else(|| el.value().attr("name"))
                .unwrap_or("");
            if key.contains("image") {
                if let Some(raw) = el.value().attr("content") {
                    if let Some(url) = resolve(base, raw) {
                        assets.push((url, Kind::Asset));
                    }
                }
            }
        }
    }
    // CSS di <style> dan atribut style="...".
    if let Ok(selector) = Selector::parse("style") {
        for el in doc.select(&selector) {
            let css: String = el.text().collect();
            assets.extend(extract_css_links(&css, base));
        }
    }
    if let Ok(selector) = Selector::parse("[style]") {
        for el in doc.select(&selector) {
            if let Some(style) = el.value().attr("style") {
                assets.extend(extract_css_links(style, base));
            }
        }
    }
    // Link halaman.
    for sel in ["a[href]", "iframe[src]"] {
        let attr = if sel.starts_with('a') { "href" } else { "src" };
        if let Ok(selector) = Selector::parse(sel) {
            for el in doc.select(&selector) {
                if let Some(raw) = el.value().attr(attr) {
                    if let Some(url) = resolve(base, raw) {
                        pages.push((url, Kind::Page));
                    }
                }
            }
        }
    }
    assets.extend(pages);
    assets
}

fn css_url_regex() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?i)url\(\s*["']?([^'")\s]+)["']?\s*\)"#).unwrap())
}

fn css_import_regex() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?i)@import\s+["']([^"']+)["']"#).unwrap())
}

fn extract_css_links(css: &str, base: &Url) -> Vec<(Url, Kind)> {
    let mut out = Vec::new();
    for cap in css_url_regex().captures_iter(css) {
        if let Some(url) = resolve(base, &cap[1]) {
            out.push((url, Kind::Asset));
        }
    }
    for cap in css_import_regex().captures_iter(css) {
        if let Some(url) = resolve(base, &cap[1]) {
            out.push((url, Kind::Asset));
        }
    }
    out
}

fn extract_js_links(js: &str, base: &Url) -> Vec<(Url, Kind)> {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(
            r#"["']((?:\./|\../|/)[^"'\s]+?\.(?:js|mjs|json|css|woff2?|ttf|png|jpe?g|gif|svg|webp|avif|mp4|webm)(?:\?[^"']*)?)["']"#,
        )
        .unwrap()
    });
    let mut out = Vec::new();
    for cap in re.captures_iter(js) {
        if let Some(url) = resolve(base, &cap[1]) {
            out.push((url, Kind::Asset));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Penulisan ulang link
// ---------------------------------------------------------------------------

fn mapped_link(
    base: &Url,
    raw: &str,
    from_rel: &Path,
    downloaded: &HashMap<String, Downloaded>,
) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.starts_with('#') {
        return None;
    }
    let joined = base.join(raw).ok()?;
    let fragment = joined.fragment().map(|f| format!("#{f}")).unwrap_or_default();
    let key = url_key(&joined);
    let entry = downloaded.get(&key)?;
    Some(format!(
        "{}{}",
        relative_link(from_rel, &entry.local_rel),
        fragment
    ))
}

fn rewrite_html(
    html: &str,
    base: &Url,
    from_rel: &Path,
    downloaded: &HashMap<String, Downloaded>,
) -> String {
    static ATTR_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let attr_re = ATTR_RE.get_or_init(|| {
        Regex::new(r#"(?i)\b(href|src|poster|data-src|action)(\s*=\s*)["'](.*?)["']"#).unwrap()
    });
    let step1 = attr_re.replace_all(html, |caps: &regex::Captures| {
        match mapped_link(base, &caps[3], from_rel, downloaded) {
            Some(new) => format!("{}{}\"{}\"", &caps[1], &caps[2], new),
            None => caps[0].to_string(),
        }
    });

    static SRCSET_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let srcset_re = SRCSET_RE
        .get_or_init(|| Regex::new(r#"(?i)\b(srcset)(\s*=\s*)["'](.*?)["']"#).unwrap());
    let step2 = srcset_re.replace_all(&step1, |caps: &regex::Captures| {
        let rewritten: Vec<String> = caps[3]
            .split(',')
            .map(|entry| {
                let mut parts = entry.trim().splitn(2, char::is_whitespace);
                let raw = parts.next().unwrap_or("");
                let descriptor = parts.next().unwrap_or("").trim();
                let url = mapped_link(base, raw, from_rel, downloaded)
                    .unwrap_or_else(|| raw.to_string());
                if descriptor.is_empty() {
                    url
                } else {
                    format!("{url} {descriptor}")
                }
            })
            .collect();
        format!("{}{}\"{}\"", &caps[1], &caps[2], rewritten.join(", "))
    });

    rewrite_css(&step2, base, from_rel, downloaded)
}

fn rewrite_css(
    css: &str,
    base: &Url,
    from_rel: &Path,
    downloaded: &HashMap<String, Downloaded>,
) -> String {
    let step1 = css_url_regex().replace_all(css, |caps: &regex::Captures| {
        match mapped_link(base, &caps[1], from_rel, downloaded) {
            Some(new) => format!("url(\"{new}\")"),
            None => caps[0].to_string(),
        }
    });
    css_import_regex()
        .replace_all(&step1, |caps: &regex::Captures| {
            match mapped_link(base, &caps[1], from_rel, downloaded) {
                Some(new) => format!("@import \"{new}\""),
                None => caps[0].to_string(),
            }
        })
        .into_owned()
}

fn rewrite_js(
    js: &str,
    base: &Url,
    from_rel: &Path,
    downloaded: &HashMap<String, Downloaded>,
) -> String {
    static ABS_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let abs_re =
        ABS_RE.get_or_init(|| Regex::new(r#"https?://[^\s"'`<>\\)]+"#).unwrap());
    let step1 = abs_re.replace_all(js, |caps: &regex::Captures| {
        let raw = caps[0].trim_end_matches(['.', ',', ';']);
        let trailing = &caps[0][raw.len()..];
        match mapped_link(base, raw, from_rel, downloaded) {
            Some(new) => format!("{new}{trailing}"),
            None => caps[0].to_string(),
        }
    });

    static ROOT_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let root_re = ROOT_RE.get_or_init(|| {
        Regex::new(
            r#"["'](/[^"']+?\.(?:js|mjs|css|json|png|jpe?g|gif|svg|webp|woff2?|ttf|mp4|webm)(?:\?[^"']*)?)["']"#,
        )
        .unwrap()
    });
    root_re
        .replace_all(&step1, |caps: &regex::Captures| {
            match mapped_link(base, &caps[1], from_rel, downloaded) {
                Some(new) => format!("\"{new}\""),
                None => caps[0].to_string(),
            }
        })
        .into_owned()
}

// ---------------------------------------------------------------------------
// robots.txt
// ---------------------------------------------------------------------------

fn parse_robots(text: &str) -> Vec<(bool, String)> {
    let mut rules = Vec::new();
    let mut agents: Vec<String> = Vec::new();
    let mut last_was_rule = false;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let Some((field, value)) = line.split_once(':') else {
            continue;
        };
        let field = field.trim().to_ascii_lowercase();
        let value = value.trim().to_string();
        match field.as_str() {
            "user-agent" => {
                if last_was_rule {
                    agents.clear();
                }
                agents.push(value.to_ascii_lowercase());
                last_was_rule = false;
            }
            "disallow" | "allow" => {
                last_was_rule = true;
                let relevant = agents
                    .iter()
                    .any(|a| a == "*" || a.contains("octopuscloner"));
                if relevant && !value.is_empty() {
                    rules.push((field == "allow", value));
                }
            }
            _ => {}
        }
    }
    rules
}

fn robots_allowed(rules: &[(bool, String)], path: &str) -> bool {
    let mut best_len: Option<usize> = None;
    let mut allowed = true;
    for (is_allow, pattern) in rules {
        let prefix = pattern.split('*').next().unwrap_or("");
        let matches = if pattern.ends_with('$') && !pattern.contains('*') {
            path == pattern.trim_end_matches('$')
        } else {
            path.starts_with(prefix)
        };
        if matches {
            let len = pattern.len();
            match best_len {
                None => {
                    best_len = Some(len);
                    allowed = *is_allow;
                }
                Some(best) if len > best || (len == best && *is_allow) => {
                    best_len = Some(len);
                    allowed = *is_allow;
                }
                _ => {}
            }
        }
    }
    allowed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_mapping() {
        let url = Url::parse("https://example.com/about").unwrap();
        assert_eq!(
            local_path_for(&url, "text/html", Kind::Page),
            PathBuf::from("example.com/about.html")
        );
        let url = Url::parse("https://cdn.example.com/img/logo.png?v=2").unwrap();
        let p = local_path_for(&url, "image/png", Kind::Asset);
        assert!(p.to_string_lossy().contains("logo_q"));
        assert!(p.to_string_lossy().ends_with(".png"));
    }

    #[test]
    fn relative_links() {
        assert_eq!(
            relative_link(
                Path::new("example.com/blog/post.html"),
                Path::new("example.com/assets/style.css")
            ),
            "../assets/style.css"
        );
        assert_eq!(
            relative_link(
                Path::new("example.com/index.html"),
                Path::new("cdn.example.com/logo.png")
            ),
            "../cdn.example.com/logo.png"
        );
    }

    #[test]
    fn rewrite_links_offline() {
        let mut map = HashMap::new();
        map.insert(
            "https://example.com/assets/style.css".to_string(),
            Downloaded {
                local_rel: PathBuf::from("example.com/assets/style.css"),
                text_kind: TextKind::Css,
                text: None,
            },
        );
        map.insert(
            "https://example.com/about.html".to_string(),
            Downloaded {
                local_rel: PathBuf::from("example.com/about.html"),
                text_kind: TextKind::Html,
                text: None,
            },
        );
        let base = Url::parse("https://example.com/index.html").unwrap();
        let html = rewrite_html(
            r#"<link href="/assets/style.css"><a href='about.html'>x</a>"#,
            &base,
            Path::new("example.com/index.html"),
            &map,
        );
        assert!(html.contains(r#"href="assets/style.css""#), "{html}");
        assert!(html.contains(r#"href="about.html""#), "{html}");
        let css = rewrite_css(
            r#"body{background:url("/assets/style.css")}"#,
            &base,
            Path::new("example.com/index.html"),
            &map,
        );
        assert!(css.contains(r#"url("assets/style.css")"#), "{css}");
    }

    #[test]
    fn robots_rules() {
        let rules = parse_robots("User-agent: *\nDisallow: /admin/\nAllow: /admin/public/\n");
        assert!(!robots_allowed(&rules, "/admin/secret"));
        assert!(robots_allowed(&rules, "/admin/public/page"));
        assert!(robots_allowed(&rules, "/blog"));
    }
}
