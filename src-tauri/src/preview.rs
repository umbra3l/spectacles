use std::fmt;
use std::fs;
use std::io::{Read, Seek};
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::peniko::ImageAlphaType;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, RgbImage, RgbaImage};
use percent_encoding::percent_decode_str;
use roxmltree::Document;
use zip::ZipArchive;

use crate::library::BookFormat;

const THUMB_WIDTH: f32 = 520.0;
const THUMB_HEIGHT: f32 = 780.0;
const JPEG_QUALITY: u8 = 80;

#[derive(Debug)]
pub enum PreviewError {
    Io(std::io::Error),
    Message(String),
}

impl fmt::Display for PreviewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PreviewError::Io(error) => write!(f, "preview I/O error: {error}"),
            PreviewError::Message(message) => write!(f, "preview error: {message}"),
        }
    }
}

impl std::error::Error for PreviewError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            PreviewError::Io(error) => Some(error),
            PreviewError::Message(_) => None,
        }
    }
}

impl From<std::io::Error> for PreviewError {
    fn from(error: std::io::Error) -> Self {
        PreviewError::Io(error)
    }
}

fn msg(error: impl fmt::Display) -> PreviewError {
    PreviewError::Message(error.to_string())
}

pub fn is_valid_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Delete any cached preview files for `hash` (when a book leaves the library).
pub fn clear_preview(cache_dir: &Path, hash: &str) {
    if !is_valid_hash(hash) {
        return;
    }
    for name in [format!("{hash}.jpg"), format!("{hash}.none")] {
        let _ = std::fs::remove_file(cache_dir.join(name));
    }
}

pub fn to_data_url(jpeg: &[u8]) -> String {
    format!("data:image/jpeg;base64,{}", BASE64.encode(jpeg))
}

/// Return a JPEG preview for `source`, generating and caching it on first use.
///
/// `Ok(None)` means the book has no usable cover (e.g. an EPUB without one);
/// a `.none` marker is cached so the file is not parsed again.
pub fn ensure_preview(
    hash: &str,
    source: &Path,
    format: BookFormat,
    cache_dir: &Path,
) -> Result<Option<Vec<u8>>, PreviewError> {
    if !matches!(format, BookFormat::Pdf | BookFormat::Epub) {
        return Ok(None);
    }
    if !is_valid_hash(hash) {
        return Err(PreviewError::Message("invalid book hash".into()));
    }

    let cache_path = cache_dir.join(format!("{hash}.jpg"));
    if let Ok(bytes) = fs::read(&cache_path) {
        return Ok(Some(bytes));
    }
    let marker = cache_dir.join(format!("{hash}.none"));
    if marker.exists() {
        return Ok(None);
    }

    let generated = match format {
        BookFormat::Pdf => render_pdf_preview(source)?,
        BookFormat::Epub => extract_epub_preview(source)?,
        _ => None,
    };

    fs::create_dir_all(cache_dir)?;
    match &generated {
        Some(bytes) => fs::write(&cache_path, bytes)?,
        None => fs::write(&marker, b"")?,
    }
    Ok(generated)
}

fn render_pdf_preview(source: &Path) -> Result<Option<Vec<u8>>, PreviewError> {
    let data = fs::read(source)?;
    let pdf = Pdf::new(data).map_err(msg)?;
    let Some(page) = pdf.pages().first() else {
        return Ok(None);
    };
    let (width, height) = page.render_dimensions();
    if !(width.is_finite() && height.is_finite()) || width <= 0.0 || height <= 0.0 {
        return Ok(None);
    }
    let scale = (THUMB_WIDTH / width)
        .min(THUMB_HEIGHT / height)
        .clamp(0.05, 3.0);

    let cache = RenderCache::new();
    let interpreter_settings = InterpreterSettings::default();
    let render_settings = RenderSettings::default();
    let pixmap_settings = PixmapSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: WHITE,
    };
    let pixmap = render(
        page,
        &cache,
        &interpreter_settings,
        &render_settings,
        &pixmap_settings,
    );

    let (pixel_width, pixel_height) = (pixmap.width(), pixmap.height());
    if pixel_width == 0 || pixel_height == 0 {
        return Ok(None);
    }
    let rgba = pixmap.take_rgba8(ImageAlphaType::Alpha);
    let Some(rgba_image) = RgbaImage::from_raw(pixel_width as u32, pixel_height as u32, rgba)
    else {
        return Ok(None);
    };
    Ok(Some(encode_jpeg(&flatten_to_rgb(&rgba_image))?))
}

fn extract_epub_preview(source: &Path) -> Result<Option<Vec<u8>>, PreviewError> {
    let file = fs::File::open(source)?;
    let mut archive = ZipArchive::new(file).map_err(msg)?;
    let Some(bytes) = find_epub_cover(&mut archive)? else {
        return Ok(None);
    };
    let Ok(image) = image::load_from_memory(&bytes) else {
        return Ok(None);
    };
    let thumbnail = image.thumbnail(THUMB_WIDTH as u32, THUMB_HEIGHT as u32);
    let rgba = thumbnail.to_rgba8();
    Ok(Some(encode_jpeg(&flatten_to_rgb(&rgba))?))
}

struct ManifestItem {
    id: String,
    href: String,
    properties: String,
    media_type: String,
}

fn find_epub_cover<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
) -> Result<Option<Vec<u8>>, PreviewError> {
    let Some(container_bytes) = read_zip_entry(archive, "META-INF/container.xml") else {
        return Ok(None);
    };
    let Ok(container_text) = std::str::from_utf8(&container_bytes) else {
        return Ok(None);
    };
    let Ok(container) = Document::parse(container_text) else {
        return Ok(None);
    };
    let Some(opf_path) = container
        .descendants()
        .find(|node| node.has_tag_name("rootfile"))
        .and_then(|node| node.attribute("full-path"))
    else {
        return Ok(None);
    };
    let opf_path = opf_path.trim_start_matches('/').to_string();
    let Some(opf_bytes) = read_zip_entry(archive, &opf_path) else {
        return Ok(None);
    };
    let Ok(opf_text) = std::str::from_utf8(&opf_bytes) else {
        return Ok(None);
    };
    let Ok(opf) = Document::parse(opf_text) else {
        return Ok(None);
    };

    let opf_dir = zip_dir(&opf_path);
    let items: Vec<ManifestItem> = opf
        .descendants()
        .filter(|node| node.has_tag_name("item"))
        .filter_map(|node| {
            Some(ManifestItem {
                id: node.attribute("id")?.to_string(),
                href: node.attribute("href")?.to_string(),
                properties: node.attribute("properties").unwrap_or_default().to_string(),
                media_type: node.attribute("media-type").unwrap_or_default().to_string(),
            })
        })
        .collect();

    let mut candidates: Vec<String> = Vec::new();

    // EPUB 3: manifest item with properties="cover-image".
    for item in &items {
        if item
            .properties
            .split_whitespace()
            .any(|value| value == "cover-image")
        {
            candidates.push(resolve_zip_path(&opf_dir, &item.href));
        }
    }

    // EPUB 2: <meta name="cover" content="item-id">.
    if let Some(cover_id) = opf
        .descendants()
        .find(|node| node.has_tag_name("meta") && node.attribute("name") == Some("cover"))
        .and_then(|node| node.attribute("content"))
        && let Some(item) = items.iter().find(|item| item.id == cover_id)
    {
        candidates.push(resolve_zip_path(&opf_dir, &item.href));
    }

    // Guide cover page (xhtml) → first image inside it.
    if let Some(href) = opf
        .descendants()
        .find(|node| node.has_tag_name("reference") && node.attribute("type") == Some("cover"))
        .and_then(|node| node.attribute("href"))
    {
        let page_path = resolve_zip_path(&opf_dir, href);
        if let Some(image_path) = find_image_in_xhtml(archive, &page_path) {
            candidates.push(image_path);
        }
    }

    // First spine document → first image inside it (cover pages often live there).
    if let Some(idref) = opf
        .descendants()
        .find(|node| node.has_tag_name("itemref"))
        .and_then(|node| node.attribute("idref"))
        && let Some(item) = items.iter().find(|item| item.id == idref)
    {
        let page_path = resolve_zip_path(&opf_dir, &item.href);
        if let Some(image_path) = find_image_in_xhtml(archive, &page_path) {
            candidates.push(image_path);
        }
    }

    // Last resort: an image whose id or filename says "cover".
    for item in &items {
        if item.media_type.starts_with("image/")
            && (item.id.to_lowercase().contains("cover")
                || item.href.to_lowercase().contains("cover"))
        {
            candidates.push(resolve_zip_path(&opf_dir, &item.href));
        }
    }

    for candidate in candidates {
        if let Some(bytes) = read_zip_entry(archive, &candidate) {
            return Ok(Some(bytes));
        }
    }
    Ok(None)
}

fn find_image_in_xhtml<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    page_path: &str,
) -> Option<String> {
    let bytes = read_zip_entry(archive, page_path)?;
    let text = std::str::from_utf8(&bytes).ok()?;
    let document = Document::parse(text).ok()?;
    let base = zip_dir(page_path);
    for node in document.descendants() {
        let source = if node.has_tag_name("img") {
            node.attribute("src")
        } else if node.has_tag_name("image") {
            node.attributes()
                .find(|attribute| attribute.name() == "href")
                .map(|attribute| attribute.value())
        } else {
            None
        };
        if let Some(source) = source {
            return Some(resolve_zip_path(&base, source));
        }
    }
    None
}

fn read_zip_entry<R: Read + Seek>(archive: &mut ZipArchive<R>, name: &str) -> Option<Vec<u8>> {
    let mut entry = archive.by_name(name).ok()?;
    let mut buffer = Vec::new();
    entry.read_to_end(&mut buffer).ok()?;
    Some(buffer)
}

fn zip_dir(path: &str) -> String {
    match path.rfind('/') {
        Some(index) => path[..index].to_string(),
        None => String::new(),
    }
}

/// Resolve an OPF/XHTML href against a zip directory, decoding escapes and `..`.
fn resolve_zip_path(base: &str, href: &str) -> String {
    let trimmed = href.split(['#', '?']).next().unwrap_or("");
    let decoded = percent_decode_str(trimmed).decode_utf8_lossy();
    let mut parts: Vec<String> = base
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .map(str::to_string)
        .collect();
    for segment in decoded.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other.to_string()),
        }
    }
    parts.join("/")
}

fn flatten_to_rgb(image: &RgbaImage) -> RgbImage {
    let mut output = RgbImage::new(image.width(), image.height());
    for (source, target) in image.pixels().zip(output.pixels_mut()) {
        let [red, green, blue, alpha] = source.0;
        if alpha == 255 {
            target.0 = [red, green, blue];
        } else if alpha == 0 {
            target.0 = [255, 255, 255];
        } else {
            let blend = |channel: u8| -> u8 {
                ((channel as u32 * alpha as u32 + 255 * (255 - alpha as u32) + 127) / 255) as u8
            };
            target.0 = [blend(red), blend(green), blend(blue)];
        }
    }
    output
}

fn encode_jpeg(image: &RgbImage) -> Result<Vec<u8>, PreviewError> {
    let mut buffer = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut buffer, JPEG_QUALITY);
    encoder
        .encode(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgb8,
        )
        .map_err(msg)?;
    Ok(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    fn hex_hash(seed: &str) -> String {
        let mut hash: String = seed.bytes().map(|byte| format!("{byte:02x}")).collect();
        hash.extend(std::iter::repeat_n('0', 64 - hash.len().min(64)));
        hash.truncate(64);
        hash
    }

    fn sample_pdf() -> Vec<u8> {
        let content = "0.0 0.1 0.65 rg 20 20 160 100 re f\n";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 4 0 R >>".to_string(),
            format!(
                "<< /Length {} >>\nstream\n{}endstream",
                content.len(),
                content
            ),
        ];
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", index + 1).as_bytes());
        }
        let xref_offset = pdf.len();
        pdf.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        pdf.extend_from_slice(b"0000000000 65535 f \n");
        for offset in &offsets {
            pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        pdf
    }

    fn add_zip_file(writer: &mut zip::ZipWriter<Cursor<Vec<u8>>>, name: &str, bytes: &[u8]) {
        writer
            .start_file(
                name,
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
        writer.write_all(bytes).unwrap();
    }

    fn sample_epub(with_cover: bool) -> Vec<u8> {
        let mut png = Vec::new();
        let cover = RgbaImage::from_pixel(12, 16, image::Rgba([200, 40, 40, 255]));
        image::DynamicImage::ImageRgba8(cover)
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();

        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        add_zip_file(&mut writer, "mimetype", b"application/epub+zip");
        add_zip_file(
            &mut writer,
            "META-INF/container.xml",
            br#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
        );
        let cover_item = if with_cover {
            r#"<item id="cover" href="images/cover.png" media-type="image/png" properties="cover-image"/>"#
        } else {
            ""
        };
        let opf = format!(
            r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata/><manifest>{cover_item}<item id="ch1" href="chapter1.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="ch1"/></spine></package>"#
        );
        add_zip_file(&mut writer, "OEBPS/content.opf", opf.as_bytes());
        add_zip_file(
            &mut writer,
            "OEBPS/chapter1.xhtml",
            br#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><body><p>Chapter one.</p></body></html>"#,
        );
        if with_cover {
            add_zip_file(&mut writer, "OEBPS/images/cover.png", &png);
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn validates_hashes() {
        assert!(is_valid_hash(&"a".repeat(64)));
        assert!(is_valid_hash(&"0123456789abcdef".repeat(4)));
        assert!(!is_valid_hash("abc"));
        assert!(!is_valid_hash(&"z".repeat(64)));
        assert!(!is_valid_hash("../etc/passwd"));
    }

    #[test]
    fn data_url_is_self_describing() {
        let url = to_data_url(b"abc");
        assert!(url.starts_with("data:image/jpeg;base64,"));
    }

    #[test]
    fn resolves_zip_paths() {
        assert_eq!(
            resolve_zip_path("OEBPS", "images/../cover%20art.png#frag"),
            "OEBPS/cover art.png"
        );
        assert_eq!(
            resolve_zip_path("OEBPS/text", "../root.png"),
            "OEBPS/root.png"
        );
        assert_eq!(resolve_zip_path("", "cover.jpg"), "cover.jpg");
    }

    #[test]
    fn renders_first_pdf_page_to_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let pdf_path = dir.path().join("sample.pdf");
        fs::write(&pdf_path, sample_pdf()).unwrap();
        let cache_dir = dir.path().join("previews");
        let hash = hex_hash("pdf");

        let bytes = ensure_preview(&hash, &pdf_path, BookFormat::Pdf, &cache_dir)
            .unwrap()
            .expect("pdf preview");

        assert_eq!(&bytes[..2], &[0xff, 0xd8], "should be a jpeg");
        let decoded = image::load_from_memory(&bytes).unwrap().to_rgb8();
        assert!(decoded.width() > 100 && decoded.height() > 100);
        let center = decoded.get_pixel(decoded.width() / 2, decoded.height() / 2);
        assert!(
            center[2] > center[0] + 40,
            "center pixel should be the blue rectangle: {center:?}"
        );
        assert!(cache_dir.join(format!("{hash}.jpg")).exists());

        let cached = ensure_preview(&hash, &pdf_path, BookFormat::Pdf, &cache_dir)
            .unwrap()
            .unwrap();
        assert_eq!(cached, bytes, "second call should read the cache");
    }

    #[test]
    fn extracts_epub_cover_image() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("sample.epub");
        fs::write(&epub_path, sample_epub(true)).unwrap();
        let cache_dir = dir.path().join("previews");
        let hash = hex_hash("epub");

        let bytes = ensure_preview(&hash, &epub_path, BookFormat::Epub, &cache_dir)
            .unwrap()
            .expect("epub preview");

        assert_eq!(&bytes[..2], &[0xff, 0xd8]);
        let decoded = image::load_from_memory(&bytes).unwrap().to_rgb8();
        let pixel = decoded.get_pixel(decoded.width() / 2, decoded.height() / 2);
        assert!(
            pixel[0] > 150 && pixel[2] < 120,
            "cover should be red: {pixel:?}"
        );
        assert!(cache_dir.join(format!("{hash}.jpg")).exists());
    }

    #[test]
    fn epub_without_cover_is_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("plain.epub");
        fs::write(&epub_path, sample_epub(false)).unwrap();
        let cache_dir = dir.path().join("previews");
        let hash = hex_hash("plain");

        let first = ensure_preview(&hash, &epub_path, BookFormat::Epub, &cache_dir).unwrap();
        assert!(first.is_none());
        assert!(cache_dir.join(format!("{hash}.none")).exists());
        let second = ensure_preview(&hash, &epub_path, BookFormat::Epub, &cache_dir).unwrap();
        assert!(second.is_none());
    }

    #[test]
    fn markdown_and_text_have_no_preview() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("note.md");
        fs::write(&source, b"# hi").unwrap();

        assert!(
            ensure_preview(&hex_hash("md"), &source, BookFormat::Markdown, dir.path())
                .unwrap()
                .is_none()
        );
        assert!(
            ensure_preview(&hex_hash("txt"), &source, BookFormat::Txt, dir.path())
                .unwrap()
                .is_none()
        );
    }
}
