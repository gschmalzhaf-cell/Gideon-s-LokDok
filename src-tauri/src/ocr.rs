use serde::Serialize;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;
use tauri::{Emitter, Manager};

#[cfg(target_os = "windows")]
const TESSERACT_LATEST_API: &str =
    "https://api.github.com/repos/tesseract-ocr/tesseract/releases/latest";
#[cfg(any(target_os = "windows", test))]
const ALLOWED_TESSERACT_DOWNLOAD_PREFIX: &str =
    "https://github.com/tesseract-ocr/tesseract/releases/download/";
const TESSDATA_FAST_BASE: &str =
    "https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/main";
const REQUIRED_LANGS: [&str; 2] = ["deu", "eng"];

static MANAGED_ROOT: OnceLock<PathBuf> = OnceLock::new();

#[derive(Debug, Clone)]
pub struct OcrRuntime {
    pub binary: Option<PathBuf>,
    pub source: String,
    pub tessdata_dir: Option<PathBuf>,
    pub version: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct OcrStatus {
    pub available: bool,
    pub binary_found: bool,
    pub languages_ready: bool,
    pub version: String,
    pub source: String,
    pub binary_path: String,
    pub tessdata_dir: String,
    pub missing_languages: Vec<String>,
    pub auto_install_supported: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct OcrSetupProgress {
    pub stage: String,
    pub message: String,
    pub percent: Option<u8>,
}

pub fn init_managed_root(app_data_dir: PathBuf) {
    let _ = MANAGED_ROOT.set(app_data_dir.join("tesseract"));
}

pub fn managed_root(app: Option<&tauri::AppHandle>) -> Option<PathBuf> {
    if let Some(app) = app {
        if let Ok(dir) = app.path().app_data_dir() {
            return Some(dir.join("tesseract"));
        }
    }
    MANAGED_ROOT.get().cloned()
}

fn configure_command(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = cmd;
}

fn binary_filename() -> &'static str {
    if cfg!(target_os = "windows") {
        "tesseract.exe"
    } else {
        "tesseract"
    }
}

fn probe_binary_version(binary: &Path) -> Option<String> {
    let mut cmd = Command::new(binary);
    cmd.arg("--version");
    configure_command(&mut cmd);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let first_line = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .unwrap_or("tesseract")
        .trim()
        .to_string();
    Some(first_line)
}

fn has_traineddata(dir: &Path, lang: &str) -> bool {
    let file = dir.join(format!("{lang}.traineddata"));
    fs::metadata(&file)
        .map(|m| m.is_file() && m.len() > 10_000)
        .unwrap_or(false)
}

fn has_all_required_traineddata(dir: &Path) -> bool {
    REQUIRED_LANGS.iter().all(|lang| has_traineddata(dir, lang))
}

#[allow(unused_mut)]
fn windows_fallback_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(target_os = "windows")]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let base = PathBuf::from(local);
            out.push(base.join("Programs").join("Tesseract-OCR").join("tesseract.exe"));
            out.push(base.join("Tesseract-OCR").join("tesseract.exe"));
        }
        out.push(PathBuf::from(r"C:\Program Files\Tesseract-OCR\tesseract.exe"));
        out.push(PathBuf::from(r"C:\Program Files (x86)\Tesseract-OCR\tesseract.exe"));
    }
    out
}

pub fn resolve_runtime(app: Option<&tauri::AppHandle>) -> OcrRuntime {
    let managed = managed_root(app);
    let managed_tessdata = managed.as_ref().map(|d| d.join("tessdata"));

    // 1. Prefer LokDok's own managed Tesseract installation
    if let Some(root) = &managed {
        let managed_bin = root.join(binary_filename());
        if managed_bin.is_file() {
            if let Some(version) = probe_binary_version(&managed_bin) {
                let tessdata = managed_tessdata
                    .as_ref()
                    .filter(|d| d.is_dir())
                    .cloned();
                return OcrRuntime {
                    binary: Some(managed_bin),
                    source: "lokdok".to_string(),
                    tessdata_dir: tessdata,
                    version,
                };
            }
        }
    }

    // 2. Check common Windows installation directories
    for candidate in windows_fallback_candidates() {
        if candidate.is_file() {
            if let Some(version) = probe_binary_version(&candidate) {
                let sibling_tessdata = candidate.parent().map(|p| p.join("tessdata"));
                let tessdata = pick_tessdata_dir(managed_tessdata.as_deref(), sibling_tessdata.as_deref());
                return OcrRuntime {
                    binary: Some(candidate),
                    source: "system".to_string(),
                    tessdata_dir: tessdata,
                    version,
                };
            }
        }
    }

    // 3. Fall back to `tesseract` on PATH
    let path_bin = PathBuf::from(binary_filename());
    if let Some(version) = probe_binary_version(&path_bin) {
        let tessdata = pick_tessdata_dir(managed_tessdata.as_deref(), None);
        return OcrRuntime {
            binary: Some(path_bin),
            source: "system".to_string(),
            tessdata_dir: tessdata,
            version,
        };
    }

    OcrRuntime {
        binary: None,
        source: "missing".to_string(),
        tessdata_dir: managed_tessdata.filter(|d| d.is_dir()),
        version: String::new(),
    }
}

fn pick_tessdata_dir(managed: Option<&Path>, sibling: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = managed {
        if has_all_required_traineddata(dir) {
            return Some(dir.to_path_buf());
        }
    }
    if let Some(dir) = sibling {
        if has_all_required_traineddata(dir) {
            return Some(dir.to_path_buf());
        }
    }
    if let Some(dir) = managed {
        if dir.is_dir() && REQUIRED_LANGS.iter().any(|l| has_traineddata(dir, l)) {
            return Some(dir.to_path_buf());
        }
    }
    None
}

pub fn parse_list_langs(output: &str) -> Vec<String> {
    output
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with("List of available languages"))
        .map(|l| l.to_string())
        .collect()
}

pub fn find_missing_languages(available: &[String]) -> Vec<String> {
    REQUIRED_LANGS
        .iter()
        .filter(|req| !available.iter().any(|a| a.eq_ignore_ascii_case(req)))
        .map(|s| (*s).to_string())
        .collect()
}

fn installed_languages(runtime: &OcrRuntime) -> Vec<String> {
    if let Some(dir) = &runtime.tessdata_dir {
        if has_all_required_traineddata(dir) {
            return REQUIRED_LANGS.iter().map(|s| (*s).to_string()).collect();
        }
    }
    let Some(binary) = &runtime.binary else {
        return Vec::new();
    };
    let mut cmd = Command::new(binary);
    if let Some(dir) = &runtime.tessdata_dir {
        cmd.arg("--tessdata-dir").arg(dir);
    }
    cmd.arg("--list-langs");
    configure_command(&mut cmd);
    let Ok(out) = cmd.output() else {
        return Vec::new();
    };
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    parse_list_langs(&combined)
}

pub fn get_status(app: Option<&tauri::AppHandle>) -> OcrStatus {
    let runtime = resolve_runtime(app);
    let binary_found = runtime.binary.is_some();
    let langs = if binary_found {
        installed_languages(&runtime)
    } else {
        Vec::new()
    };
    let missing_languages = find_missing_languages(&langs);
    let languages_ready = binary_found && missing_languages.is_empty();
    let auto_install_supported = cfg!(target_os = "windows") || binary_found;

    OcrStatus {
        available: binary_found && languages_ready,
        binary_found,
        languages_ready,
        version: runtime.version,
        source: runtime.source,
        binary_path: runtime
            .binary
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        tessdata_dir: runtime
            .tessdata_dir
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        missing_languages,
        auto_install_supported,
    }
}

pub fn kind_of(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") | Some("jpg") | Some("jpeg") | Some("tif") | Some("tiff") | Some("bmp") => {
            "bild"
        }
        Some("txt") | Some("md") => "text",
        Some("pdf") => "pdf",
        _ => "sonstiges",
    }
}

pub fn extract_text(path: &Path, kind: &str) -> (String, String) {
    let runtime = resolve_runtime(None);
    extract_text_with_runtime(path, kind, &runtime)
}

pub fn extract_text_with_runtime(
    path: &Path,
    kind: &str,
    runtime: &OcrRuntime,
) -> (String, String) {
    match kind {
        "text" => match fs::read_to_string(path) {
            Ok(content) => (content, "erledigt".to_string()),
            Err(e) => (String::new(), format!("fehler: {e}")),
        },
        "bild" => ocr_image(path, runtime),
        "pdf" => extract_pdf_text(path, runtime),
        _ => (String::new(), "uebersprungen".to_string()),
    }
}

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(prefix: &str) -> Result<Self, String> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "lokdok-{prefix}-{}-{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const MAX_PDF_OCR_PAGES: usize = 25;

fn filter_names(dict: &lopdf::Dictionary) -> Vec<String> {
    match dict.get(b"Filter") {
        Ok(lopdf::Object::Name(n)) => vec![String::from_utf8_lossy(n).to_string()],
        Ok(lopdf::Object::Array(arr)) => arr
            .iter()
            .filter_map(|o| match o {
                lopdf::Object::Name(n) => Some(String::from_utf8_lossy(n).to_string()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn dict_u32(dict: &lopdf::Dictionary, key: &[u8]) -> Option<u32> {
    match dict.get(key) {
        Ok(lopdf::Object::Integer(i)) if *i > 0 => u32::try_from(*i).ok(),
        _ => None,
    }
}

fn dict_i64(dict: &lopdf::Dictionary, key: &[u8]) -> Option<i64> {
    match dict.get(key) {
        Ok(lopdf::Object::Integer(i)) => Some(*i),
        _ => None,
    }
}

fn resolve_colorspace_channels(doc: &lopdf::Document, dict: &lopdf::Dictionary) -> Option<(u8, bool)> {
    let cs_obj = dict.get(b"ColorSpace").ok()?;
    let resolved = match cs_obj {
        lopdf::Object::Reference(id) => doc.get_object(*id).ok()?,
        other => other,
    };
    match resolved {
        lopdf::Object::Name(n) => match n.as_slice() {
            b"DeviceGray" | b"G" => Some((1, false)),
            b"DeviceRGB" | b"RGB" => Some((3, false)),
            b"DeviceCMYK" | b"CMYK" => Some((4, true)),
            _ => None,
        },
        lopdf::Object::Array(arr) if !arr.is_empty() => {
            if let lopdf::Object::Name(first) = &arr[0] {
                match first.as_slice() {
                    b"DeviceGray" | b"CalGray" => Some((1, false)),
                    b"DeviceRGB" | b"CalRGB" => Some((3, false)),
                    b"DeviceCMYK" => Some((4, true)),
                    b"ICCBased" if arr.len() >= 2 => {
                        let icc_obj = match &arr[1] {
                            lopdf::Object::Reference(id) => doc.get_object(*id).ok()?,
                            other => other,
                        };
                        if let lopdf::Object::Stream(st) = icc_obj {
                            let n = dict_u32(&st.dict, b"N")?;
                            match n {
                                1 => Some((1, false)),
                                3 => Some((3, false)),
                                4 => Some((4, true)),
                                _ => None,
                            }
                        } else {
                            None
                        }
                    }
                    _ => None,
                }
            } else {
                None
            }
        }
        _ => None,
    }
}

fn paeth_predictor(a: u8, b: u8, c: u8) -> u8 {
    let a = a as i32;
    let b = b as i32;
    let c = c as i32;
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

pub fn unfilter_png_predictor(
    data: &[u8],
    width: usize,
    height: usize,
    channels: usize,
    bpc: usize,
) -> Option<Vec<u8>> {
    let row_bytes = (width * channels * bpc).div_ceil(8);
    let stride = row_bytes + 1;
    if data.len() < height * stride {
        return None;
    }
    let bpp = (channels * bpc).div_ceil(8).max(1);
    let mut out = vec![0u8; height * row_bytes];
    for y in 0..height {
        let filter = data[y * stride];
        let src = &data[y * stride + 1..y * stride + 1 + row_bytes];
        let row_start = y * row_bytes;
        for x in 0..row_bytes {
            let left = if x >= bpp { out[row_start + x - bpp] } else { 0 };
            let up = if y > 0 { out[(y - 1) * row_bytes + x] } else { 0 };
            let up_left = if y > 0 && x >= bpp {
                out[(y - 1) * row_bytes + x - bpp]
            } else {
                0
            };
            let recon = match filter {
                0 => src[x],
                1 => src[x].wrapping_add(left),
                2 => src[x].wrapping_add(up),
                3 => src[x].wrapping_add(((left as u16 + up as u16) / 2) as u8),
                4 => src[x].wrapping_add(paeth_predictor(left, up, up_left)),
                _ => return None,
            };
            out[row_start + x] = recon;
        }
    }
    Some(out)
}

pub fn build_pnm_image(
    width: u32,
    height: u32,
    channels: u8,
    is_cmyk: bool,
    bpc: u8,
    pixels: &[u8],
) -> Option<(&'static str, Vec<u8>)> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 {
        return None;
    }
    if bpc == 1 && channels == 1 {
        let row_bytes = w.div_ceil(8);
        let needed = row_bytes.checked_mul(h)?;
        if pixels.len() < needed {
            return None;
        }
        // PDF 1-bit DeviceGray: 0 = black, 1 = white; PBM P4: 1 = black, 0 = white
        let mut out = format!("P4\n{width} {height}\n").into_bytes();
        out.extend(pixels[..needed].iter().map(|b| !*b));
        return Some(("pbm", out));
    }
    if bpc != 8 {
        return None;
    }
    match (channels, is_cmyk) {
        (1, false) => {
            let needed = w.checked_mul(h)?;
            if pixels.len() < needed {
                return None;
            }
            let mut out = format!("P5\n{width} {height}\n255\n").into_bytes();
            out.extend_from_slice(&pixels[..needed]);
            Some(("pgm", out))
        }
        (3, false) => {
            let needed = w.checked_mul(h)?.checked_mul(3)?;
            if pixels.len() < needed {
                return None;
            }
            let mut out = format!("P6\n{width} {height}\n255\n").into_bytes();
            out.extend_from_slice(&pixels[..needed]);
            Some(("ppm", out))
        }
        (4, true) => {
            let needed = w.checked_mul(h)?.checked_mul(4)?;
            if pixels.len() < needed {
                return None;
            }
            let mut out = format!("P6\n{width} {height}\n255\n").into_bytes();
            out.reserve(w * h * 3);
            for chunk in pixels[..needed].chunks_exact(4) {
                let c = chunk[0] as u32;
                let m = chunk[1] as u32;
                let y = chunk[2] as u32;
                let k = chunk[3] as u32;
                let r = ((255 - c) * (255 - k)) / 255;
                let g = ((255 - m) * (255 - k)) / 255;
                let b = ((255 - y) * (255 - k)) / 255;
                out.push(r as u8);
                out.push(g as u8);
                out.push(b as u8);
            }
            Some(("ppm", out))
        }
        _ => None,
    }
}

pub fn build_ccitt_tiff(
    width: u32,
    height: u32,
    k_param: i64,
    black_is_1: bool,
    raw_fax: &[u8],
) -> Vec<u8> {
    // Little-endian classic TIFF wrapping raw CCITT Group 3 (K >= 0) or Group 4 (K < 0) strip
    let compression: u32 = if k_param < 0 { 4 } else { 3 };
    let photometric: u32 = if black_is_1 { 1 } else { 0 };
    let num_entries: u16 = 9;
    let ifd_offset: u32 = 8;
    let data_offset: u32 = ifd_offset + 2 + (num_entries as u32) * 12 + 4;

    let mut out = Vec::with_capacity(data_offset as usize + raw_fax.len());
    out.extend_from_slice(b"II"); // little-endian
    out.extend_from_slice(&42u16.to_le_bytes());
    out.extend_from_slice(&ifd_offset.to_le_bytes());
    out.extend_from_slice(&num_entries.to_le_bytes());

    let mut push_tag = |tag: u16, ty: u16, count: u32, val: u32| {
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&ty.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&val.to_le_bytes());
    };

    // Tags must be in ascending numeric order
    push_tag(256, 4, 1, width); // ImageWidth (LONG)
    push_tag(257, 4, 1, height); // ImageLength (LONG)
    push_tag(258, 3, 1, 1); // BitsPerSample = 1 (SHORT)
    push_tag(259, 3, 1, compression); // Compression: 3=CCITT G3, 4=CCITT G4
    push_tag(262, 3, 1, photometric); // PhotometricInterpretation
    push_tag(273, 4, 1, data_offset); // StripOffsets
    push_tag(277, 3, 1, 1); // SamplesPerPixel = 1
    push_tag(278, 4, 1, height); // RowsPerStrip
    push_tag(279, 4, 1, raw_fax.len() as u32); // StripByteCounts
    out.extend_from_slice(&0u32.to_le_bytes()); // Next IFD = 0
    out.extend_from_slice(raw_fax);
    out
}

fn decode_parms_dict<'a>(
    doc: &'a lopdf::Document,
    dict: &'a lopdf::Dictionary,
) -> Option<&'a lopdf::Dictionary> {
    let obj = dict.get(b"DecodeParms").ok()?;
    let resolved = match obj {
        lopdf::Object::Reference(id) => doc.get_object(*id).ok()?,
        other => other,
    };
    match resolved {
        lopdf::Object::Dictionary(d) => Some(d),
        lopdf::Object::Array(arr) => arr.first().and_then(|item| {
            let item = match item {
                lopdf::Object::Reference(id) => doc.get_object(*id).ok()?,
                other => other,
            };
            item.as_dict().ok()
        }),
        _ => None,
    }
}

fn extract_image_stream_to_file(
    doc: &lopdf::Document,
    stream: &lopdf::Stream,
    out_dir: &Path,
    stem: &str,
) -> Option<PathBuf> {
    if matches!(stream.dict.get(b"ImageMask"), Ok(lopdf::Object::Boolean(true))) {
        return None;
    }
    let width = dict_u32(&stream.dict, b"Width")?;
    let height = dict_u32(&stream.dict, b"Height")?;
    if width < 32 || height < 32 {
        return None;
    }

    let filters = filter_names(&stream.dict);
    let last_filter = filters.last().map(|s| s.as_str()).unwrap_or("");

    match last_filter {
        "DCTDecode" => {
            // If wrapped in FlateDecode -> DCTDecode, decompress Flate first; otherwise raw content is JPEG.
            let jpeg_bytes = if filters.len() == 1 {
                stream.content.clone()
            } else {
                stream.decompressed_content().ok()?
            };
            if jpeg_bytes.len() < 4 {
                return None;
            }
            let path = out_dir.join(format!("{stem}.jpg"));
            fs::write(&path, jpeg_bytes).ok()?;
            Some(path)
        }
        "JPXDecode" => {
            let jp2_bytes = if filters.len() == 1 {
                stream.content.clone()
            } else {
                stream.decompressed_content().ok()?
            };
            let path = out_dir.join(format!("{stem}.jp2"));
            fs::write(&path, jp2_bytes).ok()?;
            Some(path)
        }
        "CCITTFaxDecode" => {
            let fax_bytes = if filters.len() == 1 {
                stream.content.clone()
            } else {
                return None;
            };
            let parms = decode_parms_dict(doc, &stream.dict);
            let k_param = parms.and_then(|p| dict_i64(p, b"K")).unwrap_or(0);
            let black_is_1 = parms
                .and_then(|p| match p.get(b"BlackIs1") {
                    Ok(lopdf::Object::Boolean(b)) => Some(*b),
                    _ => None,
                })
                .unwrap_or(false);
            let tiff = build_ccitt_tiff(width, height, k_param, black_is_1, &fax_bytes);
            let path = out_dir.join(format!("{stem}.tif"));
            fs::write(&path, tiff).ok()?;
            Some(path)
        }
        "FlateDecode" | "" => {
            let bpc = dict_u32(&stream.dict, b"BitsPerComponent").unwrap_or(8) as u8;
            let (channels, is_cmyk) = resolve_colorspace_channels(doc, &stream.dict)?;
            let mut raw = if last_filter == "FlateDecode" {
                stream.decompressed_content().ok()?
            } else {
                stream.content.clone()
            };
            let predictor = decode_parms_dict(doc, &stream.dict)
                .and_then(|p| dict_i64(p, b"Predictor"))
                .unwrap_or(1);
            if (10..=15).contains(&predictor) {
                raw = unfilter_png_predictor(
                    &raw,
                    width as usize,
                    height as usize,
                    channels as usize,
                    bpc as usize,
                )?;
            } else if predictor > 1 {
                // TIFF Predictor 2 or unsupported predictor — skip cleanly for OS renderer fallback
                return None;
            }
            let (ext, bytes) = build_pnm_image(width, height, channels, is_cmyk, bpc, &raw)?;
            let path = out_dir.join(format!("{stem}.{ext}"));
            fs::write(&path, bytes).ok()?;
            Some(path)
        }
        _ => None,
    }
}

fn collect_xobject_images_from_resources(
    doc: &lopdf::Document,
    resources: &lopdf::Dictionary,
    out_dir: &Path,
    page_num: u32,
    counter: &mut usize,
    visited: &mut std::collections::HashSet<lopdf::ObjectId>,
    out_files: &mut Vec<PathBuf>,
    found_any_image: &mut bool,
) {
    let Ok(xobj_raw) = resources.get(b"XObject") else {
        return;
    };
    let xobj_dict = match xobj_raw {
        lopdf::Object::Reference(id) => match doc.get_object(*id) {
            Ok(lopdf::Object::Dictionary(d)) => d,
            _ => return,
        },
        lopdf::Object::Dictionary(d) => d,
        _ => return,
    };

    for (_name, entry) in xobj_dict.iter() {
        let stream = match entry {
            lopdf::Object::Reference(id) => {
                if !visited.insert(*id) {
                    continue;
                }
                match doc.get_object(*id) {
                    Ok(lopdf::Object::Stream(s)) => s,
                    _ => continue,
                }
            }
            lopdf::Object::Stream(s) => s,
            _ => continue,
        };

        let subtype = match stream.dict.get(b"Subtype") {
            Ok(lopdf::Object::Name(n)) => n.as_slice(),
            _ => continue,
        };

        if subtype == b"Image" {
            *found_any_image = true;
            *counter += 1;
            let stem = format!("p{page_num:03}_img{:03}", *counter);
            if let Some(file) = extract_image_stream_to_file(doc, stream, out_dir, &stem) {
                out_files.push(file);
            }
        } else if subtype == b"Form" {
            if let Ok(form_res_raw) = stream.dict.get(b"Resources") {
                let form_res = match form_res_raw {
                    lopdf::Object::Reference(id) => doc.get_object(*id).ok().and_then(|o| o.as_dict().ok()),
                    lopdf::Object::Dictionary(d) => Some(d),
                    _ => None,
                };
                if let Some(res_dict) = form_res {
                    collect_xobject_images_from_resources(
                        doc,
                        res_dict,
                        out_dir,
                        page_num,
                        counter,
                        visited,
                        out_files,
                        found_any_image,
                    );
                }
            }
        }
    }
}

pub fn extract_pdf_page_images(
    doc: &lopdf::Document,
    page_id: lopdf::ObjectId,
    page_num: u32,
    out_dir: &Path,
) -> (Vec<PathBuf>, bool) {
    let mut out_files = Vec::new();
    let mut found_any_image = false;
    let mut counter = 0usize;
    let mut visited = std::collections::HashSet::new();
    if let Ok((inline_res, ref_ids)) = doc.get_page_resources(page_id) {
        if let Some(resources) = inline_res {
            collect_xobject_images_from_resources(
                doc,
                resources,
                out_dir,
                page_num,
                &mut counter,
                &mut visited,
                &mut out_files,
                &mut found_any_image,
            );
        }
        for res_id in ref_ids {
            if let Ok(lopdf::Object::Dictionary(resources)) = doc.get_object(res_id) {
                collect_xobject_images_from_resources(
                    doc,
                    resources,
                    out_dir,
                    page_num,
                    &mut counter,
                    &mut visited,
                    &mut out_files,
                    &mut found_any_image,
                );
            }
        }
    }
    (out_files, found_any_image)
}

fn collect_sorted_pngs(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("png"))
                .unwrap_or(false)
        })
        .collect();
    files.sort();
    files
}

fn render_pdf_pages_with_pdftoppm(pdf_path: &Path, out_dir: &Path) -> Vec<PathBuf> {
    let prefix = out_dir.join("page");
    let mut cmd = Command::new("pdftoppm");
    cmd.arg("-png")
        .arg("-r")
        .arg("200")
        .arg("-l")
        .arg(MAX_PDF_OCR_PAGES.to_string())
        .arg(pdf_path)
        .arg(&prefix);
    configure_command(&mut cmd);
    match cmd.output() {
        Ok(out) if out.status.success() => collect_sorted_pngs(out_dir),
        _ => Vec::new(),
    }
}

#[cfg(target_os = "windows")]
fn render_pdf_pages_windows_winrt(pdf_path: &Path, out_dir: &Path) -> Vec<PathBuf> {
    // Uses Windows 10/11 built-in Windows.Data.Pdf.PdfDocument (no external tools required).
    // Paths are passed via environment variables to avoid any quoting or injection issues.
    let ps_script = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
  $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
})[0]
$asTaskAction = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
  $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction'
})[0]
function AwaitOp($op, $resultType) {
  $task = $asTaskGeneric.MakeGenericMethod($resultType).Invoke($null, @($op))
  $task.Wait() | Out-Null
  return $task.Result
}
function AwaitAction($act) {
  $task = $asTaskAction.Invoke($null, @($act))
  $task.Wait() | Out-Null
}
[Windows.Storage.StorageFile, Windows.Storage, ContentType=WindowsRuntime] | Out-Null
[Windows.Data.Pdf.PdfDocument, Windows.Data.Pdf, ContentType=WindowsRuntime] | Out-Null
[Windows.Data.Pdf.PdfPageRenderOptions, Windows.Data.Pdf, ContentType=WindowsRuntime] | Out-Null
[Windows.Storage.Streams.InMemoryRandomAccessStream, Windows.Storage.Streams, ContentType=WindowsRuntime] | Out-Null
$pdfPath = $env:LOKDOK_PDF_PATH
$outDir = $env:LOKDOK_OUT_DIR
$maxPages = [int]$env:LOKDOK_MAX_PAGES
$file = AwaitOp ([Windows.Storage.StorageFile]::GetFileFromPathAsync($pdfPath)) ([Windows.Storage.StorageFile])
$pdf = AwaitOp ([Windows.Data.Pdf.PdfDocument]::LoadFromFileAsync($file)) ([Windows.Data.Pdf.PdfDocument])
$count = [Math]::Min([int]$pdf.PageCount, $maxPages)
for ($i = 0; $i -lt $count; $i++) {
  $page = $pdf.GetPage($i)
  $opts = New-Object Windows.Data.Pdf.PdfPageRenderOptions
  $opts.DestinationWidth = [uint32]([Math]::Max(1200, [Math]::Round($page.Size.Width * 2.2)))
  $stream = New-Object Windows.Storage.Streams.InMemoryRandomAccessStream
  AwaitAction ($page.RenderToStreamAsync($stream, $opts))
  $stream.Seek(0)
  $reader = New-Object Windows.Storage.Streams.DataReader($stream.GetInputStreamAt(0))
  $size = [uint32]$stream.Size
  AwaitOp ($reader.LoadAsync($size)) ([uint32]) | Out-Null
  $bytes = New-Object byte[] $size
  $reader.ReadBytes($bytes)
  $outFile = Join-Path $outDir ("page-{0:D3}.png" -f ($i + 1))
  [System.IO.File]::WriteAllBytes($outFile, $bytes)
  $reader.Dispose()
  $stream.Dispose()
  $page.Dispose()
}
"#;

    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        ps_script,
    ])
    .env("LOKDOK_PDF_PATH", pdf_path)
    .env("LOKDOK_OUT_DIR", out_dir)
    .env("LOKDOK_MAX_PAGES", MAX_PDF_OCR_PAGES.to_string());
    configure_command(&mut cmd);

    match cmd.output() {
        Ok(out) if out.status.success() => collect_sorted_pngs(out_dir),
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if !err.is_empty() {
                crate::logging::append_global(
                    "WARN",
                    &format!("Windows PDF-Renderer (WinRT) fehlgeschlagen: {err}"),
                );
            }
            Vec::new()
        }
        Err(_) => Vec::new(),
    }
}

fn render_pdf_pages_os(pdf_path: &Path, out_dir: &Path) -> Vec<PathBuf> {
    let via_poppler = render_pdf_pages_with_pdftoppm(pdf_path, out_dir);
    if !via_poppler.is_empty() {
        return via_poppler;
    }
    #[cfg(target_os = "windows")]
    {
        return render_pdf_pages_windows_winrt(pdf_path, out_dir);
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

fn ocr_image_files(files: &[PathBuf], runtime: &OcrRuntime) -> (Vec<String>, Option<String>) {
    let mut texts = Vec::new();
    let mut first_error: Option<String> = None;
    for img in files {
        let (text, status) = ocr_image(img, runtime);
        if status == "erledigt" && !text.trim().is_empty() {
            texts.push(text.trim().to_string());
        } else if status.starts_with("fehler:") && first_error.is_none() {
            first_error = Some(status);
        }
    }
    (texts, first_error)
}

fn extract_pdf_text(path: &Path, runtime: &OcrRuntime) -> (String, String) {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string());

    let mut page_texts: Vec<String> = Vec::new();
    let mut pages_needing_ocr: Vec<(u32, lopdf::ObjectId)> = Vec::new();
    let mut any_page_ok = false;
    let mut load_err: Option<String> = None;
    let mut page_err: Option<String> = None;
    let mut found_embedded_image = false;
    let mut ocr_err: Option<String> = None;

    let loaded_doc = match lopdf::Document::load(path) {
        Ok(d) => Some(d),
        Err(e) => {
            load_err = Some(e.to_string());
            crate::logging::append_global(
                "WARN",
                &format!("PDF-Struktur mit lopdf nicht lesbar für {file_name}: {e}"),
            );
            None
        }
    };

    if let Some(doc) = &loaded_doc {
        let pages = doc.get_pages();
        if pages.is_empty() {
            crate::logging::append_global(
                "WARN",
                &format!("PDF ohne Seiten / Text: {file_name}"),
            );
            return (String::new(), "kein_text".to_string());
        }

        // Layer 1: Extract embedded text layer per page (BTreeMap keeps ascending page order)
        for (&page_num, &page_id) in &pages {
            match doc.extract_text(&[page_num]) {
                Ok(raw) => {
                    any_page_ok = true;
                    let cleaned = raw.replace('\u{000c}', "").trim().to_string();
                    if !cleaned.is_empty() {
                        page_texts.push(cleaned);
                    } else if pages_needing_ocr.len() < MAX_PDF_OCR_PAGES {
                        pages_needing_ocr.push((page_num, page_id));
                    }
                }
                Err(e) => {
                    page_err = Some(e.to_string());
                    if pages_needing_ocr.len() < MAX_PDF_OCR_PAGES {
                        pages_needing_ocr.push((page_num, page_id));
                    }
                    crate::logging::append_global(
                        "WARN",
                        &format!("PDF-Textextraktion Seite {page_num} für {file_name}: {e}"),
                    );
                }
            }
        }

        // Layer 2: Extract embedded raster scan images from pages without text and run Tesseract OCR
        if !pages_needing_ocr.is_empty() {
            if let Ok(tmp) = TempDirGuard::new("pdf-img") {
                let mut extracted_files = Vec::new();
                for &(page_num, page_id) in &pages_needing_ocr {
                    let (files, has_img) = extract_pdf_page_images(doc, page_id, page_num, tmp.path());
                    if has_img {
                        found_embedded_image = true;
                    }
                    extracted_files.extend(files);
                }
                if !extracted_files.is_empty() && runtime.binary.is_some() {
                    let (ocr_parts, err) = ocr_image_files(&extracted_files, runtime);
                    if !ocr_parts.is_empty() {
                        crate::logging::append_global(
                            "INFO",
                            &format!(
                                "PDF-OCR (eingebettete Scan-Bilder) erfolgreich für {file_name}: {} Seite(n)/Bild(er) ausgelesen",
                                ocr_parts.len()
                            ),
                        );
                        page_texts.extend(ocr_parts);
                    }
                    if ocr_err.is_none() {
                        ocr_err = err;
                    }
                }
            }
        }
    }

    // Layer 3: If still empty (e.g. vector outlines, JBIG2, unsupported filter, or lopdf load failure),
    // render pages via pdftoppm or Windows built-in WinRT PdfDocument and run Tesseract OCR.
    if page_texts.is_empty() && runtime.binary.is_some() {
        if let Ok(tmp) = TempDirGuard::new("pdf-render") {
            let rendered = render_pdf_pages_os(path, tmp.path());
            if !rendered.is_empty() {
                let (ocr_parts, err) = ocr_image_files(&rendered, runtime);
                if !ocr_parts.is_empty() {
                    crate::logging::append_global(
                        "INFO",
                        &format!(
                            "PDF-OCR (Seiten-Rendering) erfolgreich für {file_name}: {} Seite(n) ausgelesen",
                            ocr_parts.len()
                        ),
                    );
                    page_texts.extend(ocr_parts);
                }
                if ocr_err.is_none() {
                    ocr_err = err;
                }
            }
        }
    }

    let combined = page_texts.join("\n\n").trim().to_string();
    if !combined.is_empty() {
        return (combined, "erledigt".to_string());
    }

    if found_embedded_image && runtime.binary.is_none() {
        let msg = "fehler: Tesseract OCR nicht installiert (für gescannte PDFs)".to_string();
        crate::logging::append_global("WARN", &format!("PDF-OCR für {file_name}: {msg}"));
        return (String::new(), msg);
    }

    if let Some(err) = ocr_err {
        return (String::new(), err);
    }

    if let Some(err) = load_err {
        let msg = format!("fehler: PDF-Textextraktion fehlgeschlagen ({err})");
        crate::logging::append_global(
            "ERROR",
            &format!("PDF-Textextraktion fehlgeschlagen für {file_name}: {err}"),
        );
        return (String::new(), msg);
    }

    if !any_page_ok {
        if let Some(err) = page_err {
            let msg = format!("fehler: PDF-Textextraktion fehlgeschlagen ({err})");
            crate::logging::append_global(
                "ERROR",
                &format!("PDF-Textextraktion fehlgeschlagen für {file_name}: {err}"),
            );
            return (String::new(), msg);
        }
    }

    crate::logging::append_global(
        "WARN",
        &format!(
            "PDF ohne erkennbaren Text: {file_name} (kein eingebetteter Text und kein OCR-Text erkannt)"
        ),
    );
    (String::new(), "kein_text".to_string())
}

pub fn inspect_magic_header(path: &Path) -> (String, String) {
    let mut file = match File::open(path) {
        Ok(f) => f,
        Err(_) => return (String::new(), "application/octet-stream (nicht lesbar)".to_string()),
    };
    let mut buf = [0u8; 64];
    let n = match file.read(&mut buf) {
        Ok(n) => n,
        Err(_) => return (String::new(), "application/octet-stream (nicht lesbar)".to_string()),
    };
    let bytes = &buf[..n];
    let magic_hex = bytes
        .iter()
        .take(16)
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ");

    if bytes.is_empty() {
        return (magic_hex, "application/octet-stream (leere Datei)".to_string());
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    let guessed = guess_mime_from_header(bytes, ext.as_deref());
    (magic_hex, guessed)
}

fn guess_mime_from_header(bytes: &[u8], ext: Option<&str>) -> String {
    // ZIP / OpenXML / OpenDocument containers
    if bytes.len() >= 4
        && (&bytes[..4] == b"PK\x03\x04"
            || &bytes[..4] == b"PK\x05\x06"
            || &bytes[..4] == b"PK\x07\x08")
    {
        return match ext {
            Some("docx") => {
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document (ZIP/DOCX)"
                    .to_string()
            }
            Some("xlsx") => {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet (ZIP/XLSX)"
                    .to_string()
            }
            Some("pptx") => {
                "application/vnd.openxmlformats-officedocument.presentationml.presentation (ZIP/PPTX)"
                    .to_string()
            }
            Some("odt") => "application/vnd.oasis.opendocument.text (ZIP/ODT)".to_string(),
            Some("ods") => "application/vnd.oasis.opendocument.spreadsheet (ZIP/ODS)".to_string(),
            Some("odp") => "application/vnd.oasis.opendocument.presentation (ZIP/ODP)".to_string(),
            Some("epub") => "application/epub+zip (ZIP/EPUB)".to_string(),
            _ => "application/zip (ZIP / Office .docx/.xlsx/.odt)".to_string(),
        };
    }

    // Legacy MS Office / Outlook OLE2 Compound File
    if bytes.len() >= 4 && bytes[..4] == [0xD0, 0xCF, 0x11, 0xE0] {
        return match ext {
            Some("msg") => "application/vnd.ms-outlook (OLE2/MSG)".to_string(),
            Some("doc") => "application/msword (OLE2/DOC)".to_string(),
            Some("xls") => "application/vnd.ms-excel (OLE2/XLS)".to_string(),
            Some("ppt") => "application/vnd.ms-powerpoint (OLE2/PPT)".to_string(),
            _ => "application/x-ole-storage (Legacy MS Office / MSG)".to_string(),
        };
    }

    // ISO Base Media (HEIC / HEIF / AVIF / MP4 / MOV)
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        return match &bytes[8..12] {
            b"heic" | b"heix" | b"hevc" | b"hevx" | b"mif1" | b"msf1" => {
                "image/heic (HEIC/HEIF)".to_string()
            }
            b"avif" | b"avis" => "image/avif (AVIF)".to_string(),
            b"qt  " => "video/quicktime (MOV)".to_string(),
            b"M4A " => "audio/mp4 (M4A)".to_string(),
            _ => "video/mp4 (ISO-BMFF/MP4)".to_string(),
        };
    }

    // RIFF containers (WebP, WAV, AVI)
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" {
        return match &bytes[8..12] {
            b"WEBP" => "image/webp (WebP)".to_string(),
            b"WAVE" => "audio/wav (WAV)".to_string(),
            b"AVI " => "video/x-msvideo (AVI)".to_string(),
            _ => "application/octet-stream (RIFF-Container)".to_string(),
        };
    }

    if bytes.starts_with(b"%PDF-") {
        return "application/pdf (PDF)".to_string();
    }
    if bytes.len() >= 8 && bytes[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return "image/png (PNG)".to_string();
    }
    if bytes.len() >= 3 && bytes[..3] == [0xFF, 0xD8, 0xFF] {
        return "image/jpeg (JPEG)".to_string();
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return "image/gif (GIF)".to_string();
    }
    if bytes.len() >= 4
        && (bytes[..4] == [0x49, 0x49, 0x2A, 0x00] || bytes[..4] == [0x4D, 0x4D, 0x00, 0x2A])
    {
        return "image/tiff (TIFF)".to_string();
    }
    if bytes.starts_with(b"BM") {
        return "image/bmp (BMP)".to_string();
    }
    if bytes.starts_with(b"{\\rtf") {
        return "application/rtf (RTF)".to_string();
    }
    if bytes.len() >= 2 && bytes[..2] == [0x1F, 0x8B] {
        return "application/gzip (GZIP)".to_string();
    }
    if bytes.len() >= 6 && bytes[..6] == [0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C] {
        return "application/x-7z-compressed (7-Zip)".to_string();
    }
    if bytes.len() >= 6 && bytes[..6] == [0x52, 0x61, 0x72, 0x21, 0x1A, 0x07] {
        return "application/vnd.rar (RAR)".to_string();
    }
    if bytes.starts_with(b"SQLite format 3\0") {
        return "application/vnd.sqlite3 (SQLite)".to_string();
    }
    if bytes.starts_with(b"MZ") {
        return "application/vnd.microsoft.portable-executable (Windows EXE/DLL)".to_string();
    }
    if bytes.starts_with(b"\x7FELF") {
        return "application/x-elf (ELF-Binärdatei)".to_string();
    }

    // Text-based header inspection (strip optional UTF-8 BOM)
    let text_bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if let Ok(as_str) = std::str::from_utf8(text_bytes) {
        let trimmed = as_str.trim_start();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("from:")
            || lower.starts_with("mime-version:")
            || lower.starts_with("return-path:")
            || lower.starts_with("delivered-to:")
            || lower.starts_with("received:")
            || lower.starts_with("subject:")
            || ext == Some("eml")
        {
            return "message/rfc822 (E-Mail / EML)".to_string();
        }
        if lower.starts_with("begin:vcard") {
            return "text/vcard (vCard)".to_string();
        }
        if lower.starts_with("begin:vcalendar") {
            return "text/calendar (iCalendar / ICS)".to_string();
        }
        if lower.starts_with("<svg") {
            return "image/svg+xml (SVG)".to_string();
        }
        if lower.starts_with("<!doctype html") || lower.starts_with("<html") {
            return "text/html (HTML)".to_string();
        }
        if lower.starts_with("<?xml") {
            return "application/xml (XML)".to_string();
        }
        if (trimmed.starts_with('{') || trimmed.starts_with('[')) && ext == Some("json") {
            return "application/json (JSON)".to_string();
        }
        if ext == Some("csv") {
            return "text/csv (CSV)".to_string();
        }
        if text_bytes
            .iter()
            .all(|&b| b == b'\n' || b == b'\r' || b == b'\t' || b >= 0x20)
        {
            return "text/plain (Textbasiert)".to_string();
        }
    }

    "application/octet-stream (Unbekanntes Binärformat)".to_string()
}

pub fn classify_ocr_output(stdout: &[u8]) -> (String, String) {
    let cleaned = String::from_utf8_lossy(stdout)
        .replace('\u{000c}', "")
        .trim()
        .to_string();
    if cleaned.is_empty() {
        (String::new(), "kein_text".to_string())
    } else {
        (cleaned, "erledigt".to_string())
    }
}

fn ocr_image(path: &Path, runtime: &OcrRuntime) -> (String, String) {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string());
    let Some(binary) = &runtime.binary else {
        let msg = "fehler: Tesseract OCR nicht installiert (kann in den Einstellungen automatisch eingerichtet werden)".to_string();
        crate::logging::append_global("WARN", &format!("OCR übersprungen für {file_name}: {msg}"));
        return (String::new(), msg);
    };
    let mut cmd = Command::new(binary);
    if let Some(tessdata) = &runtime.tessdata_dir {
        cmd.arg("--tessdata-dir").arg(tessdata);
    }
    cmd.arg(path).arg("stdout").arg("-l").arg("deu+eng");
    configure_command(&mut cmd);

    match cmd.output() {
        Ok(out) if out.status.success() => {
            let (text, status) = classify_ocr_output(&out.stdout);
            if status == "kein_text" {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let detail = if stderr.is_empty() {
                    format!("OCR ohne Text: {file_name} (Tesseract exit 0, aber kein lesbarer Text erkannt)")
                } else {
                    format!("OCR ohne Text: {file_name} (stderr: {stderr})")
                };
                crate::logging::append_global("WARN", &detail);
            }
            (text, status)
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let err_msg = if stderr.is_empty() {
                format!("Tesseract beendet mit Status {}", out.status)
            } else {
                stderr
            };
            crate::logging::append_global(
                "ERROR",
                &format!("OCR fehlgeschlagen für {file_name}: {err_msg}"),
            );
            (String::new(), format!("fehler: {err_msg}"))
        }
        Err(e) => {
            crate::logging::append_global(
                "ERROR",
                &format!("OCR-Prozessfehler für {file_name}: {e}"),
            );
            (
                String::new(),
                format!("fehler: tesseract nicht verfügbar ({e})"),
            )
        }
    }
}

#[cfg(any(target_os = "windows", test))]
pub fn validate_tesseract_download_url(url: &str) -> Result<(), String> {
    if !url.starts_with(ALLOWED_TESSERACT_DOWNLOAD_PREFIX)
        || url.contains("..")
        || url.chars().any(char::is_whitespace)
    {
        return Err("Ungültige Download-URL für Tesseract OCR.".to_string());
    }
    Ok(())
}

#[cfg(any(target_os = "windows", test))]
pub fn parse_tesseract_windows_asset(value: &serde_json::Value) -> Result<(String, String), String> {
    let assets = value["assets"]
        .as_array()
        .ok_or_else(|| "Offizielles Tesseract-Release enthält keine Dateien.".to_string())?;
    let chosen = assets
        .iter()
        .find(|a| {
            a["name"]
                .as_str()
                .map(|n| {
                    let lower = n.to_ascii_lowercase();
                    lower.contains("w64") && lower.ends_with(".exe")
                })
                .unwrap_or(false)
        })
        .or_else(|| {
            assets.iter().find(|a| {
                a["name"]
                    .as_str()
                    .map(|n| n.to_ascii_lowercase().ends_with(".exe"))
                    .unwrap_or(false)
            })
        })
        .ok_or_else(|| "Kein offizieller Windows-Installer für Tesseract gefunden.".to_string())?;

    let name = chosen["name"]
        .as_str()
        .ok_or_else(|| "Ungültiger Asset-Name.".to_string())?
        .to_string();
    let url = chosen["browser_download_url"]
        .as_str()
        .ok_or_else(|| "Ungültige Asset-URL.".to_string())?
        .to_string();
    validate_tesseract_download_url(&url)?;
    Ok((name, url))
}

fn emit_progress(app: &tauri::AppHandle, stage: &str, message: &str, percent: Option<u8>) {
    let _ = app.emit(
        "ocr-setup-progress",
        OcrSetupProgress {
            stage: stage.to_string(),
            message: message.to_string(),
            percent,
        },
    );
}

fn http_client(timeout_secs: u64) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(format!("Gideons-LokDok/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("HTTP-Client konnte nicht erstellt werden: {e}"))
}

fn download_file_with_progress(
    client: &reqwest::blocking::Client,
    url: &str,
    dest: &Path,
    expect_pe: bool,
    min_bytes: u64,
    on_progress: impl Fn(u64, Option<u64>),
) -> Result<(), String> {
    let mut response = client
        .get(url)
        .send()
        .map_err(|e| format!("Download fehlgeschlagen (offline oder Netzwerkfehler): {e}"))?;
    if !response.status().is_success() {
        return Err(format!("Download fehlgeschlagen (HTTP {}).", response.status()));
    }
    let total = response.content_length();
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let part = dest.with_extension("part");
    let mut file = File::create(&part).map_err(|e| e.to_string())?;
    let mut buf = [0u8; 16 * 1024];
    let mut downloaded: u64 = 0;
    let mut last_reported: u64 = 0;
    let mut head = [0u8; 8];
    let mut head_len = 0usize;

    loop {
        let n = response.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if head_len < head.len() {
            let take = (head.len() - head_len).min(n);
            head[head_len..head_len + take].copy_from_slice(&buf[..take]);
            head_len += take;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        downloaded += n as u64;
        if downloaded - last_reported >= 65_536 || total.map(|t| downloaded >= t).unwrap_or(false) {
            last_reported = downloaded;
            on_progress(downloaded, total);
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);

    if downloaded < min_bytes {
        let _ = fs::remove_file(&part);
        return Err("Heruntergeladene Datei ist unvollständig.".to_string());
    }
    if expect_pe && (head_len < 2 || &head[..2] != b"MZ") {
        let _ = fs::remove_file(&part);
        return Err("Heruntergeladene Datei ist kein gültiger Windows-Installer.".to_string());
    }
    if !expect_pe && head_len >= 1 && head[0] == b'<' {
        let _ = fs::remove_file(&part);
        return Err("Ungültige Sprachdatei erhalten.".to_string());
    }

    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&part, dest).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(target_os = "windows")]
fn install_windows_tesseract_binary(
    app: &tauri::AppHandle,
    install_dir: &Path,
) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    emit_progress(
        app,
        "downloading_tesseract",
        "Suche aktuelles offizielles Tesseract-OCR-Paket…",
        Some(5),
    );
    let client = http_client(300)?;
    let response = client
        .get(TESSERACT_LATEST_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|e| {
            format!("Keine Verbindung zu GitHub für den Tesseract-Download möglich: {e}")
        })?;
    if !response.status().is_success() {
        return Err(format!(
            "Tesseract-Release konnte nicht abgefragt werden (HTTP {}).",
            response.status()
        ));
    }
    let release_json: serde_json::Value = response.json().map_err(|e| e.to_string())?;
    let (asset_name, download_url) = parse_tesseract_windows_asset(&release_json)?;

    let temp_dir = std::env::temp_dir().join("lokdok-ocr");
    fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;
    let setup_path = temp_dir.join(&asset_name);

    crate::logging::append(
        app,
        "INFO",
        &format!("Tesseract-Download gestartet: {asset_name}"),
    );

    download_file_with_progress(
        &client,
        &download_url,
        &setup_path,
        true,
        1_000_000,
        |dl, total| {
            let pct = total
                .filter(|t| *t > 0)
                .map(|t| (8 + ((dl.saturating_mul(52)) / t).min(52)) as u8)
                .unwrap_or(30);
            emit_progress(
                app,
                "downloading_tesseract",
                "Lade Tesseract OCR für Windows herunter…",
                Some(pct),
            );
        },
    )?;

    emit_progress(
        app,
        "installing_tesseract",
        "Installiere Tesseract OCR lokal in LokDok (ohne Admin-Rechte)…",
        Some(64),
    );
    fs::create_dir_all(install_dir).map_err(|e| e.to_string())?;

    // NSIS requires /D= as the final unquoted argument; RunAsInvoker prevents UAC prompts for per-user install.
    let mut cmd = Command::new(&setup_path);
    cmd.env("__COMPAT_LAYER", "RunAsInvoker")
        .arg("/S")
        .arg("/CurrentUser")
        .raw_arg(format!("/D={}", install_dir.display()));
    configure_command(&mut cmd);

    let status = cmd
        .status()
        .map_err(|e| format!("Tesseract-Installer konnte nicht ausgeführt werden: {e}"))?;
    let _ = fs::remove_file(&setup_path);

    if !status.success() {
        return Err(format!(
            "Tesseract-Installation wurde mit Status {} beendet.",
            status
        ));
    }
    Ok(())
}

pub fn setup_tesseract(app: &tauri::AppHandle) -> Result<OcrStatus, String> {
    let initial = get_status(Some(app));
    if initial.available {
        emit_progress(app, "done", "Tesseract OCR (deu + eng) ist bereits bereit.", Some(100));
        return Ok(initial);
    }

    let root = managed_root(Some(app))
        .ok_or_else(|| "App-Datenverzeichnis konnte nicht ermittelt werden.".to_string())?;
    let tessdata_dir = root.join("tessdata");
    fs::create_dir_all(&tessdata_dir).map_err(|e| e.to_string())?;

    if !initial.binary_found {
        #[cfg(target_os = "windows")]
        {
            install_windows_tesseract_binary(app, &root)?;
        }
        #[cfg(not(target_os = "windows"))]
        {
            return Err(
                "Automatische Tesseract-Installation ist für Windows integriert. Bitte installiere unter Linux/macOS tesseract-ocr (inkl. deu+eng) über deinen Paketmanager."
                    .to_string(),
            );
        }
    }

    // Download German and English fast LSTM language models directly into LokDok's tessdata folder
    let client = http_client(180)?;
    let total_langs = REQUIRED_LANGS.len();
    for (idx, lang) in REQUIRED_LANGS.iter().enumerate() {
        if has_traineddata(&tessdata_dir, lang) {
            continue;
        }
        let label = if *lang == "deu" { "Deutsch (deu)" } else { "Englisch (eng)" };
        let base_pct = 70 + (idx as u8 * 13);
        emit_progress(
            app,
            "downloading_languages",
            &format!("Lade Sprachpaket {label} herunter…"),
            Some(base_pct),
        );
        let url = format!("{TESSDATA_FAST_BASE}/{lang}.traineddata");
        let target = tessdata_dir.join(format!("{lang}.traineddata"));
        download_file_with_progress(&client, &url, &target, false, 100_000, |dl, total| {
            let step = total
                .filter(|t| *t > 0)
                .map(|t| ((dl.saturating_mul(12)) / t).min(12) as u8)
                .unwrap_or(6);
            emit_progress(
                app,
                "downloading_languages",
                &format!("Lade Sprachpaket {label} herunter ({}/{})…", idx + 1, total_langs),
                Some((base_pct + step).min(95)),
            );
        })?;
    }

    emit_progress(app, "verifying", "Überprüfe OCR-Installation…", Some(97));
    let final_status = get_status(Some(app));
    if !final_status.available {
        let msg = if !final_status.binary_found {
            "Tesseract wurde heruntergeladen, die ausführbare Datei konnte jedoch nicht gefunden werden."
                .to_string()
        } else {
            format!(
                "Sprachpakete fehlen noch: {}",
                final_status.missing_languages.join(", ")
            )
        };
        emit_progress(app, "error", &msg, None);
        return Err(msg);
    }

    crate::logging::append(
        app,
        "INFO",
        &format!(
            "Tesseract OCR eingerichtet: {} ({})",
            final_status.version, final_status.source
        ),
    );
    emit_progress(
        app,
        "done",
        "Tesseract OCR (Deutsch & Englisch) ist einsatzbereit.",
        Some(100),
    );
    Ok(final_status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn kind_classification() {
        assert_eq!(kind_of(Path::new("scan.png")), "bild");
        assert_eq!(kind_of(Path::new("foto.JPG")), "bild");
        assert_eq!(kind_of(Path::new("notiz.txt")), "text");
        assert_eq!(kind_of(Path::new("readme.MD")), "text");
        assert_eq!(kind_of(Path::new("vertrag.pdf")), "pdf");
        assert_eq!(kind_of(Path::new("daten.csv")), "sonstiges");
    }

    #[test]
    fn text_file_extraction() {
        let dir = std::env::temp_dir().join(format!("lokdok-ocr-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("notiz.txt");
        fs::write(&file, "Hallo Welt").unwrap();
        let (text, status) = extract_text(&file, "text");
        assert_eq!(text, "Hallo Welt");
        assert_eq!(status, "erledigt");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_official_tesseract_release_asset() {
        let payload = json!({
            "tag_name": "5.5.6",
            "assets": [
                {
                    "name": "tesseract-ocr-w64-setup-5.5.6.20261219.exe",
                    "browser_download_url": "https://github.com/tesseract-ocr/tesseract/releases/download/5.5.6/tesseract-ocr-w64-setup-5.5.6.20261219.exe"
                },
                {
                    "name": "tesseract-ocr-w64-setup-5.5.6.20261219.spdx.json",
                    "browser_download_url": "https://github.com/tesseract-ocr/tesseract/releases/download/5.5.6/tesseract-ocr-w64-setup-5.5.6.20261219.spdx.json"
                }
            ]
        });
        let (name, url) = parse_tesseract_windows_asset(&payload).unwrap();
        assert_eq!(name, "tesseract-ocr-w64-setup-5.5.6.20261219.exe");
        assert!(url.starts_with(ALLOWED_TESSERACT_DOWNLOAD_PREFIX));
    }

    #[test]
    fn parses_list_langs_and_detects_missing() {
        let raw = "List of available languages in \"C:\\tessdata\" (2):\r\neng\r\nosd\r\n";
        let langs = parse_list_langs(raw);
        assert_eq!(langs, vec!["eng", "osd"]);
        assert_eq!(find_missing_languages(&langs), vec!["deu"]);

        let both = vec!["deu".to_string(), "eng".to_string()];
        assert!(find_missing_languages(&both).is_empty());
    }

    #[test]
    fn rejects_untrusted_tesseract_download_url() {
        assert!(validate_tesseract_download_url("https://evil.example.com/tesseract.exe").is_err());
        assert!(validate_tesseract_download_url(
            "https://github.com/tesseract-ocr/tesseract/releases/download/5.5.6/tesseract-ocr-w64-setup-5.5.6.20261219.exe"
        )
        .is_ok());
    }

    #[test]
    fn classifies_empty_and_non_empty_ocr_output() {
        let (empty_text, empty_status) = classify_ocr_output(b"   \r\n\x0c\t  ");
        assert!(empty_text.is_empty());
        assert_eq!(empty_status, "kein_text");

        let (text, status) = classify_ocr_output("  Rechnung Nr. 42\nSumme: 99 €\x0c\n".as_bytes());
        assert_eq!(text, "Rechnung Nr. 42\nSumme: 99 €");
        assert_eq!(status, "erledigt");
    }

    #[test]
    fn extracts_embedded_text_from_pdf() {
        let dir = std::env::temp_dir().join(format!("lokdok-ocr-pdf-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let pdf_path = dir.join("rechnung.pdf");
        let bytes = crate::pdf::export_text_pdfa(
            "Rechnung",
            "Stadtwerke Musterstadt GmbH\nRechnung Nr. RE-2026-0042\nBetrag: 984,20 EUR",
        )
        .unwrap();
        fs::write(&pdf_path, bytes).unwrap();

        let runtime = OcrRuntime {
            binary: None,
            source: "missing".to_string(),
            tessdata_dir: None,
            version: String::new(),
        };
        let (text, status) = extract_text_with_runtime(&pdf_path, "pdf", &runtime);
        assert_eq!(status, "erledigt", "Extracted text was: {text:?}");
        assert!(
            text.contains("Stadtwerke") || text.contains("RE-2026-0042") || text.contains("984"),
            "Unexpected extracted PDF text: {text:?}"
        );

        // PDF with no embedded text (empty page) -> kein_text
        let empty_pdf_path = dir.join("scan_leer.pdf");
        let empty_bytes = crate::pdf::export_text_pdfa("Leer", "").unwrap();
        fs::write(&empty_pdf_path, empty_bytes).unwrap();
        let (empty_text, empty_status) = extract_text_with_runtime(&empty_pdf_path, "pdf", &runtime);
        assert!(empty_text.is_empty());
        assert_eq!(empty_status, "kein_text");

        // Corrupted PDF -> fehler: PDF-Textextraktion fehlgeschlagen (...)
        let bad_pdf_path = dir.join("kaputt.pdf");
        fs::write(&bad_pdf_path, b"NOT A REAL PDF FILE").unwrap();
        let (bad_text, bad_status) = extract_text_with_runtime(&bad_pdf_path, "pdf", &runtime);
        assert!(bad_text.is_empty());
        assert!(
            bad_status.starts_with("fehler: PDF-Textextraktion fehlgeschlagen"),
            "Unexpected status: {bad_status}"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn inspects_magic_headers_for_common_unsupported_formats() {
        let dir = std::env::temp_dir().join(format!("lokdok-magic-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let docx = dir.join("brief.docx");
        fs::write(&docx, b"PK\x03\x04\x14\x00\x06\x00dummy").unwrap();
        let (hex, mime) = inspect_magic_header(&docx);
        assert!(hex.starts_with("50 4B 03 04"));
        assert!(mime.contains("DOCX") || mime.contains("wordprocessingml"));

        let heic = dir.join("iphone.heic");
        fs::write(&heic, b"\x00\x00\x00\x18ftypheic\x00\x00\x00\x00").unwrap();
        let (hex, mime) = inspect_magic_header(&heic);
        assert!(hex.contains("66 74 79 70"));
        assert!(mime.contains("image/heic"));

        let webp = dir.join("bild.webp");
        fs::write(&webp, b"RIFF\x24\x00\x00\x00WEBPVP8 ").unwrap();
        let (hex, mime) = inspect_magic_header(&webp);
        assert!(hex.starts_with("52 49 46 46"));
        assert!(mime.contains("image/webp"));

        let msg = dir.join("mail.msg");
        fs::write(&msg, b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1\x00\x00").unwrap();
        let (hex, mime) = inspect_magic_header(&msg);
        assert!(hex.starts_with("D0 CF 11 E0"));
        assert!(mime.contains("ms-outlook") || mime.contains("OLE2"));

        let eml = dir.join("nachricht.eml");
        fs::write(&eml, b"From: kunde@example.de\r\nSubject: Angebot\r\n").unwrap();
        let (_hex, mime) = inspect_magic_header(&eml);
        assert!(mime.contains("message/rfc822"));

        let bin = dir.join("spezial.xyz");
        fs::write(&bin, [0x99, 0xAA, 0xBB, 0xCC, 0x00, 0xFF]).unwrap();
        let (hex, mime) = inspect_magic_header(&bin);
        assert_eq!(hex, "99 AA BB CC 00 FF");
        assert!(mime.contains("application/octet-stream"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn builds_pnm_and_ccitt_tiff_and_unfilters_png_predictor() {
        // 2x1 RGB P6
        let (ext, ppm) = build_pnm_image(2, 1, 3, false, 8, &[255, 0, 0, 0, 255, 0]).unwrap();
        assert_eq!(ext, "ppm");
        assert!(ppm.starts_with(b"P6\n2 1\n255\n"));
        assert_eq!(&ppm[ppm.len() - 6..], &[255, 0, 0, 0, 255, 0]);

        // 2x1 Gray P5
        let (ext, pgm) = build_pnm_image(2, 1, 1, false, 8, &[10, 200]).unwrap();
        assert_eq!(ext, "pgm");
        assert!(pgm.starts_with(b"P5\n2 1\n255\n"));

        // 8x1 1-bit PBM P4 (PDF 0=black -> inverted to PBM 1=black)
        let (ext, pbm) = build_pnm_image(8, 1, 1, false, 1, &[0b0000_1111]).unwrap();
        assert_eq!(ext, "pbm");
        assert!(pbm.starts_with(b"P4\n8 1\n"));
        assert_eq!(*pbm.last().unwrap(), 0b1111_0000);

        // 1x1 CMYK (pure black K=255 -> RGB 0,0,0)
        let (ext, cmyk_ppm) = build_pnm_image(1, 1, 4, true, 8, &[0, 0, 0, 255]).unwrap();
        assert_eq!(ext, "ppm");
        assert_eq!(&cmyk_ppm[cmyk_ppm.len() - 3..], &[0, 0, 0]);

        // CCITT Group 4 TIFF wrapper (K = -1 -> compression 4)
        let tiff = build_ccitt_tiff(100, 50, -1, false, &[0xDE, 0xAD, 0xBE, 0xEF]);
        assert_eq!(&tiff[..4], b"II\x2A\x00");
        assert_eq!(&tiff[tiff.len() - 4..], &[0xDE, 0xAD, 0xBE, 0xEF]);

        // PNG Sub filter (filter byte 1) on 3x1 grayscale: [1, 10, 5, 2] -> [10, 15, 17]
        let unfiltered = unfilter_png_predictor(&[1, 10, 5, 2], 3, 1, 1, 8).unwrap();
        assert_eq!(unfiltered, vec![10, 15, 17]);
    }

    #[test]
    fn extracts_embedded_scan_images_from_scanned_pdf() {
        use lopdf::{dictionary, Document, Object, Stream};

        let dir = std::env::temp_dir().join(format!("lokdok-ocr-scan-pdf-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let mut doc = Document::with_version("1.4");
        let pages_id = doc.new_object_id();

        // Embedded DCTDecode (JPEG) XObject 40x40
        let fake_jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0xFF, 0xD9];
        let jpeg_stream = Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => 40,
                "Height" => 40,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
                "Filter" => "DCTDecode",
            },
            fake_jpeg.clone(),
        );
        let jpeg_id = doc.add_object(jpeg_stream);

        // Embedded raw uncompressed 32x32 RGB XObject
        let raw_rgb = vec![128u8; 32 * 32 * 3];
        let raw_stream = Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => 32,
                "Height" => 32,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
            },
            raw_rgb,
        );
        let raw_id = doc.add_object(raw_stream);

        let resources_id = doc.add_object(dictionary! {
            "XObject" => dictionary! {
                "Im0" => jpeg_id,
                "Im1" => raw_id,
            }
        });
        let content_id = doc.add_object(Stream::new(dictionary! {}, b"q 100 0 0 100 0 0 cm /Im0 Do Q".to_vec()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            "Resources" => resources_id,
            "Contents" => content_id,
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);

        let pdf_path = dir.join("gescannt.pdf");
        doc.save(&pdf_path).unwrap();

        // Direct image extraction check
        let out_dir = dir.join("extracted");
        fs::create_dir_all(&out_dir).unwrap();
        let reloaded = Document::load(&pdf_path).unwrap();
        let first_page_id = *reloaded.get_pages().values().next().unwrap();
        let (files, found_img) = extract_pdf_page_images(&reloaded, first_page_id, 1, &out_dir);
        assert!(found_img);
        assert_eq!(files.len(), 2);
        assert!(files.iter().any(|p| p.extension().and_then(|e| e.to_str()) == Some("jpg")));
        assert!(files.iter().any(|p| p.extension().and_then(|e| e.to_str()) == Some("ppm")));

        // Without Tesseract installed, scanned PDF reports actionable Tesseract error instead of silent kein_text
        let no_tess = OcrRuntime {
            binary: None,
            source: "missing".to_string(),
            tessdata_dir: None,
            version: String::new(),
        };
        let (text, status) = extract_text_with_runtime(&pdf_path, "pdf", &no_tess);
        assert!(text.is_empty());
        assert!(
            status.starts_with("fehler: Tesseract OCR nicht installiert"),
            "Unexpected status for scanned PDF without Tesseract: {status}"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
