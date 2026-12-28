//! Photos without what the camera wrote into them: where and when they were taken and with
//! what. The picture itself stays as it is, to the last bit.

/// The picture without its details, and whether there were any. `None` for a file that
/// isn't what it says.
pub fn strip(bytes: &[u8]) -> Option<(Vec<u8>, bool)> {
    let stripped = match bytes {
        [0xFF, 0xD8, ..] => jpeg(bytes),
        [0x89, b'P', b'N', b'G', ..] => png(bytes),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => webp(bytes),
        _ => None,
    }?;
    let had_some = stripped.len() < bytes.len();
    Some((stripped, had_some))
}

/// Which way up a photo is (1 to 8), of all that a camera writes the one thing needed.
fn orientation(exif: &[u8]) -> Option<u16> {
    let tiff = exif.strip_prefix(b"Exif\0\0")?;
    let little = tiff.starts_with(b"II");
    let two = |at: usize| {
        let bytes = tiff.get(at..at + 2)?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    };
    let four = |at: usize| {
        let (a, b) = (u32::from(two(at)?), u32::from(two(at + 2)?));
        Some(if little { b << 16 | a } else { a << 16 | b } as usize)
    };
    let list = four(4)?;
    (0..usize::from(two(list)?))
        .map(|entry| list + 2 + entry * 12)
        .find(|entry| two(*entry) == Some(0x0112))
        .and_then(|entry| two(entry + 8))
        .filter(|turned| (2..=8).contains(turned))
}

/// A block of EXIF that says only that.
fn only_orientation(turned: u16) -> Vec<u8> {
    let mut block = vec![0xFF, 0xE1, 0, 34];
    block.extend(b"Exif\0\0MM\0\x2A\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01");
    block.extend(turned.to_be_bytes());
    block.extend([0; 6]);
    block
}

fn jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = bytes[..2].to_vec();
    let mut at = 2;
    loop {
        let marker = *bytes.get(at + 1)?;
        if bytes[at] != 0xFF {
            return None;
        }
        match marker {
            // Filling between two blocks.
            0xFF => {
                at += 1;
                continue;
            }
            // From here on it is the picture. Phones put a second one after its end, with
            // details of its own.
            0xDA => {
                let end = end_of_picture(bytes, at)?;
                out.extend(&bytes[at..end]);
                return Some(out);
            }
            _ => {}
        }
        let length = usize::from(u16::from_be_bytes([
            *bytes.get(at + 2)?,
            *bytes.get(at + 3)?,
        ]));
        let block = bytes.get(at..at + 2 + length)?;
        let content = block.get(4..)?;
        match marker {
            0xE1 => {
                if let Some(turned) = orientation(content) {
                    out.extend(only_orientation(turned));
                }
            }
            // The colours are in 0xE2, but so is the list of the pictures after the first.
            0xE2 if content.starts_with(b"ICC_PROFILE") => out.extend(block),
            // How it is stored, and which colours Adobe's programs meant.
            0xE0 | 0xEE => out.extend(block),
            // What other makers add, and comments.
            0xE2..=0xEF | 0xFE => {}
            _ => out.extend(block),
        }
        at += block.len();
    }
}

/// Where the first picture ends: the mark for it is never inside, where 0xFF is always
/// followed by 0 or the number of a restart.
fn end_of_picture(bytes: &[u8], start: usize) -> Option<usize> {
    let mut at = start;
    while let Some(next) = bytes.get(at..at + 2) {
        if next == [0xFF, 0xD9] {
            return Some(at + 2);
        }
        at += 1;
    }
    // Cut short, but it can be seen as far as it goes.
    Some(bytes.len())
}

fn png(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = bytes.get(..8)?.to_vec();
    let mut at = 8;
    while at < bytes.len() {
        let length = u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize;
        let block = bytes.get(at..at.checked_add(length)?.checked_add(12)?)?;
        let name = &block[4..8];
        if ![b"eXIf", b"tEXt", b"zTXt", b"iTXt", b"tIME"].contains(&name.try_into().ok()?) {
            out.extend(block);
        }
        at += block.len();
        if name == b"IEND" {
            break;
        }
    }
    Some(out)
}

fn webp(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = bytes.get(..12)?.to_vec();
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let length = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().ok()?) as usize;
        let end = at + 8 + length + length % 2;
        let block = bytes.get(at..end.min(bytes.len()))?;
        match &block[..4] {
            b"EXIF" | b"XMP " => {}
            b"VP8X" => {
                let from = out.len();
                out.extend(block);
                // It says which blocks follow; these two no longer do.
                *out.get_mut(from + 8)? &= !0b0000_1100;
            }
            _ => out.extend(block),
        }
        at = end;
    }
    let size = u32::try_from(out.len() - 8).ok()?;
    out[4..8].copy_from_slice(&size.to_le_bytes());
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(marker: u8, content: &[u8]) -> Vec<u8> {
        let mut block = vec![0xFF, marker];
        block.extend((content.len() as u16 + 2).to_be_bytes());
        block.extend(content);
        block
    }

    #[test]
    fn a_photo_forgets_where_it_was_taken() {
        // Turned by a quarter (6), and with a place.
        let mut exif = b"Exif\0\0II\x2A\0\x08\0\0\0\x02\0".to_vec();
        exif.extend(b"\x12\x01\x03\0\x01\0\0\0\x06\0\0\0");
        exif.extend(b"\x25\x88\x04\0\x01\0\0\0\x20\0\0\0GPS 31.9N");
        let picture = b"\xFF\xDA\0\x02scan\xFF\0more\xFF\xD9";
        let photo = [
            &b"\xFF\xD8"[..],
            &block(0xE0, b"JFIF"),
            &block(0xE1, &exif),
            &block(0xE1, b"http://ns.adobe.com/xap/ place"),
            &block(0xE2, b"ICC_PROFILE\0colours"),
            &block(0xFE, b"made by hand"),
            &block(0xDB, b"table"),
            picture,
            b"\xFF\xD8second picture GPS",
        ]
        .concat();
        let (stripped, had_some) = strip(&photo).unwrap();
        assert!(had_some);
        let has = |what: &[u8]| stripped.windows(what.len()).any(|part| part == what);
        assert!(!has(b"GPS") && !has(b"place") && !has(b"hand"));
        assert!(has(b"JFIF") && has(b"colours") && has(b"table"));
        assert!(stripped.ends_with(picture));
        // It still stands the right way up.
        let at = stripped
            .windows(4)
            .position(|part| part == b"Exif")
            .unwrap();
        assert_eq!(orientation(&stripped[at..]), Some(6));
        let again = strip(&stripped).unwrap();
        assert_eq!(again, (stripped, false));
        assert_eq!(strip(b"\xFF\xD8\xFF"), None);
        assert_eq!(strip(b"GIF89a"), None);
    }

    #[test]
    fn so_do_png_and_webp() {
        let chunk = |name: &[u8], content: &[u8]| {
            [
                &(content.len() as u32).to_be_bytes(),
                name,
                content,
                b"sum!",
            ]
            .concat()
        };
        let start = b"\x89PNG\r\n\x1a\n";
        let png = [
            &start[..],
            &chunk(b"IHDR", b"size"),
            &chunk(b"eXIf", b"GPS"),
            &chunk(b"iTXt", b"place"),
            &chunk(b"IDAT", b"picture"),
            &chunk(b"IEND", b""),
        ];
        let left = [png[0], png[1], png[4], png[5]].concat();
        assert_eq!(strip(&png.concat()).unwrap(), (left, true));

        let part = |name: &[u8], content: &[u8]| {
            let mut part = [name, &(content.len() as u32).to_le_bytes(), content].concat();
            part.resize(part.len().next_multiple_of(2), 0);
            part
        };
        let webp = |parts: &[Vec<u8>]| {
            let parts = parts.concat();
            [
                b"RIFF",
                &(parts.len() as u32 + 4).to_le_bytes()[..],
                b"WEBP",
                &parts,
            ]
            .concat()
        };
        let whole = webp(&[
            part(b"VP8X", &[0b0010_1100, 0, 0, 0, 1, 0, 0, 1, 0, 0]),
            part(b"VP8 ", b"picture"),
            part(b"EXIF", b"GPS"),
        ]);
        let left = webp(&[
            part(b"VP8X", &[0b0010_0000, 0, 0, 0, 1, 0, 0, 1, 0, 0]),
            part(b"VP8 ", b"picture"),
        ]);
        assert_eq!(strip(&whole).unwrap(), (left, true));
    }
}
