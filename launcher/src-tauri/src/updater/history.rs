//! Release selection is repeated at install time. The UI supplies a tag, never URLs.
use super::*;
use quick_xml::{Reader, events::Event};
use regex::Regex;
use serde::de::DeserializeOwned;
use std::sync::OnceLock;

// The public KOELSCH line starts at v0.0.1-beta, the first release with the shared launcher/core build stamp.
const FIRST_PAIRED_BUILD: &str = "0.0.1-beta";

// Release tags are canonical SemVer with a leading `v`, including beta channel
// tags such as `v0.0.2-beta`. Reject path separators and non-canonical spellings
// before a tag reaches a release-host URL.
fn release_tag(tag: &str) -> Option<SemVer> {
    let version = parse_semver(tag)?;
    let mut canonical = format!("v{}.{}.{}", version.major, version.minor, version.patch);
    if !version.pre.is_empty() {
        let prerelease_ok = version.pre.split('.').all(|part| {
            !part.is_empty()
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && !(part.len() > 1
                    && part.starts_with('0')
                    && part.bytes().all(|b| b.is_ascii_digit()))
        });
        if !prerelease_ok {
            return None;
        }
        canonical.push('-');
        canonical.push_str(&version.pre);
    }
    (tag == canonical).then_some(version)
}

fn published_version(tag: &str, draft: bool, prerelease: bool) -> Option<SemVer> {
    let version = release_tag(tag)?;
    (!draft && !(prerelease && version.pre.is_empty())).then_some(version)
}

fn rollback_before(tag: &str, current: &str) -> Result<SemVer> {
    let version = release_tag(tag).context("Choose a release tag such as v0.0.2-beta")?;
    ensure!(
        version >= parse_semver(FIRST_PAIRED_BUILD).unwrap()
            && version < parse_semver(current).context("Invalid launcher version")?,
        "Choose an older KOELSCH release from v{FIRST_PAIRED_BUILD} onward"
    );
    Ok(version)
}

fn rollback_version(tag: &str) -> Result<SemVer> {
    rollback_before(tag, CURRENT_VERSION)
}

pub(super) fn response_text(response: reqwest::blocking::Response, limit: u64) -> Result<String> {
    ensure!(
        allowed_update_url(response.url().as_str()),
        "Unexpected release host"
    );
    let mut text = String::new();
    response.take(limit + 1).read_to_string(&mut text)?;
    ensure!(
        text.len() as u64 <= limit,
        "Release response exceeds size limit"
    );
    Ok(text)
}

/// User-facing text for a release host status that is not a success. A
/// repository with no published release answers `/latest` with 404, which
/// must read as an empty publication state rather than a raw HTTP error.
fn status_message(name: &str, status: reqwest::StatusCode, suffix: &str) -> String {
    let code = status.as_u16();
    if matches!(code, 404 | 410) {
        if let Some(tag) = suffix.strip_prefix("/tags/") {
            return format!("Release {tag} is not available on {name}.");
        }
        return format!("The KOELSCH release list is not available on {name}.");
    }
    if matches!(code, 403 | 429) {
        return format!("{name} refused the release check (HTTP {code}). Try again later.");
    }
    format!("{name} returned HTTP {status}")
}

fn fetch<T: DeserializeOwned>(source: Source, suffix: &str) -> Result<T> {
    let client = http_client(Duration::from_secs(20))?;
    let request = client
        .get(format!("{}{suffix}", source.api()))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    let name = source.name();
    let response = request
        .send()
        .with_context(|| format!("Checking {name} for releases"))?;
    let status = response.status();
    if !status.is_success() {
        bail!("{}", status_message(name, status, suffix));
    }
    serde_json::from_str(&response_text(response, 8 * 1024 * 1024)?)
        .with_context(|| format!("Parsing {name} release metadata"))
}

fn assemble_info(
    source: Source,
    tag: &str,
    release_name: String,
    notes: String,
    asset_url: String,
    asset_size: Option<u64>,
    checksums_url: String,
) -> UpdateInfo {
    let page = source.page();
    let latest_version = tag[1..].to_owned();
    UpdateInfo {
        current_version: CURRENT_VERSION.to_owned(),
        update_available: is_newer(CURRENT_VERSION, &latest_version),
        latest_version,
        release_name: if release_name.trim().is_empty() {
            tag.to_owned()
        } else {
            release_name
        },
        release_url: format!("{page}/tag/{tag}"),
        notes,
        asset_url: Some(asset_url),
        asset_size,
        checksums_url: Some(checksums_url),
        source: source.name().to_owned(),
    }
}

fn info(source: Source, release: GitHubRelease, requested: Option<&str>) -> Result<UpdateInfo> {
    let tag = release.tag_name.as_str();
    published_version(tag, release.draft, release.prerelease)
        .context("Expected a published release")?;
    if let Some(expected) = requested {
        ensure!(
            tag == expected,
            "Requested {expected}, but {} returned {tag}",
            source.name()
        );
    }
    let page = source.page();
    let release_url = format!("{page}/tag/{tag}");
    ensure!(release.html_url == release_url, "Unexpected release page");
    let asset = |name: &str| -> Result<&GitHubAsset> {
        let mut matches = release
            .assets
            .iter()
            .filter(|a| a.name.eq_ignore_ascii_case(name));
        let file = matches
            .next()
            .with_context(|| format!("{tag} is missing {name}"))?;
        ensure!(
            matches.next().is_none() && file.name == name,
            "Ambiguous release asset {name}"
        );
        ensure!(
            file.browser_download_url == format!("{page}/download/{tag}/{name}"),
            "Unexpected {name} URL for {tag}"
        );
        Ok(file)
    };
    let zip = asset(ASSET_NAME)?;
    let sums = asset(CHECKSUMS_NAME)?;
    ensure!(
        (1..=MAX_RELEASE_ZIP).contains(&zip.size) && (1..=65536).contains(&sums.size),
        "Invalid release asset size"
    );
    Ok(assemble_info(
        source,
        tag,
        release.name.unwrap_or_default(),
        release.body.unwrap_or_default(),
        zip.browser_download_url.clone(),
        Some(zip.size),
        sums.browser_download_url.clone(),
    ))
}

fn latest_release(releases: Vec<GitHubRelease>) -> Option<GitHubRelease> {
    releases
        .into_iter()
        .filter_map(|release| {
            let version = published_version(&release.tag_name, release.draft, release.prerelease)?;
            Some((version, release))
        })
        .max_by(|left, right| left.0.cmp(&right.0))
        .map(|(_, release)| release)
}

// The unauthenticated GitHub API allows only 60 requests per hour per public
// IP address. When it returns 403 or 429, read the public release feed instead.
// Asset URLs are deterministic for this repository and the checksum still
// authenticates every download.
#[derive(Clone, Debug)]
struct WebRelease {
    tag: String,
    title: Option<String>,
    notes: String,
}

fn decode_numeric_entities(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find("&#") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find(';') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let code = &after[..end];
        let parsed = if let Some(hex) = code.strip_prefix('x').or_else(|| code.strip_prefix('X')) {
            u32::from_str_radix(hex, 16).ok()
        } else {
            code.parse::<u32>().ok()
        };
        match parsed.and_then(char::from_u32) {
            Some(ch) => {
                out.push(ch);
                rest = &after[end + 1..];
            }
            None => {
                out.push_str("&#");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn decode_entities(value: &str) -> String {
    let decoded = value
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&mdash;", "\u{2014}")
        .replace("&ndash;", "\u{2013}")
        .replace("&hellip;", "\u{2026}")
        .replace("&lsquo;", "\u{2018}")
        .replace("&rsquo;", "\u{2019}")
        .replace("&ldquo;", "\u{201c}")
        .replace("&rdquo;", "\u{201d}")
        .replace("&copy;", "\u{00a9}")
        .replace("&reg;", "\u{00ae}")
        .replace("&trade;", "\u{2122}")
        .replace("&amp;", "&");
    decode_numeric_entities(&decoded)
}

fn html_to_text(html: &str) -> String {
    static BREAKS: OnceLock<Regex> = OnceLock::new();
    static ITEMS: OnceLock<Regex> = OnceLock::new();
    static TAGS: OnceLock<Regex> = OnceLock::new();
    let breaks = BREAKS.get_or_init(|| {
        Regex::new(r"(?i)<\s*(?:br\s*/?|/p|/div|/h[1-6]|/li|/tr|/pre|/blockquote)[^>]*>")
            .expect("valid HTML block pattern")
    });
    let items = ITEMS.get_or_init(|| {
        Regex::new(r"(?i)<\s*li(?:\s[^>]*)?>").expect("valid HTML list pattern")
    });
    let tags = TAGS.get_or_init(|| Regex::new(r"(?s)<[^>]*>").expect("valid HTML tag pattern"));
    let with_breaks = breaks.replace_all(html, "\n");
    let with_items = items.replace_all(&with_breaks, "- ");
    let plain = decode_entities(&tags.replace_all(&with_items, ""));
    let mut lines = Vec::new();
    for line in plain.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines.join("\n")
}

fn atom_tag(id: &str) -> Option<&str> {
    let rest = id.strip_prefix("tag:github.com,2008:Repository/")?;
    let (_, tag) = rest.split_once('/')?;
    release_tag(tag).map(|_| tag)
}

fn parse_atom_releases(xml: &str) -> Result<Vec<WebRelease>> {
    let mut reader = Reader::from_reader(xml.as_bytes());
    let mut buffer = Vec::new();
    let mut releases = Vec::new();
    let mut in_entry = false;
    let mut field: Option<&'static str> = None;
    let mut id = String::new();
    let mut title = String::new();
    let mut content = String::new();
    let mut text = String::new();
    loop {
        match reader.read_event_into(&mut buffer)? {
            Event::Start(tag) => {
                let name = tag.name().as_ref().to_ascii_lowercase();
                if !in_entry && name == "entry" {
                    in_entry = true;
                    id.clear();
                    title.clear();
                    content.clear();
                    field = None;
                } else if in_entry && matches!(name.as_str(), "id" | "title" | "content") {
                    field = Some(match name.as_str() {
                        "id" => "id",
                        "title" => "title",
                        _ => "content",
                    });
                    text.clear();
                }
            }
            Event::Text(event) if field.is_some() => {
                text.push_str(event.as_ref());
            }
            Event::GeneralRef(event) if field.is_some() => {
                match event.resolve_char_ref() {
                    Ok(Some(ch)) => text.push(ch),
                    Ok(None) => text.push_str(match event.as_ref() {
                        "lt" => "<",
                        "gt" => ">",
                        "amp" => "&",
                        "quot" => "\"",
                        "apos" => "'",
                        _ => "",
                    }),
                    Err(_) => {}
                }
            }
            Event::CData(event) if field.is_some() => {
                text.push_str(event.as_ref());
            }
            Event::End(tag) => {
                let name = tag.name().as_ref().to_ascii_lowercase();
                if name == "entry" && in_entry {
                    if let Some(tag) = atom_tag(id.trim()) {
                        releases.push(WebRelease {
                            tag: tag.to_owned(),
                            title: (!title.trim().is_empty()).then(|| title.trim().to_owned()),
                            notes: html_to_text(&content),
                        });
                    }
                    in_entry = false;
                    field = None;
                } else if field == Some(name.as_str()) {
                    let target = match name.as_str() {
                        "id" => &mut id,
                        "title" => &mut title,
                        _ => &mut content,
                    };
                    target.push_str(&text);
                    field = None;
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    Ok(releases)
}

fn web_get_text(
    source: Source,
    url: &str,
    accept: &str,
    limit: u64,
    suffix: &str,
) -> Result<String> {
    let client = http_client(Duration::from_secs(20))?;
    let response = client
        .get(url)
        .header("Accept", accept)
        .send()
        .with_context(|| format!("Checking {} for releases", source.name()))?;
    let status = response.status();
    if !status.is_success() {
        bail!("{}", status_message(source.name(), status, suffix));
    }
    response_text(response, limit)
}

fn web_feed(source: Source) -> Result<Vec<WebRelease>> {
    let url = format!("{}.atom", source.page());
    let xml = web_get_text(
        source,
        &url,
        "application/atom+xml",
        8 * 1024 * 1024,
        "?per_page=100",
    )?;
    parse_atom_releases(&xml).context("Parsing GitHub release feed")
}

fn html_release_tags(html: &str) -> Vec<String> {
    static LINK: OnceLock<Regex> = OnceLock::new();
    let link = LINK.get_or_init(|| {
        Regex::new(r#"/releases/tag/(v[0-9][^\"'<>\s?#/]*)"#).expect("valid release link pattern")
    });
    let mut seen = std::collections::HashSet::new();
    link.captures_iter(html)
        .filter_map(|capture| capture.get(1))
        .map(|matched| matched.as_str().to_owned())
        .filter(|tag| release_tag(tag).is_some() && seen.insert(tag.clone()))
        .collect()
}

const WEB_HISTORY_LIMIT: usize = 100;

fn web_history(source: Source) -> Result<Vec<WebRelease>> {
    let mut releases = web_feed(source)?;
    // The Atom feed stops at ten entries. Only then read the older public
    // release pages; every tag is validated again when a version is selected.
    if releases.len() >= 10 {
        let mut seen: std::collections::HashSet<String> =
            releases.iter().map(|release| release.tag.clone()).collect();
        for page in 2..=10 {
            if releases.len() >= WEB_HISTORY_LIMIT {
                break;
            }
            let url = format!("{}?page={page}", source.page());
            let Ok(html) =
                web_get_text(source, &url, "text/html", 8 * 1024 * 1024, "?per_page=100")
            else {
                break;
            };
            let mut added = 0;
            for tag in html_release_tags(&html) {
                if releases.len() >= WEB_HISTORY_LIMIT {
                    break;
                }
                if seen.insert(tag.clone()) {
                    releases.push(WebRelease {
                        tag,
                        title: None,
                        notes: String::new(),
                    });
                    added += 1;
                }
            }
            if added == 0 {
                break;
            }
        }
    }
    Ok(releases)
}

fn web_info(
    source: Source,
    tag: &str,
    title: Option<String>,
    notes: String,
) -> Result<UpdateInfo> {
    published_version(tag, false, false).context("Expected a published release")?;
    let page = source.page();
    Ok(assemble_info(
        source,
        tag,
        title.unwrap_or_default(),
        notes,
        format!("{page}/download/{tag}/{ASSET_NAME}"),
        None,
        format!("{page}/download/{tag}/{CHECKSUMS_NAME}"),
    ))
}

fn web_latest(source: Source) -> Result<UpdateInfo> {
    let release = web_feed(source)?
        .into_iter()
        .filter_map(|release| {
            let version = release_tag(&release.tag)?;
            Some((version, release))
        })
        .max_by(|left, right| left.0.cmp(&right.0))
        .map(|(_, release)| release)
        .context("No KOELSCH release has been published on GitHub yet.")?;
    web_info(source, &release.tag, release.title, release.notes)
}

fn web_release(source: Source, tag: &str) -> Result<UpdateInfo> {
    if let Some(release) = web_feed(source)?.into_iter().find(|release| release.tag == tag) {
        return web_info(source, tag, release.title, release.notes);
    }
    // The Atom feed lists only the most recent ten releases. Verify older tags
    // on their public release page before returning deterministic asset URLs.
    let page = format!("{}/tag/{tag}", source.page());
    web_get_text(
        source,
        &page,
        "text/html",
        8 * 1024 * 1024,
        &format!("/tags/{tag}"),
    )?;
    web_info(source, tag, None, String::new())
}

fn eligible_web(source: Source, releases: Vec<WebRelease>, current: &str) -> Vec<UpdateInfo> {
    let mut versions = std::collections::BTreeMap::new();
    for release in releases {
        if let Ok(version) = rollback_before(&release.tag, current)
            && let Ok(info) = web_info(source, &release.tag, release.title, release.notes)
        {
            versions.entry(version).or_insert(info);
        }
    }
    versions.into_values().rev().collect()
}

fn web_list(source: Source) -> Result<Vec<UpdateInfo>> {
    Ok(eligible_web(source, web_history(source)?, CURRENT_VERSION))
}

fn api_unavailable(error: &anyhow::Error) -> bool {
    if error
        .chain()
        .any(|cause| cause.is::<reqwest::Error>() || cause.is::<std::io::Error>())
    {
        return true;
    }
    let text = format!("{error:#}");
    ["HTTP 403", "HTTP 429", "HTTP 5", "Parsing GitHub release metadata"]
        .iter()
        .any(|marker| text.contains(marker))
}

fn with_web_fallback<T>(
    source: Source,
    api: Result<T>,
    web: impl FnOnce(Source) -> Result<T>,
) -> Result<T> {
    match api {
        Ok(value) => Ok(value),
        Err(error) if api_unavailable(&error) => web(source)
            .map_err(|fallback| anyhow!("{error:#}. Web fallback failed: {fallback:#}")),
        Err(error) => Err(error),
    }
}

fn api_latest(source: Source) -> Result<UpdateInfo> {
    let releases: Vec<GitHubRelease> = fetch(source, "?per_page=100")?;
    let release =
        latest_release(releases).context("No KOELSCH release has been published on GitHub yet.")?;
    info(source, release, None)
}

pub(super) fn latest(source: Source) -> Result<UpdateInfo> {
    with_web_fallback(source, api_latest(source), web_latest)
}

pub(super) fn release(source: Source, tag: &str) -> Result<UpdateInfo> {
    ensure!(release_tag(tag).is_some(), "Invalid release tag");
    let api = fetch(source, &format!("/tags/{tag}"))
        .and_then(|release| info(source, release, Some(tag)));
    with_web_fallback(source, api, |source| web_release(source, tag))
}

pub(super) fn rollback(tag: &str) -> Result<UpdateInfo> {
    rollback_version(tag)?;
    release(Source::GitHub, tag)
}

fn eligible_before(source: Source, releases: Vec<GitHubRelease>, current: &str) -> Vec<UpdateInfo> {
    let mut versions = std::collections::BTreeMap::new();
    for release in releases {
        if let Ok(version) = rollback_before(&release.tag_name, current)
            && let Ok(info) = info(source, release, None)
        {
            versions.entry(version).or_insert(info);
        }
    }
    versions.into_values().rev().collect()
}

fn eligible(source: Source, releases: Vec<GitHubRelease>) -> Vec<UpdateInfo> {
    eligible_before(source, releases, CURRENT_VERSION)
}

fn api_list(source: Source) -> Result<Vec<UpdateInfo>> {
    Ok(eligible(source, fetch(source, "?per_page=100")?))
}

#[cfg(test)]
fn list(source: Source) -> Result<Vec<UpdateInfo>> {
    with_web_fallback(source, api_list(source), web_list)
}

pub fn previous_releases() -> Result<Vec<UpdateInfo>> {
    with_web_fallback(Source::GitHub, api_list(Source::GitHub), web_list)
}

// The checksum authenticates the ZIP against the release metadata. Check the
// actual payload as well to catch mislabelled or mixed release artifacts.
pub(super) fn build_stamp(exe: &[u8]) -> Result<&[u8]> {
    ensure!(exe.starts_with(b"MZ"), "Not a KOELSCH executable");
    let mut stamp = None;
    for (offset, _) in exe.iter().enumerate().filter(|(_, b)| **b == b'V') {
        let Some(id) = exe[offset..]
            .strip_prefix(b"VODKA-BUILD-ID:")
            .and_then(|tail| tail.get(..28))
        else {
            continue;
        };
        if id[..12].iter().all(u8::is_ascii_hexdigit)
            && id[12] == b'-'
            && id[13..27].iter().all(u8::is_ascii_digit)
            && id[27] == b';'
        {
            ensure!(
                stamp.is_none_or(|prev| prev == id),
                "Conflicting KOELSCH build IDs"
            );
            stamp = Some(id);
        }
    }
    stamp.context("Missing KOELSCH build ID")
}

// A suffix alone does not prove this is a self-update artifact. The runner
// also carries a build ID, so require the launcher's config filename as well.
pub(super) fn launcher_backup(bytes: &[u8]) -> bool {
    const CONFIG: &[u8] = b"launcher-config.json";
    build_stamp(bytes).is_ok() && bytes.windows(CONFIG.len()).any(|word| word == CONFIG)
}

pub(super) fn verify_pair(tag: &str, core: &[u8], launcher: &[u8]) -> Result<()> {
    verify_pair_before(tag, core, launcher, CURRENT_VERSION)
}

fn verify_pair_before(tag: &str, core: &[u8], launcher: &[u8], current: &str) -> Result<()> {
    let version = rollback_before(tag, current)?;
    ensure!(
        build_stamp(core)? == build_stamp(launcher)?,
        "Launcher and runner builds do not match"
    );
    // Tauri writes both file and product versions in VS_FIXEDFILEINFO.
    // Include its resource key and padding to avoid matching a stray DWORD.
    let ms =
        u32::from(u16::try_from(version.major)?) << 16 | u32::from(u16::try_from(version.minor)?);
    let ls = u32::from(u16::try_from(version.patch)?) << 16;
    let fixed: Vec<u8> = [0xfeef04bd, 0x10000, ms, ls, ms, ls]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    let key = b"V\0S\0_\0V\0E\0R\0S\0I\0O\0N\0_\0I\0N\0F\0O\0\0\0\0\0";
    ensure!(
        launcher.iter().enumerate().any(|(i, byte)| *byte == 0xbd
            && launcher[..i].ends_with(key)
            && launcher[i..].starts_with(&fixed)),
        "Downloaded launcher does not report version {tag}"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(source: Source, tag: &str) -> GitHubRelease {
        GitHubRelease {
            tag_name: tag.into(),
            name: None,
            body: None,
            html_url: format!("{}/tag/{tag}", source.page()),
            draft: false,
            prerelease: false,
            assets: [ASSET_NAME, CHECKSUMS_NAME]
                .map(|name| GitHubAsset {
                    name: name.into(),
                    size: 42,
                    browser_download_url: format!("{}/download/{tag}/{name}", source.page()),
                })
                .into(),
        }
    }

    #[test]
    fn release_status_errors_name_the_missing_release_clearly() {
        use reqwest::StatusCode;
        let tag = status_message("GitHub", StatusCode::NOT_FOUND, "/tags/v0.5.0");
        assert_eq!(tag, "Release v0.5.0 is not available on GitHub.");
        let list = status_message("GitHub", StatusCode::GONE, "?per_page=100");
        assert_eq!(list, "The KOELSCH release list is not available on GitHub.");
        let limited = status_message("GitHub", StatusCode::FORBIDDEN, "?per_page=100");
        assert!(limited.contains("Try again later"));
        let other = status_message("GitHub", StatusCode::INTERNAL_SERVER_ERROR, "?per_page=100");
        assert_eq!(other, "GitHub returned HTTP 500 Internal Server Error");
    }

    #[test]
    fn accepts_only_canonical_paired_older_versions() {
        // A fixed current version keeps this rule test independent of the package version.
        let current = "0.0.2-beta";
        for tag in [
            "0.0.1",
            "v0.0",
            "v00.0.1",
            "V0.0.1",
            "V0.0.1-beta",
            "v0.0.1 ",
            "v0.0.1/../",
            "v0.0.1+local",
            "v0.0.1-beta ",
            "v0.0.1-beta/../",
            "v0.0.1-beta+local",
            "v0.0.1-beta.01",
            "v0.0.1-",
            "v0.0.1-alpha",
            "v0.0.1_beta",
            "v0.0.2-beta",
            "v0.0.0",
            "v999.0.0",
            "v0.0.2",
        ] {
            assert!(rollback_before(tag, current).is_err(), "{tag}");
        }
        assert!(rollback_before("v0.0.1-beta", current).is_ok());
        assert!(rollback_before("v0.0.1", current).is_ok());
        assert!(rollback_version(&format!("v{CURRENT_VERSION}")).is_err());
        assert!(rollback_version("v999.0.0").is_err());
    }

    #[test]
    fn history_excludes_incomplete_drafts_and_duplicates_and_sorts_numerically() {
        let source = Source::GitHub;
        let mut input: Vec<_> = [
            "v0.4.15", "v0.5.0", "v0.4.15", "v0.0.0", "v0.5.1", "v0.5.2", "v0.5.3", "v0.5.4",
        ]
        .map(|tag| fixture(source, tag))
        .into();
        input[4].draft = true;
        input[5].prerelease = true;
        input[6].assets.pop();
        input[7].assets.remove(0);
        assert_eq!(
            eligible_before(source, input, "0.7.7")
                .into_iter()
                .map(|i| i.latest_version)
                .collect::<Vec<_>>(),
            ["0.5.0", "0.4.15"]
        );
    }

    #[test]
    fn latest_release_uses_newest_canonical_published_tag() {
        let source = Source::GitHub;
        let mut beta = fixture(source, "v0.0.3-beta");
        beta.prerelease = true;
        let mut draft = fixture(source, "v0.0.4-beta");
        draft.draft = true;
        let mut stable_prerelease = fixture(source, "v0.0.4");
        stable_prerelease.prerelease = true;
        let input = vec![
            fixture(source, "v0.0.1-beta"),
            fixture(source, "v0.0.2-beta"),
            fixture(source, "v0.0.2-beta"),
            beta,
            draft,
            stable_prerelease,
            fixture(source, "not-a-release"),
        ];
        let latest = latest_release(input).unwrap();
        assert_eq!(latest.tag_name, "v0.0.3-beta");
        let info = info(source, latest, None).unwrap();
        assert_eq!(info.latest_version, "0.0.3-beta");
        assert!(latest_release(vec![fixture(source, "not-a-release")]).is_none());
    }

    #[test]
    fn beta_channel_history_includes_published_beta_releases() {
        let source = Source::GitHub;
        let mut beta = fixture(source, "v0.0.3-beta");
        beta.prerelease = true;
        let input = vec![
            fixture(source, "v0.0.1-beta"),
            fixture(source, "v0.0.2-beta"),
            fixture(source, "v0.0.2-beta"),
            beta,
            fixture(source, "not-a-release"),
        ];
        assert_eq!(
            eligible_before(source, input, "0.0.4-beta")
                .into_iter()
                .map(|i| i.latest_version)
                .collect::<Vec<_>>(),
            ["0.0.3-beta", "0.0.2-beta", "0.0.1-beta"]
        );
    }

    #[test]
    fn launcher_must_match_tag_and_core_stamp() {
        let core = b"MZ...VODKA-BUILD-ID:123456789abc-20261212000000;";
        let mut exe = core.to_vec();
        for c in "VS_VERSION_INFO\0\0".encode_utf16() {
            exe.extend(c.to_le_bytes());
        }
        for word in [0xfeef04bdu32, 0x10000, 5, 0, 5, 0] {
            exe.extend(word.to_le_bytes());
        }
        verify_pair_before("v0.5.0", core, &exe, "0.7.7").unwrap();
        verify_pair_before("v0.5.0-beta", core, &exe, "0.7.7").unwrap();
        assert!(verify_pair_before("v0.5.1", core, &exe, "0.7.7").is_err());
        assert!(verify_pair_before("v0.5.1-beta", core, &exe, "0.7.7").is_err());
        exe[20] = b'f';
        assert!(verify_pair_before("v0.5.0", core, &exe, "0.7.7").is_err());
        assert!(build_stamp(b"MZ...VODKA-BUILD-ID:dev;").is_err());
    }

    #[test]
    fn missing_or_null_title_and_notes_use_the_release_tag() {
        for nullable in [false, true] {
            let mut json = serde_json::json!({
                "tag_name":"v0.5.0", "draft":false, "prerelease":false,
                "html_url":"https://github.com/TheRealDimas/koelsch/releases/tag/v0.5.0"
            });
            if nullable {
                json["name"] = serde_json::Value::Null;
                json["body"] = serde_json::Value::Null;
            }
            let mut release: GitHubRelease = serde_json::from_value(json).unwrap();
            release.assets = fixture(Source::GitHub, "v0.5.0").assets;
            let result = info(Source::GitHub, release, None).unwrap();
            assert_eq!(result.release_name, "v0.5.0");
            assert_eq!(result.notes, "");
        }
    }

    #[test]
    fn atom_feed_parses_releases_and_readable_notes() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <entry>
    <id>tag:github.com,2008:Repository/1502426875/v0.0.8-beta</id>
    <title>v0.0.8-beta</title>
    <content type="html">&lt;h2&gt;Changes&lt;/h2&gt;&lt;p&gt;Fix &lt;code&gt;update&lt;/code&gt; and &amp;amp; rollback.&lt;/p&gt;&lt;ul&gt;&lt;li&gt;One&lt;/li&gt;&lt;li&gt;Two&lt;/li&gt;&lt;/ul&gt;</content>
  </entry>
  <entry>
    <id>tag:github.com,2008:Repository/1502426875/not-a-tag</id>
    <title>Ignored</title>
    <content type="html">ignored</content>
  </entry>
  <entry>
    <id>tag:github.com,2008:Repository/1502426875/v0.0.7-beta</id>
    <title>KOELSCH v0.0.7-beta</title>
    <content type="html"></content>
  </entry>
</feed>"#;
        let releases = parse_atom_releases(xml).unwrap();
        assert_eq!(releases.len(), 2);
        assert_eq!(releases[0].tag, "v0.0.8-beta");
        assert_eq!(releases[0].title.as_deref(), Some("v0.0.8-beta"));
        assert_eq!(releases[0].notes, "Changes\nFix update and & rollback.\n- One\n- Two");
        assert_eq!(releases[1].tag, "v0.0.7-beta");
        assert_eq!(releases[1].notes, "");
    }

    #[test]
    fn web_fallback_builds_deterministic_asset_urls() {
        let info = web_info(
            Source::GitHub,
            "v0.0.7-beta",
            Some("KOELSCH v0.0.7-beta".into()),
            "Notes".into(),
        )
        .unwrap();
        assert_eq!(info.current_version, CURRENT_VERSION);
        assert_eq!(info.latest_version, "0.0.7-beta");
        assert_eq!(info.release_name, "KOELSCH v0.0.7-beta");
        assert_eq!(info.release_url, "https://github.com/TheRealDimas/koelsch/releases/tag/v0.0.7-beta");
        assert_eq!(
            info.asset_url.as_deref(),
            Some("https://github.com/TheRealDimas/koelsch/releases/download/v0.0.7-beta/koelsch-win64.zip")
        );
        assert_eq!(
            info.checksums_url.as_deref(),
            Some("https://github.com/TheRealDimas/koelsch/releases/download/v0.0.7-beta/SHA256SUMS.txt")
        );
        assert_eq!(info.asset_size, None);
        assert_eq!(info.source, "GitHub");
        let empty_title = web_info(Source::GitHub, "v0.0.7-beta", None, String::new()).unwrap();
        assert_eq!(empty_title.release_name, "v0.0.7-beta");
    }

    #[test]
    fn web_history_filters_and_sorts_like_the_api_history() {
        let release = |tag: &str| WebRelease {
            tag: tag.into(),
            title: None,
            notes: String::new(),
        };
        let input = vec![
            release("v0.0.10-beta"),
            release("v0.0.2-beta"),
            release("v0.0.10-beta"),
            release("v0.0.0"),
            release("not-a-tag"),
            release("v0.0.11-beta"),
        ];
        let versions: Vec<_> = eligible_web(Source::GitHub, input, "0.0.11-beta")
            .into_iter()
            .map(|info| info.latest_version)
            .collect();
        assert_eq!(versions, ["0.0.10-beta", "0.0.2-beta"]);
    }

    #[test]
    fn html_text_decodes_common_and_numeric_entities() {
        assert_eq!(
            html_to_text("<p>A&nbsp;&mdash; B &#8211; C &#x2014; D &amp; E</p>"),
            "A \u{2014} B \u{2013} C \u{2014} D & E"
        );
        assert_eq!(html_to_text("<p>broken &#x110000; entity</p>"), "broken &#x110000; entity");
    }

    #[test]
    fn html_release_pages_yield_only_canonical_older_tags() {
        let html = r#"
<a href="/TheRealDimas/koelsch/releases/tag/v0.0.1-beta">old</a>
<a href="/TheRealDimas/koelsch/releases/tag/v0.0.7-beta">new</a>
<a href="/TheRealDimas/koelsch/releases/tag/v0.0.7-beta">duplicate</a>
<a href="/TheRealDimas/koelsch/releases/tag/not-a-tag">invalid</a>
<a href="/TheRealDimas/koelsch/releases/download/v0.0.8-beta/koelsch-win64.zip">asset</a>"#;
        assert_eq!(
            html_release_tags(html),
            ["v0.0.1-beta", "v0.0.7-beta"]
        );
    }

    #[test]
    fn web_fallback_handles_rate_limit_transport_and_server_errors() {
        assert!(api_unavailable(&anyhow!(
            "GitHub refused the release check (HTTP 403). Try again later."
        )));
        assert!(api_unavailable(&anyhow!(
            "GitHub refused the release check (HTTP 429). Try again later."
        )));
        assert!(api_unavailable(&anyhow!(
            "GitHub returned HTTP 500 Internal Server Error"
        )));
        assert!(api_unavailable(&anyhow!(
            "GitHub returned HTTP 503 Service Unavailable"
        )));
        let transport = anyhow!(std::io::Error::new(
            std::io::ErrorKind::ConnectionReset,
            "connection reset"
        ))
        .context("Checking GitHub for releases");
        assert!(api_unavailable(&transport));
        assert!(api_unavailable(&anyhow!(
            "Parsing GitHub release metadata: expected value"
        )));
        assert!(!api_unavailable(&anyhow!(
            "Release v0.0.9 is not available on GitHub."
        )));
        let mut fallback_calls = 0;
        let ok: Result<()> = with_web_fallback(
            Source::GitHub,
            Err(anyhow!("GitHub refused the release check (HTTP 403). Try again later.")),
            |_| {
                fallback_calls += 1;
                Ok(())
            },
        );
        assert!(ok.is_ok());
        assert_eq!(fallback_calls, 1);
        let not_found: Result<()> = with_web_fallback(
            Source::GitHub,
            Err(anyhow!("Release v0.0.9 is not available on GitHub.")),
            |_| {
                fallback_calls += 1;
                Ok(())
            },
        );
        assert!(not_found.is_err());
        assert_eq!(fallback_calls, 1);
        let combined: Result<()> = with_web_fallback(
            Source::GitHub,
            Err(anyhow!("GitHub refused the release check (HTTP 403). Try again later.")),
            |_| Err(anyhow!("GitHub returned HTTP 503 Service Unavailable")),
        );
        let message = combined.unwrap_err().to_string();
        assert!(message.contains("HTTP 403") && message.contains("Web fallback failed"));
    }

    #[test]
    #[ignore = "Live read-only request to the release host"]
    fn official_web_fallback_is_usable() {
        let source = Source::GitHub;
        let latest = web_latest(source).unwrap();
        assert!(release_tag(&format!("v{}", latest.latest_version)).is_some());
        assert!(latest.asset_url.is_some());
        assert!(latest.checksums_url.is_some());
        let history = web_list(source).unwrap();
        assert!(!history.is_empty());
        let first = history.first().unwrap();
        let tag = format!("v{}", first.latest_version);
        let exact = web_release(source, &tag).unwrap();
        assert_eq!(first.asset_url, exact.asset_url);
        assert_eq!(first.checksums_url, exact.checksums_url);
        let oldest = history.last().unwrap();
        let oldest_tag = format!("v{}", oldest.latest_version);
        assert!(web_release(source, &oldest_tag).is_ok());
        println!("web fallback: latest v{}, {} versions through {}", latest.latest_version, history.len(), oldest_tag);
    }

    #[test]
    #[ignore = "Live read-only request to the release host"]
    fn official_history_tags_are_usable() {
        let source = Source::GitHub;
        let history = list(source).unwrap();
        let first = history.first().expect("no eligible versions");
        let tag = format!("v{}", first.latest_version);
        let exact = release(source, &tag).unwrap();
        assert_eq!(first.asset_url, exact.asset_url);
        assert_eq!(first.checksums_url, exact.checksums_url);
        assert_eq!(first.asset_size, exact.asset_size);
        println!("{source:?}: {} releases through {tag}", history.len());
    }

    #[test]
    #[ignore = "Live read-only request to the release host"]
    fn official_latest_release_is_usable() {
        let latest = crate::updater::check().unwrap();
        assert_eq!(latest.source, "GitHub");
        assert!(latest.asset_url.is_some());
        assert!(latest.checksums_url.is_some());
        assert!(latest.asset_size.is_some());
        println!("{:?}: latest is v{}", Source::GitHub, latest.latest_version);
    }
}
