//! What is broadcast for the content of a clipboard.

use image::{DynamicImage, ImageFormat};

/// The content of a clipboard, as it was captured.
pub(crate) enum Content {
    /// Data of the given mime type.
    #[cfg_attr(
        not(any(
            all(unix, feature = "dbus"),
            all(target_os = "linux", feature = "wayland")
        )),
        allow(unused)
    )]
    Data { mimetype: String, data: Vec<u8> },
    /// An image which has already been decoded.
    #[cfg_attr(not(windows), allow(unused))]
    Image(DynamicImage),
    /// Plain text.
    #[cfg_attr(not(windows), allow(unused))]
    Text(String),
}

/// The clipboard as it is broadcast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Clipboard {
    pub(crate) ty: &'static str,
    pub(crate) data: Vec<u8>,
}

impl Clipboard {
    fn text(text: &(impl ?Sized + AsRef<[u8]>)) -> Self {
        Self {
            ty: "text/plain",
            data: filter_data(text),
        }
    }
}

/// An image which text has to be recognized in.
pub(crate) enum Image {
    Encoded(ImageFormat, Vec<u8>),
    Decoded(DynamicImage),
}

pub(crate) enum Prepared {
    /// Can be broadcast as it is.
    Ready(Clipboard),
    /// Needs [`recognize`].
    Image(Image),
    Unsupported,
}

/// Work out what to do with the given content, without doing any slow work.
pub(crate) fn prepare(content: Content) -> Prepared {
    let (mimetype, data) = match content {
        Content::Data { mimetype, data } => (mimetype, data),
        Content::Image(image) => return Prepared::Image(Image::Decoded(image)),
        Content::Text(text) => return Prepared::Ready(Clipboard::text(&text)),
    };

    let format = match mimetype.as_str() {
        "UTF8_STRING" | "text/plain;charset=utf-8" => {
            return Prepared::Ready(Clipboard::text(&data));
        }
        "STRING" | "text/plain" => {
            return Prepared::Ready(Clipboard::text(&decode_escaped(&data)));
        }
        "application/json" => {
            return Prepared::Ready(Clipboard {
                ty: "application/json",
                data,
            });
        }
        "image/png" => ImageFormat::Png,
        "image/tiff" => ImageFormat::Tiff,
        "image/webp" => ImageFormat::WebP,
        "image/jpeg" | "image/jpg" => ImageFormat::Jpeg,
        _ => return Prepared::Unsupported,
    };

    Prepared::Image(Image::Encoded(format, data))
}

/// Decode a bitmap without a file header, as it is on the Windows clipboard.
#[cfg(any(windows, test))]
pub(crate) fn decode_bitmap(data: &[u8]) -> image::ImageResult<DynamicImage> {
    use image::codecs::bmp::BmpDecoder;
    use image::{ImageDecoder, Limits};

    let mut decoder = BmpDecoder::new_without_file_header(std::io::Cursor::new(data))?;

    // The size is whatever the header says, and isn't limited by default when
    // using a decoder directly.
    let mut limits = Limits::default();
    limits.reserve(decoder.total_bytes())?;
    decoder.set_limits(limits)?;

    DynamicImage::from_decoder(decoder)
}

/// Recognize the text in an image, or `None` if there is none.
///
/// This is slow and blocks the current thread.
pub(crate) fn recognize<F, T, E>(image: Image, image_to_text: F) -> Option<Clipboard>
where
    F: FnOnce(&[u8], usize, usize, usize) -> Result<T, E>,
    T: AsRef<str>,
    E: std::fmt::Debug,
{
    let image = match image {
        Image::Decoded(image) => image,
        Image::Encoded(format, data) => {
            tracing::trace!(len = data.len(), "Decoding image");

            match image::load_from_memory_with_format(&data, format) {
                Ok(image) => image,
                Err(error) => {
                    tracing::warn!(?error, "Failed to load clipboard image");
                    return None;
                }
            }
        }
    };

    let (width, height) = (image.width(), image.height());

    let (data, bytes_per_pixel) = if image.color().has_color() {
        (image.into_rgb8().into_raw(), 3)
    } else {
        (image.into_luma8().into_raw(), 1)
    };

    tracing::trace!(len = data.len(), width, height, bytes_per_pixel);

    let (Ok(width), Ok(height)) = (usize::try_from(width), usize::try_from(height)) else {
        tracing::warn!(width, height, "Image dimensions out of range");
        return None;
    };

    let text = match image_to_text(&data, width, height, bytes_per_pixel) {
        Ok(text) => text,
        Err(error) => {
            tracing::warn!(?error, "Image recognition failed");
            return None;
        }
    };

    let text = text.as_ref();
    let clipboard = Clipboard::text(&trim_whitespace(text));

    tracing::trace!(text, "Recognized");

    if clipboard.data.is_empty() {
        return None;
    }

    Some(clipboard)
}

/// Decode text in which characters might be escaped as `\uXXXX`.
///
/// This is how characters are sent which the encoding of the clipboard cannot
/// represent. Anything which is not a valid escape is kept as it is, and bytes
/// which are not UTF-8 are skipped.
fn decode_escaped(data: &[u8]) -> String {
    let text = data
        .utf8_chunks()
        .map(|chunk| chunk.valid())
        .collect::<String>();

    let mut output = String::with_capacity(text.len());
    let mut rest = text.as_str();

    while let Some((head, tail)) = rest.split_once('\\') {
        output.push_str(head);

        if let Some((c, tail)) = decode_escape(tail) {
            output.push(c);
            rest = tail;
        } else {
            output.push('\\');
            rest = tail;
        }
    }

    output.push_str(rest);
    output
}

/// Decode the escape following a backslash, returning what remains after it.
fn decode_escape(input: &str) -> Option<(char, &str)> {
    fn unit(input: &str) -> Option<(u16, &str)> {
        let (digits, rest) = input.strip_prefix('u')?.split_at_checked(4)?;

        // Parsing on its own accepts a leading sign.
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }

        Some((u16::from_str_radix(digits, 16).ok()?, rest))
    }

    if let Some(rest) = input.strip_prefix('\\') {
        return Some(('\\', rest));
    }

    let (first, rest) = unit(input)?;

    if let Some(c) = char::from_u32(u32::from(first)) {
        return Some((c, rest));
    }

    let (second, rest) = unit(rest.strip_prefix('\\')?)?;
    let c = char::decode_utf16([first, second]).next()?.ok()?;
    Some((c, rest))
}

fn trim_whitespace(input: &str) -> String {
    input.chars().filter(|c| !c.is_whitespace()).collect()
}

fn filter_data(data: &(impl ?Sized + AsRef<[u8]>)) -> Vec<u8> {
    data.as_ref()
        .iter()
        .copied()
        .filter(|b| !b.is_ascii_control() && !b.is_ascii_whitespace())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;
    use std::io::Cursor;

    use image::{DynamicImage, ImageFormat};

    use super::{
        decode_bitmap, decode_escaped, filter_data, prepare, recognize, trim_whitespace, Clipboard,
        Content, Image, Prepared,
    };

    fn ready(mimetype: &str, data: &[u8]) -> Clipboard {
        let content = Content::Data {
            mimetype: mimetype.to_owned(),
            data: data.to_vec(),
        };

        match prepare(content) {
            Prepared::Ready(clipboard) => clipboard,
            _ => panic!("{mimetype} should be ready"),
        }
    }

    #[test]
    fn escaped_keeps_utf8() {
        assert_eq!(decode_escaped("日本語 abc".as_bytes()), "日本語 abc");
        assert_eq!(decode_escaped("日\\u672c語".as_bytes()), "日本語");
        assert_eq!(decode_escaped(b""), "");
    }

    #[test]
    fn escaped_skips_invalid_utf8() {
        assert_eq!(decode_escaped(b"a\xffb\xe6\x97"), "ab");
    }

    #[test]
    fn escaped_decodes_escapes() {
        assert_eq!(decode_escaped(br"\u65e5\u672C\u8a9e"), "日本語");
        assert_eq!(decode_escaped(br"\\u65e5"), r"\u65e5");
        assert_eq!(decode_escaped(br"\ud842\udf9f"), "𠮟");
        assert_eq!(decode_escaped(br"a\ud842\udf9fb"), "a𠮟b");
    }

    #[test]
    fn escaped_keeps_malformed_escapes() {
        for text in [
            r"C:\users\x",
            r"\",
            r"\u",
            r"\u65e",
            r"\u+123",
            r"\u65日",
            r"\ud842",
            r"\udf9f",
            r"\udf9f\ud842",
            r"\ud842\n",
        ] {
            assert_eq!(decode_escaped(text.as_bytes()), text);
        }

        assert_eq!(decode_escaped(br"\ud842\u65e5"), r"\ud842日");
        assert_eq!(decode_escaped(br"\ud842\ud842\udf9f"), r"\ud842𠮟");
    }

    #[test]
    fn filters_whitespace_and_control() {
        assert_eq!(filter_data("日本語"), "日本語".as_bytes());
        assert_eq!(filter_data(" \n日本 \t語\0\r\n"), "日本語".as_bytes());
        assert_eq!(filter_data(" \n"), b"");
        assert_eq!(filter_data(""), b"");
    }

    #[test]
    fn trims_unicode_whitespace() {
        assert_eq!(trim_whitespace("日本語"), "日本語");
        assert_eq!(trim_whitespace("日 本\u{3000}語\n"), "日本語");
        assert_eq!(trim_whitespace(" \n\u{3000}"), "");
        assert_eq!(trim_whitespace(""), "");
    }

    #[test]
    fn prepares_text() {
        for mimetype in [
            "UTF8_STRING",
            "STRING",
            "text/plain",
            "text/plain;charset=utf-8",
        ] {
            let clipboard = ready(mimetype, "日本語\n".as_bytes());
            assert_eq!(clipboard.ty, "text/plain");
            assert_eq!(clipboard.data, "日本語".as_bytes());
        }
    }

    #[test]
    fn prepares_json_unchanged() {
        let clipboard = ready("application/json", b"{ \"primary\": \"a b\" }");
        assert_eq!(clipboard.ty, "application/json");
        assert_eq!(clipboard.data, b"{ \"primary\": \"a b\" }");
    }

    #[test]
    fn ignores_unknown_types() {
        let content = Content::Data {
            mimetype: "text/html".to_owned(),
            data: Vec::new(),
        };

        assert!(matches!(prepare(content), Prepared::Unsupported));
    }

    #[test]
    fn recognizes_every_pixel_format() {
        for (image, expected) in [
            (DynamicImage::new_luma8(3, 2), 1),
            (DynamicImage::new_luma_a8(3, 2), 1),
            (DynamicImage::new_luma16(3, 2), 1),
            (DynamicImage::new_luma_a16(3, 2), 1),
            (DynamicImage::new_rgb8(3, 2), 3),
            (DynamicImage::new_rgba8(3, 2), 3),
            (DynamicImage::new_rgb16(3, 2), 3),
            (DynamicImage::new_rgba16(3, 2), 3),
        ] {
            let mut png = Cursor::new(Vec::new());
            image.write_to(&mut png, ImageFormat::Png).unwrap();

            let content = Content::Data {
                mimetype: "image/png".to_owned(),
                data: png.into_inner(),
            };

            let Prepared::Image(image) = prepare(content) else {
                panic!("Expected an image");
            };

            let clipboard = recognize(image, |data, width, height, bytes_per_pixel| {
                assert_eq!((width, height, bytes_per_pixel), (3, 2, expected));
                assert_eq!(data.len(), width * height * bytes_per_pixel);
                Ok::<_, Infallible>("日 本 語\n")
            });

            assert_eq!(clipboard.unwrap().data, "日本語".as_bytes());
        }
    }

    #[test]
    fn decodes_bitmaps() {
        const FILE_HEADER: usize = 14;

        let expected = DynamicImage::new_rgb8(3, 2);
        let mut bitmap = Cursor::new(Vec::new());
        expected.write_to(&mut bitmap, ImageFormat::Bmp).unwrap();
        let mut bitmap = bitmap.into_inner().split_off(FILE_HEADER);
        assert_eq!(decode_bitmap(&bitmap).unwrap(), expected);

        assert!(decode_bitmap(b"").is_err());
        assert!(decode_bitmap(b"not a bitmap").is_err());
        assert!(decode_bitmap(&bitmap[..bitmap.len() - 24]).is_err());

        // Dimensions which would need gigabytes of memory.
        bitmap[4..8].copy_from_slice(&60000i32.to_le_bytes());
        bitmap[8..12].copy_from_slice(&60000i32.to_le_bytes());
        assert!(matches!(
            decode_bitmap(&bitmap),
            Err(image::ImageError::Limits(..))
        ));
    }

    #[test]
    fn sends_nothing_when_nothing_is_recognized() {
        let image = Image::Decoded(DynamicImage::new_luma8(1, 1));
        let clipboard = recognize(image, |_, _, _, _| Ok::<_, Infallible>(" \n"));
        assert_eq!(clipboard, None);

        let image = Image::Encoded(ImageFormat::Png, b"not a png".to_vec());
        let clipboard = recognize(image, |_, _, _, _| Ok::<_, Infallible>("text"));
        assert_eq!(clipboard, None);
    }
}
