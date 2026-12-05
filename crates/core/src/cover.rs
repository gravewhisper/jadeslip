use crate::book::Reader;
use crate::chapter::decode_source;
use crate::markup::{Event, attr_value, decode_text, local_name, scan};
use crate::package::resolve_href;
use crate::zip::{EntryName, ReadAt};
use crate::{Error, Limits};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{DynamicImage, ImageFormat, ImageReader, RgbImage};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Cursor, Read};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

pub(crate) const MAX_COVER_BYTES: u64 = 16 << 20;
const MAX_COVER_PAGE_BYTES: u64 = 64 << 10;
const MAX_SIDE: u32 = 6000;
const MAX_ALLOC: u64 = 128 << 20;
const BOX_WIDTH: u32 = 400;
const BOX_HEIGHT: u32 = 600;
const QUALITY: u8 = 85;
const CONVERTED_QUALITY: u8 = 92;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CoverFormat {
    Jpeg,
    Png,
}

impl CoverFormat {
    pub(crate) fn of(media_type: &str) -> Option<CoverFormat> {
        match media_type.trim().to_ascii_lowercase().as_str() {
            "image/jpeg" | "image/jpg" => Some(CoverFormat::Jpeg),
            "image/png" => Some(CoverFormat::Png),
            _ => None,
        }
    }

    fn sniff(bytes: &[u8]) -> Option<CoverFormat> {
        match image::guess_format(bytes) {
            Ok(ImageFormat::Jpeg) => Some(CoverFormat::Jpeg),
            Ok(ImageFormat::Png) => Some(CoverFormat::Png),
            _ => None,
        }
    }

    fn image_format(self) -> ImageFormat {
        match self {
            CoverFormat::Jpeg => ImageFormat::Jpeg,
            CoverFormat::Png => ImageFormat::Png,
        }
    }

    pub(crate) fn media_type(self) -> &'static str {
        match self {
            CoverFormat::Jpeg => "image/jpeg",
            CoverFormat::Png => "image/png",
        }
    }

    pub(crate) fn extension(self) -> &'static str {
        match self {
            CoverFormat::Jpeg => "jpg",
            CoverFormat::Png => "png",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CoverRef {
    pub entry: EntryName,
    pub format: CoverFormat,
}

pub(crate) fn has_property(properties: &str, wanted: &str) -> bool {
    properties
        .split_ascii_whitespace()
        .any(|property| property == wanted)
}

fn named_cover(id: &str, href: &str) -> bool {
    let file = href.rsplit('/').next().unwrap_or(href);
    [id, file]
        .iter()
        .any(|name| name.to_ascii_lowercase().contains("cover"))
}

pub(crate) fn page_pictures(
    source: &str,
    name: &EntryName,
    limits: &Limits,
) -> Option<Vec<EntryName>> {
    let scanned = scan(source, limits).ok()?;
    let mut in_body = false;
    let mut pictures = Vec::new();
    for event in &scanned.events {
        match event {
            Event::Open {
                name: tag, attrs, ..
            } => {
                let local = local_name(tag).to_ascii_lowercase();
                if local == "body" {
                    in_body = true;
                }
                if !in_body {
                    continue;
                }
                let target = match local.as_str() {
                    "img" => attr_value(attrs, "src"),
                    "image" => attr_value(attrs, "href"),
                    "video" | "audio" | "iframe" | "object" | "embed" | "canvas" | "math"
                    | "input" | "textarea" | "select" | "button" => return None,
                    _ => None,
                };
                if let Some(target) = target {
                    pictures.push(resolve_href(name, &target).ok()??);
                }
            }
            Event::Text { raw, .. } if in_body && !decode_text(raw).trim().is_empty() => {
                return None;
            }
            Event::CData { .. } if in_body => return None,
            _ => {}
        }
    }
    Some(pictures)
}

fn find_cover<R: ReadAt>(reader: &Reader<R>) -> Option<CoverRef> {
    let opf = reader.opf();
    let opf_name = reader.opf_name();
    let zip = reader.zip();
    let limits = &reader.limits();
    let hrefs: Vec<Option<EntryName>> = opf
        .manifest
        .iter()
        .map(|item| resolve_href(opf_name, &item.href).ok().flatten())
        .collect();
    let mut by_id = HashMap::with_capacity(opf.manifest.len());
    for (ix, item) in opf.manifest.iter().enumerate() {
        by_id.entry(item.id.as_str()).or_insert(ix);
    }
    let usable = |ix: usize| {
        let format = CoverFormat::of(&opf.manifest[ix].media_type)?;
        let entry = hrefs[ix]
            .as_ref()
            .filter(|name| zip.entry(name).is_some())?;
        Some(CoverRef {
            entry: entry.clone(),
            format,
        })
    };
    let by_file =
        |file: &EntryName| usable(hrefs.iter().position(|href| href.as_ref() == Some(file))?);
    let items = || opf.manifest.iter().enumerate();
    let epub2 = !opf.version.starts_with('3');
    let by_property = || {
        items()
            .filter(|(_, item)| has_property(&item.properties, "cover-image"))
            .find_map(|(ix, _)| usable(ix))
    };
    let by_meta = || {
        let id = opf.cover_id.as_deref()?;
        usable(*by_id.get(id)?)
    };
    let by_meta_path = || {
        let path = opf.cover_id.as_deref().filter(|_| epub2)?;
        by_file(&resolve_href(opf_name, path).ok()??)
    };
    let by_page = || {
        if !epub2 {
            return None;
        }
        let guide = opf
            .guide
            .iter()
            .filter(|reference| reference.cover)
            .filter_map(|reference| resolve_href(opf_name, &reference.href).ok()?);
        let first = opf
            .spine
            .first()
            .and_then(|row| hrefs[*by_id.get(row.idref.as_str())?].clone());
        let mut pages: Vec<EntryName> = guide.chain(first).collect();
        pages.dedup();
        pages.iter().find_map(|page| {
            let entry = zip
                .entry(page)
                .filter(|entry| entry.inflated <= MAX_COVER_PAGE_BYTES)?;
            let bytes = zip.read_entry(reader.source(), entry, limits).ok()?;
            let mut pictures = page_pictures(&decode_source(bytes).0, page, limits)?;
            pictures.dedup();
            match pictures.as_slice() {
                [only] => by_file(only),
                _ => None,
            }
        })
    };
    let by_name = || {
        if !epub2 {
            return None;
        }
        items()
            .filter(|(_, item)| {
                item.media_type
                    .trim()
                    .to_ascii_lowercase()
                    .starts_with("image/")
                    && named_cover(&item.id, &item.href)
            })
            .find_map(|(ix, _)| usable(ix))
    };
    by_property()
        .or_else(by_meta)
        .or_else(by_meta_path)
        .or_else(by_page)
        .or_else(by_name)
}

fn decode_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_ALLOC);
    limits
}

fn decode(bytes: &[u8], format: CoverFormat) -> Option<DynamicImage> {
    let open = || {
        let mut reader = ImageReader::with_format(Cursor::new(bytes), format.image_format());
        reader.limits(decode_limits());
        reader
    };
    let (width, height) = open().into_dimensions().ok()?;
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return None;
    }
    open().decode().ok()
}

fn thumbnail_of(picture: DynamicImage) -> Option<Vec<u8>> {
    let picture = if picture.width() > BOX_WIDTH || picture.height() > BOX_HEIGHT {
        picture.thumbnail(BOX_WIDTH, BOX_HEIGHT)
    } else {
        picture
    };
    jpeg_of(&picture.into_rgb8(), QUALITY)
}

fn shrink(bytes: &[u8]) -> Option<Vec<u8>> {
    thumbnail_of(decode(bytes, CoverFormat::sniff(bytes)?)?)
}

fn on_white(picture: &DynamicImage) -> RgbImage {
    if !picture.color().has_alpha() {
        return picture.to_rgb8();
    }
    let rgba = picture.to_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let blend =
            |c: u8| ((u16::from(c) * u16::from(a) + 255 * (255 - u16::from(a))) / 255) as u8;
        image::Rgb([blend(r), blend(g), blend(b)])
    })
}

fn jpeg_of(picture: &RgbImage, quality: u8) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, quality)
        .encode_image(picture)
        .ok()?;
    Some(out)
}

fn refused(why: &str) -> Error {
    Error::Book(why.to_owned())
}

pub struct ValidatedImage {
    bytes: Vec<u8>,
    format: CoverFormat,
    width: u32,
    height: u32,
    preview: Vec<u8>,
}

impl std::fmt::Debug for ValidatedImage {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("ValidatedImage")
            .field("bytes", &self.bytes.len())
            .field("format", &self.format)
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

impl ValidatedImage {
    pub fn read(path: &Path) -> Result<ValidatedImage, Error> {
        if !path.is_file() {
            return Err(refused("That is not a picture file. Pick a JPEG or PNG."));
        }
        let file = File::open(path)
            .map_err(|_| refused("That picture could not be opened. Pick another one."))?;
        let mut bytes = Vec::new();
        file.take(MAX_COVER_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| refused("That picture could not be read. Pick another one."))?;
        ValidatedImage::check(bytes)
    }

    pub fn check(bytes: Vec<u8>) -> Result<ValidatedImage, Error> {
        if bytes.len() as u64 > MAX_COVER_BYTES {
            return Err(refused(
                "That picture is larger than 16 MB. Pick a smaller JPEG or PNG.",
            ));
        }
        let format = CoverFormat::sniff(&bytes)
            .ok_or_else(|| refused("A cover must be a JPEG or PNG picture."))?;
        let open = ImageReader::with_format(Cursor::new(&bytes), format.image_format());
        let (width, height) = open
            .into_dimensions()
            .map_err(|_| refused("That picture is damaged and cannot be read."))?;
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return Err(refused(
                "That picture is wider or taller than 6000 pixels. Pick a smaller one.",
            ));
        }
        let preview = catch_unwind(AssertUnwindSafe(|| {
            decode(&bytes, format).map(thumbnail_of)
        }))
        .ok()
        .flatten()
        .flatten()
        .ok_or_else(|| refused("That picture is damaged or too large to read."))?;
        Ok(ValidatedImage {
            bytes,
            format,
            width,
            height,
            preview,
        })
    }

    pub fn format(&self) -> CoverFormat {
        self.format
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn preview(&self) -> &[u8] {
        &self.preview
    }

    pub(crate) fn encoded_as(&self, format: CoverFormat) -> Result<Vec<u8>, Error> {
        if format == self.format {
            return Ok(self.bytes.clone());
        }
        let converted = catch_unwind(AssertUnwindSafe(|| {
            let picture = decode(&self.bytes, self.format)?;
            match format {
                CoverFormat::Jpeg => jpeg_of(&on_white(&picture), CONVERTED_QUALITY),
                CoverFormat::Png => {
                    let mut out = Vec::new();
                    picture.write_with_encoder(PngEncoder::new(&mut out)).ok()?;
                    Some(out)
                }
            }
        }))
        .ok()
        .flatten()
        .ok_or_else(|| refused("That picture could not be converted for this book."))?;
        if converted.len() as u64 > MAX_COVER_BYTES {
            return Err(refused(
                "That picture comes out larger than 16 MB in this book's cover format. Pick a smaller picture.",
            ));
        }
        Ok(converted)
    }
}

impl<R: ReadAt> Reader<R> {
    pub fn cover(&self) -> Option<CoverRef> {
        find_cover(self)
    }

    pub fn cover_thumbnail(&self) -> Option<Vec<u8>> {
        let cover = self.cover()?;
        let entry = self.zip().entry(&cover.entry)?;
        let limits = Limits {
            max_entry_inflated: self.limits().max_entry_inflated.min(MAX_COVER_BYTES),
            ..self.limits()
        };
        let bytes = self.zip().read_entry(self.source(), entry, &limits).ok()?;
        catch_unwind(AssertUnwindSafe(|| shrink(&bytes))).ok()?
    }
}

#[cfg(test)]
mod tests;
