//! Release selection is repeated at install time. The UI supplies a tag, never URLs.
use super::*;
use serde::de::DeserializeOwned;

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
    let latest_version = tag[1..].to_owned();
    Ok(UpdateInfo {
        current_version: CURRENT_VERSION.to_owned(),
        update_available: is_newer(CURRENT_VERSION, &latest_version),
        latest_version,
        release_name: release
            .name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| tag.to_owned()),
        release_url,
        notes: release.body.unwrap_or_default(),
        asset_url: Some(zip.browser_download_url.clone()),
        asset_size: Some(zip.size),
        checksums_url: Some(sums.browser_download_url.clone()),
        source: source.name().to_owned(),
    })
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

pub(super) fn latest(source: Source) -> Result<UpdateInfo> {
    let releases: Vec<GitHubRelease> = fetch(source, "?per_page=100")?;
    let release =
        latest_release(releases).context("No KOELSCH release has been published on GitHub yet.")?;
    info(source, release, None)
}

pub(super) fn release(source: Source, tag: &str) -> Result<UpdateInfo> {
    ensure!(release_tag(tag).is_some(), "Invalid release tag");
    info(source, fetch(source, &format!("/tags/{tag}"))?, Some(tag))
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

fn list(source: Source) -> Result<Vec<UpdateInfo>> {
    Ok(eligible(source, fetch(source, "?per_page=100")?))
}

pub fn previous_releases() -> Result<Vec<UpdateInfo>> {
    list(Source::GitHub)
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
