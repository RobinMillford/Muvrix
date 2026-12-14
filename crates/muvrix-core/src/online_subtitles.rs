//! Online subtitle search & download provider (OpenSubtitles v1 REST / hash lookup).

use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OnlineSubtitleResult {
    pub provider: String,
    pub title: String,
    pub language: String,
    pub file_name: String,
    pub download_url: Option<String>,
    pub file_id: Option<u64>,
    pub downloads: u64,
    pub hash_matched: bool,
}

/// Computes the standard OpenSubtitles 64-bit hash:
/// `file_size + sum(first 64KiB as u64 LE) + sum(last 64KiB as u64 LE)`.
pub fn compute_opensubtitles_hash(path: &Path) -> std::io::Result<(String, u64)> {
    const CHUNK_SIZE: usize = 64 * 1024;
    let mut file = File::open(path)?;
    let file_size = file.metadata()?.len();
    let mut hash: u64 = file_size;

    let mut head = vec![0_u8; CHUNK_SIZE.min(file_size as usize)];
    file.read_exact(&mut head)?;
    for &chunk in head.as_chunks::<8>().0 {
        let word = u64::from_le_bytes(chunk);
        hash = hash.wrapping_add(word);
    }

    if file_size > 0 {
        let tail_len = CHUNK_SIZE.min(file_size as usize);
        file.seek(SeekFrom::End(-(tail_len as i64)))?;
        let mut tail = vec![0_u8; tail_len];
        file.read_exact(&mut tail)?;
        for &chunk in tail.as_chunks::<8>().0 {
            let word = u64::from_le_bytes(chunk);
            hash = hash.wrapping_add(word);
        }
    }

    Ok((format!("{hash:016x}"), file_size))
}

/// Searches subtitles using OpenSubtitles REST API v1 when `api_key` is provided,
/// or falls back to SubDL / OpenSubtitles public JSON metadata endpoint.
pub fn search_subtitles(
    query: &str,
    movie_hash: Option<&str>,
    language: &str,
    opensubtitles_api_key: Option<&str>,
) -> Result<Vec<OnlineSubtitleResult>, String> {
    let q = query.trim();
    let hash = movie_hash.map(str::trim).filter(|s| !s.is_empty());
    if q.is_empty() && hash.is_none() {
        return Err("Provide a title query or local file hash to search.".to_string());
    }
    let lang = if language.trim().is_empty() {
        "en"
    } else {
        language.trim()
    };

    if let Some(key) = opensubtitles_api_key
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        return search_opensubtitles_v1(q, hash, lang, key);
    }

    // No-API-key fallback: OpenSubtitles legacy REST search (returns JSON)
    search_opensubtitles_legacy(q, hash, lang)
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn read_response_bytes(resp: ureq::Response) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    resp.into_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed reading HTTP response bytes: {e}"))?;
    maybe_gunzip_bytes(&bytes)
}

fn read_response_text(resp: ureq::Response) -> Result<String, String> {
    let decoded = read_response_bytes(resp)?;
    String::from_utf8(decoded).map_err(|e| format!("Invalid UTF-8 in subtitle response: {e}"))
}

pub(crate) fn parse_retry_after_seconds(header_val: Option<&str>) -> Option<u64> {
    header_val
        .map(str::trim)
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&secs| secs > 0)
}

fn format_ureq_error(context: &str, err: ureq::Error) -> String {
    match err {
        ureq::Error::Status(429, resp) => {
            if let Some(secs) = parse_retry_after_seconds(resp.header("Retry-After")) {
                format!("{context}: rate limited (HTTP 429). Retry after {secs}s or add an OpenSubtitles.com API key.")
            } else {
                format!("{context}: rate limited (HTTP 429). Wait briefly or add an OpenSubtitles.com API key.")
            }
        }
        ureq::Error::Status(401 | 403, _) => {
            format!("{context}: unauthorized/forbidden. Verify your OpenSubtitles.com API key.")
        }
        ureq::Error::Status(code, _) => format!("{context}: server returned HTTP {code}."),
        ureq::Error::Transport(t) => format!("{context}: network error ({t})."),
    }
}

fn execute_with_rate_limit_retry<F>(
    context: &str,
    mut make_call: F,
) -> Result<ureq::Response, String>
where
    F: FnMut() -> Result<ureq::Response, Box<ureq::Error>>,
{
    match make_call() {
        Ok(resp) => Ok(resp),
        Err(err) => match *err {
            ureq::Error::Status(429, resp) => {
                let wait_secs = parse_retry_after_seconds(resp.header("Retry-After"));
                if let Some(secs) = wait_secs.filter(|&s| s <= 2) {
                    std::thread::sleep(std::time::Duration::from_secs(secs));
                    make_call().map_err(|e| format_ureq_error(context, *e))
                } else {
                    Err(format_ureq_error(context, ureq::Error::Status(429, resp)))
                }
            }
            other => Err(format_ureq_error(context, other)),
        },
    }
}

fn search_opensubtitles_v1(
    query: &str,
    movie_hash: Option<&str>,
    language: &str,
    api_key: &str,
) -> Result<Vec<OnlineSubtitleResult>, String> {
    let mut params = vec![format!("languages={}", percent_encode(language))];
    if !query.is_empty() {
        params.push(format!("query={}", percent_encode(query)));
    }
    if let Some(h) = movie_hash {
        params.push(format!("moviehash={}", percent_encode(h)));
    }
    let url = format!(
        "https://api.opensubtitles.com/api/v1/subtitles?{}",
        params.join("&")
    );
    let resp = execute_with_rate_limit_retry("OpenSubtitles v1 search failed", || {
        ureq::get(&url)
            .set("Api-Key", api_key)
            .set("User-Agent", "Muvrix v0.1.3")
            .set("Accept", "application/json")
            .set("Accept-Encoding", "identity")
            .call()
            .map_err(Box::new)
    })?;

    let body = read_response_text(resp)?;
    parse_opensubtitles_v1_json(&body)
}

pub fn parse_opensubtitles_v1_json(body: &str) -> Result<Vec<OnlineSubtitleResult>, String> {
    let root: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("Invalid OpenSubtitles JSON: {e}"))?;
    let data = root
        .get("data")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut results = Vec::with_capacity(data.len());
    for item in data {
        let attrs = &item["attributes"];
        let language = attrs["language"].as_str().unwrap_or("und").to_string();
        let downloads = attrs["download_count"].as_u64().unwrap_or(0);
        let hash_matched = attrs["moviehash_match"].as_bool().unwrap_or(false);
        let title = attrs["feature_details"]["title"]
            .as_str()
            .or_else(|| attrs["release"].as_str())
            .unwrap_or("Subtitle")
            .to_string();
        let files = attrs["files"].as_array();
        if let Some(first_file) = files.and_then(|arr| arr.first()) {
            let file_id = first_file["file_id"].as_u64();
            let file_name = first_file["file_name"]
                .as_str()
                .unwrap_or("subtitle.srt")
                .to_string();
            results.push(OnlineSubtitleResult {
                provider: "OpenSubtitles".to_string(),
                title,
                language,
                file_name,
                download_url: None,
                file_id,
                downloads,
                hash_matched,
            });
        }
    }
    Ok(results)
}

fn search_opensubtitles_legacy(
    query: &str,
    movie_hash: Option<&str>,
    language: &str,
) -> Result<Vec<OnlineSubtitleResult>, String> {
    let url = if let Some(h) = movie_hash {
        format!(
            "https://rest.opensubtitles.org/search/moviehash-{}/sublanguageid-{}",
            percent_encode(h),
            percent_encode(language)
        )
    } else {
        format!(
            "https://rest.opensubtitles.org/search/query-{}/sublanguageid-{}",
            percent_encode(query),
            percent_encode(language)
        )
    };
    let resp = execute_with_rate_limit_retry("Public OpenSubtitles search failed", || {
        ureq::get(&url)
            .set("User-Agent", "TemporaryUserAgent")
            .set("Accept", "application/json")
            .set("Accept-Encoding", "identity")
            .call()
            .map_err(Box::new)
    })?;

    let body = read_response_text(resp)?;
    parse_opensubtitles_legacy_json(&body, language)
}

pub fn parse_opensubtitles_legacy_json(
    body: &str,
    fallback_language: &str,
) -> Result<Vec<OnlineSubtitleResult>, String> {
    let arr: Vec<serde_json::Value> = serde_json::from_str(body)
        .map_err(|e| format!("Unexpected response from public subtitle endpoint: {e}"))?;

    Ok(arr
        .into_iter()
        .take(25)
        .map(|v| {
            let file_name = v["SubFileName"]
                .as_str()
                .unwrap_or("subtitle.srt")
                .to_string();
            let title = v["MovieName"]
                .as_str()
                .unwrap_or(file_name.as_str())
                .to_string();
            // Keep the exact download URL intact (including .gz); download_subtitle()
            // transparently decompresses gzip payloads via maybe_gunzip_bytes().
            let download_url = v["SubDownloadLink"].as_str().map(str::to_string);
            let downloads = v["SubDownloadsCnt"]
                .as_str()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            OnlineSubtitleResult {
                provider: "OpenSubtitles (Public)".to_string(),
                title,
                language: v["ISO639"]
                    .as_str()
                    .unwrap_or(fallback_language)
                    .to_string(),
                file_name,
                download_url,
                file_id: None,
                downloads,
                hash_matched: v["MatchedBy"].as_str() == Some("moviehash"),
            }
        })
        .collect())
}

/// Downloads a chosen subtitle result to `dest_path` and returns the written path.
pub fn download_subtitle(
    item: &OnlineSubtitleResult,
    opensubtitles_api_key: Option<&str>,
    dest_path: &Path,
) -> Result<PathBuf, String> {
    let direct_url = if let Some(url) = item.download_url.as_ref().filter(|u| !u.is_empty()) {
        url.clone()
    } else if let (Some(file_id), Some(key)) = (
        item.file_id,
        opensubtitles_api_key
            .map(str::trim)
            .filter(|k| !k.is_empty()),
    ) {
        let payload = serde_json::json!({ "file_id": file_id }).to_string();
        let resp =
            execute_with_rate_limit_retry("Failed requesting OpenSubtitles download link", || {
                ureq::post("https://api.opensubtitles.com/api/v1/download")
                    .set("Api-Key", key)
                    .set("User-Agent", "Muvrix v0.1.3")
                    .set("Accept", "application/json")
                    .set("Accept-Encoding", "identity")
                    .set("Content-Type", "application/json")
                    .send_string(&payload)
                    .map_err(Box::new)
            })?;
        let raw_json = read_response_text(resp)?;
        let val: serde_json::Value =
            serde_json::from_str(&raw_json).map_err(|e| format!("Invalid download JSON: {e}"))?;
        val["link"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| "OpenSubtitles download response missing 'link'".to_string())?
    } else {
        return Err("Missing download URL or OpenSubtitles API key for this entry".to_string());
    };

    let resp = execute_with_rate_limit_retry("Subtitle download failed", || {
        ureq::get(&direct_url)
            .set("User-Agent", "Muvrix v0.1.3")
            .set("Accept-Encoding", "identity")
            .call()
            .map_err(Box::new)
    })?;

    let decoded = read_response_bytes(resp)?;

    if let Some(parent) = dest_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(dest_path, &decoded)
        .map_err(|e| format!("Failed saving subtitle {}: {e}", dest_path.display()))?;
    Ok(dest_path.to_path_buf())
}

/// Decompresses GZIP payloads (magic bytes `0x1F 0x8B`) or returns raw subtitle bytes unchanged.
pub fn maybe_gunzip_bytes(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut decoder = flate2::read::GzDecoder::new(bytes);
        let mut out = Vec::new();
        decoder
            .read_to_end(&mut out)
            .map_err(|e| format!("Failed decompressing gzip subtitle payload: {e}"))?;
        Ok(out)
    } else {
        Ok(bytes.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opensubtitles_hash_works_on_sample_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.bin");
        let data = vec![0x11_u8; 128 * 1024];
        fs::write(&path, &data).unwrap();
        let (hash, size) = compute_opensubtitles_hash(&path).unwrap();
        assert_eq!(size, 128 * 1024);
        assert_eq!(hash.len(), 16);
    }

    #[test]
    fn parses_opensubtitles_v1_payload() {
        let sample = r#"{
            "data": [{
                "attributes": {
                    "language": "en",
                    "download_count": 420,
                    "moviehash_match": true,
                    "feature_details": { "title": "Demo Film" },
                    "files": [{ "file_id": 9981, "file_name": "demo.en.srt" }]
                }
            }]
        }"#;
        let parsed = parse_opensubtitles_v1_json(sample).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].file_id, Some(9981));
        assert!(parsed[0].hash_matched);
        assert_eq!(parsed[0].file_name, "demo.en.srt");
    }

    #[test]
    fn maybe_gunzip_bytes_handles_plain_and_gzip_payloads() {
        use flate2::write::GzEncoder;
        use flate2::Compression;
        use std::io::Write;

        let plain = b"1\n00:00:01,000 --> 00:00:02,000\nHello\n";
        assert_eq!(maybe_gunzip_bytes(plain).unwrap(), plain);

        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(plain).unwrap();
        let gz = enc.finish().unwrap();
        assert_eq!(maybe_gunzip_bytes(&gz).unwrap(), plain);
    }

    #[test]
    fn parses_legacy_json_preserving_gz_links_and_retry_after() {
        let sample = r#"[{
            "SubFileName": "sample.srt",
            "MovieName": "Sample Movie",
            "SubDownloadLink": "https://dl.opensubtitles.org/en/download/sub/123.gz",
            "SubDownloadsCnt": "77",
            "ISO639": "en",
            "MatchedBy": "moviehash"
        }]"#;
        let parsed = parse_opensubtitles_legacy_json(sample, "en").unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(
            parsed[0].download_url.as_deref(),
            Some("https://dl.opensubtitles.org/en/download/sub/123.gz")
        );
        assert_eq!(parsed[0].downloads, 77);
        assert!(parsed[0].hash_matched);

        assert_eq!(parse_retry_after_seconds(Some("3")), Some(3));
        assert_eq!(parse_retry_after_seconds(Some("0")), None);
        assert_eq!(parse_retry_after_seconds(None), None);
    }
}
