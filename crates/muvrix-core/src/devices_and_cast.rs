//! Optical disc, capture device, DLNA/UPnP, and Chromecast (CASTV2) discovery + casting utilities.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::fs;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaDeviceKind {
    OpticalDisc,
    CaptureDevice,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedMediaDevice {
    pub kind: MediaDeviceKind,
    pub label: String,
    pub uri: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CastProtocol {
    #[default]
    Dlna,
    Chromecast,
}

impl CastProtocol {
    pub fn label(self) -> &'static str {
        match self {
            Self::Dlna => "DLNA",
            Self::Chromecast => "Chromecast",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastRenderer {
    pub protocol: CastProtocol,
    pub friendly_name: String,
    pub location: String,
    pub av_transport_control_url: String,
    pub cast_host: Option<String>,
    pub cast_port: u16,
}

/// Scans standard OS device nodes and platform APIs for optical drives (`dvd://`, `bd://`)
/// and capture/camera hardware (`av://v4l2:...`, `av://dshow:...`, `av://avfoundation:...`).
pub fn detect_local_media_devices() -> Vec<DetectedMediaDevice> {
    let mut devices = Vec::new();

    #[cfg(target_os = "linux")]
    {
        for dev in ["/dev/sr0", "/dev/sr1", "/dev/dvd", "/dev/cdrom"] {
            if Path::new(dev).exists() {
                devices.push(DetectedMediaDevice {
                    kind: MediaDeviceKind::OpticalDisc,
                    label: format!("DVD Optical Drive ({dev})"),
                    uri: format!("dvd://{dev}"),
                });
                devices.push(DetectedMediaDevice {
                    kind: MediaDeviceKind::OpticalDisc,
                    label: format!("Blu-ray Optical Drive ({dev})"),
                    uri: format!("bd://{dev}"),
                });
                break;
            }
        }

        if let Ok(entries) = fs::read_dir("/dev") {
            let mut video_devs: Vec<String> = entries
                .filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|name| name.starts_with("video"))
                .collect();
            video_devs.sort();
            for dev in video_devs.into_iter().take(6) {
                let sys_name = fs::read_to_string(format!("/sys/class/video4linux/{dev}/name"))
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| dev.clone());
                devices.push(DetectedMediaDevice {
                    kind: MediaDeviceKind::CaptureDevice,
                    label: format!("Capture: {sys_name} (/dev/{dev})"),
                    uri: format!("av://v4l2:/dev/{dev}"),
                });
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        for letter in b'D'..=b'Z' {
            let root = format!("{}:\\", letter as char);
            let root_path = Path::new(&root);
            if root_path.join("VIDEO_TS").is_dir() {
                devices.push(DetectedMediaDevice {
                    kind: MediaDeviceKind::OpticalDisc,
                    label: format!("DVD Optical Drive ({root})"),
                    uri: format!("dvd://{root}"),
                });
            } else if root_path.join("BDMV").is_dir() {
                devices.push(DetectedMediaDevice {
                    kind: MediaDeviceKind::OpticalDisc,
                    label: format!("Blu-ray Optical Drive ({root})"),
                    uri: format!("bd://{root}"),
                });
            }
        }
        devices.extend(detect_windows_capture_devices());
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(vols) = fs::read_dir("/Volumes") {
            for entry in vols.flatten() {
                let path = entry.path();
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Optical Disc");
                if path.join("VIDEO_TS").is_dir() {
                    devices.push(DetectedMediaDevice {
                        kind: MediaDeviceKind::OpticalDisc,
                        label: format!("DVD Volume ({name})"),
                        uri: format!("dvd://{}", path.display()),
                    });
                } else if path.join("BDMV").is_dir() {
                    devices.push(DetectedMediaDevice {
                        kind: MediaDeviceKind::OpticalDisc,
                        label: format!("Blu-ray Volume ({name})"),
                        uri: format!("bd://{}", path.display()),
                    });
                }
            }
        }
        devices.extend(detect_macos_capture_devices());
    }

    devices
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn parse_ffmpeg_dshow_devices(stderr: &str) -> Vec<DetectedMediaDevice> {
    let mut devices = Vec::new();
    for line in stderr.lines() {
        if !line.contains("(video)") {
            continue;
        }
        if let Some(first_q) = line.find('"') {
            if let Some(rel_end) = line[first_q + 1..].find('"') {
                let name = line[first_q + 1..first_q + 1 + rel_end].trim();
                if !name.is_empty()
                    && !devices
                        .iter()
                        .any(|d: &DetectedMediaDevice| d.label.contains(name))
                {
                    devices.push(DetectedMediaDevice {
                        kind: MediaDeviceKind::CaptureDevice,
                        label: format!("Capture: {name}"),
                        uri: format!("av://dshow:video={name}"),
                    });
                }
            }
        }
    }
    devices
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn detect_windows_capture_devices() -> Vec<DetectedMediaDevice> {
    if let Ok(out) = std::process::Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-list_devices",
            "true",
            "-f",
            "dshow",
            "-i",
            "dummy",
        ])
        .output()
    {
        let parsed = parse_ffmpeg_dshow_devices(&String::from_utf8_lossy(&out.stderr));
        if !parsed.is_empty() {
            return parsed;
        }
    }
    if let Ok(out) = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-PnpDevice -Class Camera,Image -Status OK | Select-Object -ExpandProperty FriendlyName",
        ])
        .output()
    {
        if out.status.success() {
            let mut devices = Vec::new();
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let name = line.trim();
                if !name.is_empty() {
                    devices.push(DetectedMediaDevice {
                        kind: MediaDeviceKind::CaptureDevice,
                        label: format!("Capture: {name}"),
                        uri: format!("av://dshow:video={name}"),
                    });
                }
            }
            return devices;
        }
    }
    Vec::new()
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn parse_macos_system_profiler_cameras(json_text: &str) -> Vec<DetectedMediaDevice> {
    let Ok(root) = serde_json::from_str::<serde_json::Value>(json_text) else {
        return Vec::new();
    };
    let Some(arr) = root.get("SPCameraDataType").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            let name = item.get("_name").and_then(|v| v.as_str())?.trim();
            if name.is_empty() {
                return None;
            }
            Some(DetectedMediaDevice {
                kind: MediaDeviceKind::CaptureDevice,
                label: format!("Capture: {name}"),
                uri: format!("av://avfoundation:{idx}"),
            })
        })
        .collect()
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn detect_macos_capture_devices() -> Vec<DetectedMediaDevice> {
    if let Ok(out) = std::process::Command::new("system_profiler")
        .args(["SPCameraDataType", "-json"])
        .output()
    {
        if out.status.success() {
            return parse_macos_system_profiler_cameras(&String::from_utf8_lossy(&out.stdout));
        }
    }
    Vec::new()
}

/// Lightweight local HTTP/1.1 byte-range server for casting local media files to DLNA and Chromecast renderers.
pub struct LocalMediaCastServer {
    stop: Arc<AtomicBool>,
    listen_addr: SocketAddr,
    worker: Option<JoinHandle<()>>,
}

impl LocalMediaCastServer {
    /// Starts an HTTP range server exposing `file_path` on the host's LAN IP matching `peer_url`.
    pub fn start(file_path: PathBuf, peer_url: &str) -> Result<(Self, String), String> {
        if !file_path.is_file() {
            return Err(format!("Local file not found: {}", file_path.display()));
        }
        let listener = TcpListener::bind("0.0.0.0:0")
            .map_err(|e| format!("Failed to bind local cast HTTP server: {e}"))?;
        let _ = listener.set_nonblocking(true);
        let listen_addr = listener
            .local_addr()
            .map_err(|e| format!("Failed querying local listener address: {e}"))?;

        let lan_ip = resolve_lan_ip_for_peer(peer_url).unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
        let encoded_name = file_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("media.bin")
            .replace(' ', "_");
        let stream_url = format!("http://{lan_ip}:{}/{encoded_name}", listen_addr.port());

        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let served_path = file_path;

        let worker = thread::Builder::new()
            .name("muvrix-cast-http".to_string())
            .spawn(move || {
                while !worker_stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let path_clone = served_path.clone();
                            thread::spawn(move || {
                                let _ = handle_http_media_request(stream, &path_clone);
                            });
                        }
                        Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(25));
                        }
                        Err(_) => break,
                    }
                }
            })
            .map_err(|e| format!("Failed starting local cast HTTP thread: {e}"))?;

        Ok((
            Self {
                stop,
                listen_addr,
                worker: Some(worker),
            },
            stream_url,
        ))
    }

    pub fn port(&self) -> u16 {
        self.listen_addr.port()
    }
}

impl Drop for LocalMediaCastServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(SocketAddr::from(([127, 0, 0, 1], self.listen_addr.port())));
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn resolve_lan_ip_for_peer(peer_url: &str) -> Option<IpAddr> {
    let host_port = peer_url.split("://").nth(1)?.split('/').next()?;
    let target = if host_port.contains(':') {
        host_port.to_string()
    } else {
        format!("{host_port}:80")
    };
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect(target).ok()?;
    Some(sock.local_addr().ok()?.ip())
}

pub fn mime_for_media_uri(uri_or_path: &str) -> &'static str {
    let clean = uri_or_path.split('?').next().unwrap_or(uri_or_path);
    match Path::new(clean)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("mp4" | "m4v") => "video/mp4",
        Some("mkv") => "video/x-matroska",
        Some("webm") => "video/webm",
        Some("avi") => "video/x-msvideo",
        Some("ts" | "m2ts") => "video/mp2t",
        Some("mp3") => "audio/mpeg",
        Some("flac") => "audio/flac",
        Some("wav") => "audio/wav",
        Some("ogg" | "opus") => "audio/ogg",
        _ => "video/mp4",
    }
}

fn handle_http_media_request(mut stream: TcpStream, path: &Path) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let is_head = request_line.starts_with("HEAD ");

    let mut range_header: Option<(u64, Option<u64>)> = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(rest) = trimmed.to_ascii_lowercase().strip_prefix("range: bytes=") {
            if let Some((s, e)) = rest.split_once('-') {
                if let Ok(start) = s.trim().parse::<u64>() {
                    let end = e.trim().parse::<u64>().ok();
                    range_header = Some((start, end));
                }
            }
        }
    }

    let mut file = File::open(path)?;
    let total_len = file.metadata()?.len();
    let mime = mime_for_media_uri(&path.to_string_lossy());

    let (start, end, is_partial) = match range_header {
        Some((s, e_opt)) if s < total_len => {
            let e = e_opt
                .unwrap_or(total_len.saturating_sub(1))
                .min(total_len.saturating_sub(1));
            (s, e, true)
        }
        _ => (0, total_len.saturating_sub(1), false),
    };
    let len = if total_len == 0 {
        0
    } else {
        end.saturating_sub(start) + 1
    };

    if is_partial {
        write!(
            stream,
            "HTTP/1.1 206 Partial Content\r\nContent-Type: {mime}\r\nAccept-Ranges: bytes\r\nAccess-Control-Allow-Origin: *\r\nContent-Range: bytes {start}-{end}/{total_len}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
        )?;
    } else {
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nAccept-Ranges: bytes\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {total_len}\r\nConnection: close\r\n\r\n"
        )?;
    }

    if !is_head && len > 0 {
        file.seek(SeekFrom::Start(start))?;
        let mut remaining = len;
        let mut buf = [0_u8; 64 * 1024];
        while remaining > 0 {
            let to_read = buf.len().min(remaining as usize);
            let n = file.read(&mut buf[..to_read])?;
            if n == 0 {
                break;
            }
            if stream.write_all(&buf[..n]).is_err() {
                break;
            }
            remaining -= n as u64;
        }
    }
    let _ = stream.flush();
    Ok(())
}

/// Discovers both UPnP/DLNA MediaRenderers (SSDP) and Chromecast receivers (mDNS `_googlecast._tcp.local`).
pub fn discover_cast_renderers(timeout_ms: u64) -> Result<Vec<CastRenderer>, String> {
    let dlna_handle = thread::spawn(move || discover_dlna_renderers(timeout_ms));
    let cast_handle = thread::spawn(move || discover_chromecast_renderers(timeout_ms));

    let mut combined = Vec::new();
    let mut errors = Vec::new();

    match dlna_handle.join() {
        Ok(Ok(list)) => combined.extend(list),
        Ok(Err(e)) => errors.push(format!("DLNA: {e}")),
        Err(_) => errors.push("DLNA discovery thread panicked".to_string()),
    }
    match cast_handle.join() {
        Ok(Ok(list)) => {
            for item in list {
                if !combined
                    .iter()
                    .any(|existing: &CastRenderer| existing.location == item.location)
                {
                    combined.push(item);
                }
            }
        }
        Ok(Err(e)) => errors.push(format!("Chromecast: {e}")),
        Err(_) => errors.push("Chromecast discovery thread panicked".to_string()),
    }

    if combined.is_empty() && errors.len() == 2 {
        Err(errors.join("; "))
    } else {
        Ok(combined)
    }
}

/// Discovers UPnP / DLNA MediaRenderer targets on the LAN using SSDP `M-SEARCH`.
pub fn discover_dlna_renderers(timeout_ms: u64) -> Result<Vec<CastRenderer>, String> {
    let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("SSDP UDP bind failed: {e}"))?;
    let _ = socket.set_read_timeout(Some(Duration::from_millis(250)));

    let msearch = concat!(
        "M-SEARCH * HTTP/1.1\r\n",
        "HOST: 239.255.255.250:1900\r\n",
        "MAN: \"ssdp:discover\"\r\n",
        "MX: 1\r\n",
        "ST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n\r\n"
    );
    let addr: SocketAddr = "239.255.255.250:1900"
        .parse()
        .map_err(|e| format!("Invalid SSDP address: {e}"))?;
    socket
        .send_to(msearch.as_bytes(), addr)
        .map_err(|e| format!("SSDP probe send failed: {e}"))?;

    let mut locations = Vec::new();
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.clamp(200, 3000));
    let mut buf = [0_u8; 4096];
    while Instant::now() < deadline {
        match socket.recv_from(&mut buf) {
            Ok((len, _)) => {
                let text = String::from_utf8_lossy(&buf[..len]);
                if let Some(loc) = extract_ssdp_location(&text) {
                    if !locations.contains(&loc) {
                        locations.push(loc);
                    }
                }
            }
            Err(_) => break,
        }
    }

    let mut renderers = Vec::new();
    for loc in locations {
        if let Ok(resp) = ureq::get(&loc).timeout(Duration::from_secs(2)).call() {
            if let Ok(xml) = resp.into_string() {
                if let Some(renderer) = parse_upnp_description_xml(&loc, &xml) {
                    renderers.push(renderer);
                }
            }
        }
    }
    Ok(renderers)
}

pub fn extract_ssdp_location(response: &str) -> Option<String> {
    for line in response.lines() {
        let lower = line.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("location:") {
            let offset = line.len() - rest.len();
            let val = line[offset..].trim();
            if val.starts_with("http://") || val.starts_with("https://") {
                return Some(val.to_string());
            }
        }
    }
    None
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = start + xml[start..].find(&close)?;
    Some(xml[start..end].trim().to_string())
}

pub fn parse_upnp_description_xml(location: &str, xml: &str) -> Option<CastRenderer> {
    let friendly_name =
        extract_xml_tag(xml, "friendlyName").unwrap_or_else(|| "DLNA Renderer".to_string());
    let av_idx = xml.find("AVTransport")?;
    let control_rel = extract_xml_tag(&xml[av_idx..], "controlURL")?;

    let base_end = location
        .find("://")
        .and_then(|scheme_end| {
            location[scheme_end + 3..]
                .find('/')
                .map(|slash| scheme_end + 3 + slash)
        })
        .unwrap_or(location.len());
    let base = &location[..base_end];
    let av_transport_control_url =
        if control_rel.starts_with("http://") || control_rel.starts_with("https://") {
            control_rel
        } else if control_rel.starts_with('/') {
            format!("{base}{control_rel}")
        } else {
            format!("{base}/{control_rel}")
        };

    Some(CastRenderer {
        protocol: CastProtocol::Dlna,
        friendly_name,
        location: location.to_string(),
        av_transport_control_url,
        cast_host: None,
        cast_port: 0,
    })
}

fn build_mdns_ptr_query(service_name: &str) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(64);
    // Header: ID=0, Flags=0 (standard query), QDCOUNT=1, AN/NS/AR=0
    pkt.extend_from_slice(&[0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    for label in service_name.trim_end_matches('.').split('.') {
        let bytes = label.as_bytes();
        pkt.push(bytes.len() as u8);
        pkt.extend_from_slice(bytes);
    }
    pkt.push(0); // root label
    pkt.extend_from_slice(&12_u16.to_be_bytes()); // QTYPE = PTR (12)
    pkt.extend_from_slice(&0x8001_u16.to_be_bytes()); // QCLASS = IN + QU bit
    pkt
}

fn read_dns_name(pkt: &[u8], mut pos: usize) -> Option<(String, usize)> {
    let mut labels = Vec::new();
    let mut jumped = false;
    let mut end_pos = pos;
    let mut steps = 0usize;

    while pos < pkt.len() && steps < 64 {
        steps += 1;
        let len = pkt[pos];
        if len == 0 {
            if !jumped {
                end_pos = pos + 1;
            }
            return Some((labels.join("."), end_pos));
        }
        if (len & 0xC0) == 0xC0 {
            if pos + 1 >= pkt.len() {
                return None;
            }
            let ptr = (((len & 0x3F) as usize) << 8) | (pkt[pos + 1] as usize);
            if !jumped {
                end_pos = pos + 2;
            }
            jumped = true;
            pos = ptr;
            continue;
        }
        let label_len = len as usize;
        pos += 1;
        if pos + label_len > pkt.len() {
            return None;
        }
        labels.push(String::from_utf8_lossy(&pkt[pos..pos + label_len]).to_string());
        pos += label_len;
        if !jumped {
            end_pos = pos;
        }
    }
    None
}

/// Parses an mDNS response packet for `_googlecast._tcp.local` PTR/SRV/TXT/A records.
pub fn parse_mdns_googlecast_packet(pkt: &[u8], fallback_ip: Option<IpAddr>) -> Vec<CastRenderer> {
    if pkt.len() < 12 {
        return Vec::new();
    }
    let qdcount = u16::from_be_bytes([pkt[4], pkt[5]]) as usize;
    let ancount = u16::from_be_bytes([pkt[6], pkt[7]]) as usize;
    let nscount = u16::from_be_bytes([pkt[8], pkt[9]]) as usize;
    let arcount = u16::from_be_bytes([pkt[10], pkt[11]]) as usize;

    let mut pos = 12usize;
    for _ in 0..qdcount {
        let Some((_, next)) = read_dns_name(pkt, pos) else {
            return Vec::new();
        };
        if next + 4 > pkt.len() {
            return Vec::new();
        }
        pos = next + 4;
    }

    let mut instances: Vec<String> = Vec::new();
    let mut srv_map: HashMap<String, (String, u16)> = HashMap::new();
    let mut txt_map: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut addr_map: HashMap<String, Ipv4Addr> = HashMap::new();

    for _ in 0..(ancount + nscount + arcount) {
        let Some((name, after_name)) = read_dns_name(pkt, pos) else {
            break;
        };
        if after_name + 10 > pkt.len() {
            break;
        }
        let rtype = u16::from_be_bytes([pkt[after_name], pkt[after_name + 1]]);
        let rdlength = u16::from_be_bytes([pkt[after_name + 8], pkt[after_name + 9]]) as usize;
        let rdata_start = after_name + 10;
        let rdata_end = rdata_start + rdlength;
        if rdata_end > pkt.len() {
            break;
        }
        let key_name = name.to_ascii_lowercase();

        match rtype {
            12 if key_name.contains("_googlecast._tcp.local") => {
                if let Some((target, _)) = read_dns_name(pkt, rdata_start) {
                    if !instances.contains(&target) {
                        instances.push(target);
                    }
                }
            }
            33 if rdata_start + 6 <= rdata_end => {
                let port = u16::from_be_bytes([pkt[rdata_start + 4], pkt[rdata_start + 5]]);
                if let Some((target, _)) = read_dns_name(pkt, rdata_start + 6) {
                    srv_map.insert(key_name, (target.to_ascii_lowercase(), port));
                }
            }
            16 => {
                let mut tpos = rdata_start;
                let mut kv = HashMap::new();
                while tpos < rdata_end {
                    let tlen = pkt[tpos] as usize;
                    tpos += 1;
                    if tpos + tlen > rdata_end {
                        break;
                    }
                    let entry = String::from_utf8_lossy(&pkt[tpos..tpos + tlen]);
                    if let Some((k, v)) = entry.split_once('=') {
                        kv.insert(k.to_string(), v.to_string());
                    }
                    tpos += tlen;
                }
                txt_map.insert(key_name, kv);
            }
            1 if rdlength == 4 => {
                let ip = Ipv4Addr::new(
                    pkt[rdata_start],
                    pkt[rdata_start + 1],
                    pkt[rdata_start + 2],
                    pkt[rdata_start + 3],
                );
                addr_map.insert(key_name, ip);
            }
            _ => {}
        }
        pos = rdata_end;
    }

    if instances.is_empty() {
        for inst in srv_map.keys() {
            if inst.contains("_googlecast._tcp.local") {
                instances.push(inst.clone());
            }
        }
    }

    let mut renderers = Vec::new();
    for inst in instances {
        let key = inst.to_ascii_lowercase();
        let (target, port) = srv_map
            .get(&key)
            .cloned()
            .unwrap_or_else(|| (key.clone(), 8009));
        let ip = addr_map
            .get(&target)
            .copied()
            .map(IpAddr::V4)
            .or(fallback_ip);
        let Some(ip) = ip else {
            continue;
        };
        let txt = txt_map.get(&key);
        let friendly_name = txt
            .and_then(|m| m.get("fn"))
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| {
                inst.split("._googlecast")
                    .next()
                    .unwrap_or("Chromecast")
                    .to_string()
            });

        renderers.push(CastRenderer {
            protocol: CastProtocol::Chromecast,
            friendly_name,
            location: format!("cast://{ip}:{port}"),
            av_transport_control_url: String::new(),
            cast_host: Some(ip.to_string()),
            cast_port: port,
        });
    }
    renderers
}

/// Discovers Chromecast receivers on the LAN via mDNS `_googlecast._tcp.local`.
pub fn discover_chromecast_renderers(timeout_ms: u64) -> Result<Vec<CastRenderer>, String> {
    let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("mDNS UDP bind failed: {e}"))?;
    let _ = socket.set_read_timeout(Some(Duration::from_millis(250)));

    let query = build_mdns_ptr_query("_googlecast._tcp.local");
    let mdns_addr: SocketAddr = "224.0.0.251:5353"
        .parse()
        .map_err(|e| format!("Invalid mDNS address: {e}"))?;
    socket
        .send_to(&query, mdns_addr)
        .map_err(|e| format!("mDNS probe send failed: {e}"))?;

    let mut renderers = Vec::new();
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.clamp(200, 3000));
    let mut buf = [0_u8; 4096];
    while Instant::now() < deadline {
        match socket.recv_from(&mut buf) {
            Ok((len, src)) => {
                for r in parse_mdns_googlecast_packet(&buf[..len], Some(src.ip())) {
                    if !renderers
                        .iter()
                        .any(|existing: &CastRenderer| existing.location == r.location)
                    {
                        renderers.push(r);
                    }
                }
            }
            Err(_) => break,
        }
    }
    Ok(renderers)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Dispatches casting to either DLNA or Chromecast depending on `renderer.protocol`.
pub fn cast_url_to_renderer(
    renderer: &CastRenderer,
    media_url: &str,
    title: &str,
) -> Result<(), String> {
    match renderer.protocol {
        CastProtocol::Dlna => cast_url_to_dlna(renderer, media_url, title),
        CastProtocol::Chromecast => {
            let host = renderer
                .cast_host
                .as_deref()
                .ok_or_else(|| "Chromecast target missing host IP".to_string())?;
            let port = if renderer.cast_port == 0 {
                8009
            } else {
                renderer.cast_port
            };
            cast_url_to_chromecast(host, port, media_url, title, mime_for_media_uri(media_url))
        }
    }
}

/// Sends SOAP `SetAVTransportURI` and `Play` commands to a discovered DLNA renderer.
pub fn cast_url_to_dlna(
    renderer: &CastRenderer,
    media_url: &str,
    title: &str,
) -> Result<(), String> {
    let escaped_url = xml_escape(media_url.trim());
    let escaped_title = xml_escape(title.trim());
    let set_uri_body = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
        <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
        s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\
        <s:Body><u:SetAVTransportURI xmlns:u=\"urn:schemas-upnp-org:service:AVTransport:1\">\
        <InstanceID>0</InstanceID>\
        <CurrentURI>{escaped_url}</CurrentURI>\
        <CurrentURIMetaData>&lt;DIDL-Lite xmlns=&quot;urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/&quot; \
        xmlns:dc=&quot;http://purl.org/dc/elements/1.1/&quot;&gt;&lt;item id=&quot;0&quot; parentID=&quot;-1&quot;&gt;\
        &lt;dc:title&gt;{escaped_title}&lt;/dc:title&gt;&lt;/item&gt;&lt;/DIDL-Lite&gt;</CurrentURIMetaData>\
        </u:SetAVTransportURI></s:Body></s:Envelope>"
    );

    ureq::post(&renderer.av_transport_control_url)
        .set("Content-Type", "text/xml; charset=\"utf-8\"")
        .set(
            "SOAPAction",
            "\"urn:schemas-upnp-org:service:AVTransport:1#SetAVTransportURI\"",
        )
        .send_string(&set_uri_body)
        .map_err(|e| format!("DLNA SetAVTransportURI failed: {e}"))?;

    let play_body = concat!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>",
        "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" ",
        "s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">",
        "<s:Body><u:Play xmlns:u=\"urn:schemas-upnp-org:service:AVTransport:1\">",
        "<InstanceID>0</InstanceID><Speed>1</Speed>",
        "</u:Play></s:Body></s:Envelope>"
    );

    ureq::post(&renderer.av_transport_control_url)
        .set("Content-Type", "text/xml; charset=\"utf-8\"")
        .set(
            "SOAPAction",
            "\"urn:schemas-upnp-org:service:AVTransport:1#Play\"",
        )
        .send_string(play_body)
        .map_err(|e| format!("DLNA Play command failed: {e}"))?;

    Ok(())
}

// -----------------------------------------------------------------------------
// Chromecast CASTV2 Protobuf Framing & TLS Control Channel
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CastMessage {
    pub source_id: String,
    pub destination_id: String,
    pub namespace: String,
    pub payload_utf8: String,
}

fn push_varint(buf: &mut Vec<u8>, mut val: u64) {
    loop {
        let byte = (val & 0x7F) as u8;
        val >>= 7;
        if val == 0 {
            buf.push(byte);
            break;
        } else {
            buf.push(byte | 0x80);
        }
    }
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut val = 0_u64;
    let mut shift = 0_u32;
    while *pos < buf.len() && shift < 64 {
        let b = buf[*pos];
        *pos += 1;
        val |= ((b & 0x7F) as u64) << shift;
        if (b & 0x80) == 0 {
            return Some(val);
        }
        shift += 7;
    }
    None
}

fn push_pb_str(buf: &mut Vec<u8>, field_num: u64, value: &str) {
    push_varint(buf, (field_num << 3) | 2);
    push_varint(buf, value.len() as u64);
    buf.extend_from_slice(value.as_bytes());
}

pub(crate) fn encode_cast_message(msg: &CastMessage) -> Vec<u8> {
    let mut pb = Vec::with_capacity(64 + msg.payload_utf8.len());
    // field 1: protocol_version = CASTV2_1_0 (0)
    push_varint(&mut pb, 1 << 3);
    push_varint(&mut pb, 0);
    // field 2: source_id
    push_pb_str(&mut pb, 2, &msg.source_id);
    // field 3: destination_id
    push_pb_str(&mut pb, 3, &msg.destination_id);
    // field 4: namespace
    push_pb_str(&mut pb, 4, &msg.namespace);
    // field 5: payload_type = STRING (0)
    push_varint(&mut pb, 5 << 3);
    push_varint(&mut pb, 0);
    // field 6: payload_utf8
    push_pb_str(&mut pb, 6, &msg.payload_utf8);

    let mut frame = Vec::with_capacity(4 + pb.len());
    frame.extend_from_slice(&(pb.len() as u32).to_be_bytes());
    frame.extend_from_slice(&pb);
    frame
}

pub(crate) fn decode_cast_message(pb: &[u8]) -> Option<CastMessage> {
    let mut pos = 0usize;
    let mut source_id = String::new();
    let mut destination_id = String::new();
    let mut namespace = String::new();
    let mut payload_utf8 = String::new();

    while pos < pb.len() {
        let tag = read_varint(pb, &mut pos)?;
        let field = tag >> 3;
        let wire = tag & 0x07;
        match wire {
            0 => {
                let _ = read_varint(pb, &mut pos)?;
            }
            2 => {
                let len = read_varint(pb, &mut pos)? as usize;
                if pos + len > pb.len() {
                    return None;
                }
                let slice = &pb[pos..pos + len];
                pos += len;
                let s = String::from_utf8_lossy(slice).to_string();
                match field {
                    2 => source_id = s,
                    3 => destination_id = s,
                    4 => namespace = s,
                    6 => payload_utf8 = s,
                    _ => {}
                }
            }
            _ => return None,
        }
    }

    Some(CastMessage {
        source_id,
        destination_id,
        namespace,
        payload_utf8,
    })
}

#[derive(Debug)]
struct ChromecastLanCertVerifier;

impl rustls::client::danger::ServerCertVerifier for ChromecastLanCertVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &rustls_pki_types::CertificateDer<'_>,
        _intermediates: &[rustls_pki_types::CertificateDer<'_>],
        _server_name: &rustls_pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls_pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &rustls_pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &rustls_pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        vec![
            rustls::SignatureScheme::RSA_PKCS1_SHA256,
            rustls::SignatureScheme::RSA_PSS_SHA256,
            rustls::SignatureScheme::ECDSA_NISTP256_SHA256,
            rustls::SignatureScheme::RSA_PKCS1_SHA512,
            rustls::SignatureScheme::ECDSA_NISTP384_SHA384,
        ]
    }
}

fn send_cast_msg<W: Write>(stream: &mut W, msg: &CastMessage) -> Result<(), String> {
    let bytes = encode_cast_message(msg);
    stream
        .write_all(&bytes)
        .and_then(|_| stream.flush())
        .map_err(|e| format!("CASTV2 write failed: {e}"))
}

fn read_cast_msg<R: Read>(stream: &mut R) -> Result<CastMessage, String> {
    let mut len_buf = [0_u8; 4];
    stream
        .read_exact(&mut len_buf)
        .map_err(|e| format!("CASTV2 read header failed: {e}"))?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len > 2 * 1024 * 1024 {
        return Err("CASTV2 frame exceeded 2 MiB safety limit".to_string());
    }
    let mut payload = vec![0_u8; len];
    stream
        .read_exact(&mut payload)
        .map_err(|e| format!("CASTV2 read body failed: {e}"))?;
    decode_cast_message(&payload).ok_or_else(|| "Invalid CASTV2 protobuf frame".to_string())
}

/// Connects to a Chromecast receiver over TLS port 8009 (CASTV2), launches the Default Media
/// Receiver (`CC1AD845`), and loads `media_url` for playback.
pub fn cast_url_to_chromecast(
    host: &str,
    port: u16,
    media_url: &str,
    title: &str,
    content_type: &str,
) -> Result<(), String> {
    let addr: SocketAddr = format!("{host}:{port}")
        .parse()
        .map_err(|e| format!("Invalid Chromecast address {host}:{port}: {e}"))?;
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(4))
        .map_err(|e| format!("Chromecast TCP connect failed ({addr}): {e}"))?;
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));

    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("CASTV2 TLS config failed: {e}"))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(ChromecastLanCertVerifier))
        .with_no_client_auth();

    let server_name = rustls_pki_types::ServerName::try_from(host.to_string())
        .map_err(|e| format!("Invalid Chromecast server name: {e}"))?;
    let conn = rustls::ClientConnection::new(Arc::new(config), server_name)
        .map_err(|e| format!("CASTV2 TLS handshake init failed: {e}"))?;
    let mut stream = rustls::StreamOwned::new(conn, tcp);

    let sender_id = "sender-muvrix";
    send_cast_msg(
        &mut stream,
        &CastMessage {
            source_id: sender_id.to_string(),
            destination_id: "receiver-0".to_string(),
            namespace: "urn:x-cast:com.google.cast.tp.connection".to_string(),
            payload_utf8: r#"{"type":"CONNECT"}"#.to_string(),
        },
    )?;

    send_cast_msg(
        &mut stream,
        &CastMessage {
            source_id: sender_id.to_string(),
            destination_id: "receiver-0".to_string(),
            namespace: "urn:x-cast:com.google.cast.receiver".to_string(),
            payload_utf8: r#"{"type":"LAUNCH","appId":"CC1AD845","requestId":1}"#.to_string(),
        },
    )?;

    let mut transport_id: Option<String> = None;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        let msg = read_cast_msg(&mut stream)?;
        if msg.namespace == "urn:x-cast:com.google.cast.tp.heartbeat"
            && msg.payload_utf8.contains("PING")
        {
            let _ = send_cast_msg(
                &mut stream,
                &CastMessage {
                    source_id: sender_id.to_string(),
                    destination_id: "receiver-0".to_string(),
                    namespace: "urn:x-cast:com.google.cast.tp.heartbeat".to_string(),
                    payload_utf8: r#"{"type":"PONG"}"#.to_string(),
                },
            );
            continue;
        }
        if msg.namespace == "urn:x-cast:com.google.cast.receiver" {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&msg.payload_utf8) {
                if let Some(apps) = json["status"]["applications"].as_array() {
                    for app in apps {
                        if let Some(tid) = app["transportId"].as_str() {
                            transport_id = Some(tid.to_string());
                            break;
                        }
                    }
                }
                if transport_id.is_some() {
                    break;
                }
            }
        }
    }

    let transport_id = transport_id.ok_or_else(|| {
        "Chromecast Default Media Receiver did not return transportId".to_string()
    })?;

    send_cast_msg(
        &mut stream,
        &CastMessage {
            source_id: sender_id.to_string(),
            destination_id: transport_id.clone(),
            namespace: "urn:x-cast:com.google.cast.tp.connection".to_string(),
            payload_utf8: r#"{"type":"CONNECT"}"#.to_string(),
        },
    )?;

    let load_payload = serde_json::json!({
        "type": "LOAD",
        "requestId": 2,
        "autoplay": true,
        "media": {
            "contentId": media_url.trim(),
            "streamType": "BUFFERED",
            "contentType": content_type,
            "metadata": {
                "metadataType": 0,
                "title": title.trim(),
            }
        }
    })
    .to_string();

    send_cast_msg(
        &mut stream,
        &CastMessage {
            source_id: sender_id.to_string(),
            destination_id: transport_id,
            namespace: "urn:x-cast:com.google.cast.media".to_string(),
            payload_utf8: load_payload,
        },
    )?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ssdp_location_and_upnp_description() {
        let ssdp = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nLOCATION: http://192.168.1.40:8200/desc.xml\r\n";
        let loc = extract_ssdp_location(ssdp).unwrap();
        assert_eq!(loc, "http://192.168.1.40:8200/desc.xml");

        let xml = r#"
        <root>
          <device>
            <friendlyName>Living Room TV</friendlyName>
            <serviceList>
              <service>
                <serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType>
                <controlURL>/upnp/control/AVTransport1</controlURL>
              </service>
            </serviceList>
          </device>
        </root>
        "#;
        let renderer = parse_upnp_description_xml(&loc, xml).unwrap();
        assert_eq!(renderer.protocol, CastProtocol::Dlna);
        assert_eq!(renderer.friendly_name, "Living Room TV");
        assert_eq!(
            renderer.av_transport_control_url,
            "http://192.168.1.40:8200/upnp/control/AVTransport1"
        );
    }

    #[test]
    fn local_media_cast_server_serves_full_and_ranged_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("demo.mp4");
        std::fs::write(&file, b"0123456789ABCDEF").unwrap();
        let (server, url) =
            LocalMediaCastServer::start(file, "http://127.0.0.1:8200/desc.xml").unwrap();
        let local_url = format!("http://127.0.0.1:{}/demo.mp4", server.port());
        assert!(url.ends_with("/demo.mp4"));

        let resp = ureq::get(&local_url)
            .set("Range", "bytes=4-9")
            .call()
            .unwrap();
        assert_eq!(resp.status(), 206);
        let body = resp.into_string().unwrap();
        assert_eq!(body, "456789");
    }

    #[test]
    fn castv2_protobuf_roundtrips_cleanly() {
        let msg = CastMessage {
            source_id: "sender-muvrix".to_string(),
            destination_id: "receiver-0".to_string(),
            namespace: "urn:x-cast:com.google.cast.receiver".to_string(),
            payload_utf8: r#"{"type":"LAUNCH","appId":"CC1AD845","requestId":1}"#.to_string(),
        };
        let framed = encode_cast_message(&msg);
        let len = u32::from_be_bytes(framed[..4].try_into().unwrap()) as usize;
        assert_eq!(len, framed.len() - 4);
        let decoded = decode_cast_message(&framed[4..]).unwrap();
        assert_eq!(decoded, msg);
    }

    #[test]
    fn parses_mdns_googlecast_response() {
        let mut pkt = Vec::new();
        // Header: 0 questions, 4 answers
        pkt.extend_from_slice(&[0, 0, 0x84, 0, 0, 0, 0, 4, 0, 0, 0, 0]);

        let push_name = |buf: &mut Vec<u8>, name: &str| {
            for label in name.split('.') {
                buf.push(label.len() as u8);
                buf.extend_from_slice(label.as_bytes());
            }
            buf.push(0);
        };

        // 1. PTR _googlecast._tcp.local -> LivingRoom._googlecast._tcp.local
        push_name(&mut pkt, "_googlecast._tcp.local");
        pkt.extend_from_slice(&12_u16.to_be_bytes());
        pkt.extend_from_slice(&1_u16.to_be_bytes());
        pkt.extend_from_slice(&120_u32.to_be_bytes());
        let mut rdata = Vec::new();
        push_name(&mut rdata, "LivingRoom._googlecast._tcp.local");
        pkt.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
        pkt.extend_from_slice(&rdata);

        // 2. SRV LivingRoom._googlecast._tcp.local -> chromecast.local:8009
        push_name(&mut pkt, "LivingRoom._googlecast._tcp.local");
        pkt.extend_from_slice(&33_u16.to_be_bytes());
        pkt.extend_from_slice(&1_u16.to_be_bytes());
        pkt.extend_from_slice(&120_u32.to_be_bytes());
        let mut srv = vec![0, 0, 0, 0];
        srv.extend_from_slice(&8009_u16.to_be_bytes());
        push_name(&mut srv, "chromecast.local");
        pkt.extend_from_slice(&(srv.len() as u16).to_be_bytes());
        pkt.extend_from_slice(&srv);

        // 3. TXT fn=Bedroom TV
        push_name(&mut pkt, "LivingRoom._googlecast._tcp.local");
        pkt.extend_from_slice(&16_u16.to_be_bytes());
        pkt.extend_from_slice(&1_u16.to_be_bytes());
        pkt.extend_from_slice(&120_u32.to_be_bytes());
        let txt_entry = b"fn=Bedroom TV";
        pkt.extend_from_slice(&((1 + txt_entry.len()) as u16).to_be_bytes());
        pkt.push(txt_entry.len() as u8);
        pkt.extend_from_slice(txt_entry);

        // 4. A chromecast.local -> 192.168.1.55
        push_name(&mut pkt, "chromecast.local");
        pkt.extend_from_slice(&1_u16.to_be_bytes());
        pkt.extend_from_slice(&1_u16.to_be_bytes());
        pkt.extend_from_slice(&120_u32.to_be_bytes());
        pkt.extend_from_slice(&4_u16.to_be_bytes());
        pkt.extend_from_slice(&[192, 168, 1, 55]);

        let list = parse_mdns_googlecast_packet(&pkt, None);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].protocol, CastProtocol::Chromecast);
        assert_eq!(list[0].friendly_name, "Bedroom TV");
        assert_eq!(list[0].cast_host.as_deref(), Some("192.168.1.55"));
        assert_eq!(list[0].cast_port, 8009);
    }

    #[test]
    fn parses_windows_dshow_and_macos_camera_outputs() {
        let dshow_stderr = "[dshow @ 000001] \"Integrated Webcam\" (video)\n[dshow @ 000001] \"Microphone\" (audio)\n";
        let win_devs = parse_ffmpeg_dshow_devices(dshow_stderr);
        assert_eq!(win_devs.len(), 1);
        assert_eq!(win_devs[0].uri, "av://dshow:video=Integrated Webcam");

        let mac_json = r#"{"SPCameraDataType":[{"_name":"FaceTime HD Camera"}]}"#;
        let mac_devs = parse_macos_system_profiler_cameras(mac_json);
        assert_eq!(mac_devs.len(), 1);
        assert_eq!(mac_devs[0].uri, "av://avfoundation:0");
    }
}
