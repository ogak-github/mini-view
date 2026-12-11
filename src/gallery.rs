//! Finding the images that live next to the opened file, in browsing order.

use std::cmp::Ordering;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Extensions GPUI's `img()` can decode (the `image` crate features it enables, plus SVG).
const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "ico", "svg", "tga", "qoi", "pbm",
    "pgm", "ppm", "pnm", "hdr", "exr", "dds",
];

pub fn is_supported_image(path: &Path) -> bool {
    path.extension().and_then(OsStr::to_str).is_some_and(|ext| {
        IMAGE_EXTENSIONS
            .iter()
            .any(|known| known.eq_ignore_ascii_case(ext))
    })
}

/// Returns every supported image in `path`'s directory, sorted the way a file manager
/// shows them, plus the index of `path` itself in that list.
///
/// Falls back to just `path` if the directory can't be read or `path` isn't in it,
/// so the viewer always has at least the image it was opened with.
pub fn sibling_images(path: &Path) -> (Vec<PathBuf>, usize) {
    let fallback = || (vec![path.to_path_buf()], 0);

    let Some(file_name) = path.file_name() else {
        return fallback();
    };
    let dir = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return fallback();
    };

    let mut images: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| dir.join(entry.file_name()))
        .filter(|candidate| is_supported_image(candidate) && candidate.is_file())
        .collect();
    images.sort_by(|a, b| natural_cmp(&display_name(a), &display_name(b)));

    match images
        .iter()
        .position(|candidate| candidate.file_name() == Some(file_name))
    {
        Some(index) => (images, index),
        None => fallback(),
    }
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// "Natural" order: digit runs compare by numeric value,
/// so `img2.png` comes before `img10.png`. Callers pass already-lowercased names.
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut a = a.chars().peekable();
    let mut b = b.chars().peekable();

    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let left = take_digits(&mut a);
                let right = take_digits(&mut b);
                // Compare by magnitude without parsing, so huge numbers can't overflow:
                // strip leading zeros, then longer run wins, then lexical.
                let left_trimmed = left.trim_start_matches('0');
                let right_trimmed = right.trim_start_matches('0');
                let ordering = left_trimmed
                    .len()
                    .cmp(&right_trimmed.len())
                    .then_with(|| left_trimmed.cmp(right_trimmed))
                    .then_with(|| left.len().cmp(&right.len()));
                if ordering != Ordering::Equal {
                    return ordering;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                a.next();
                b.next();
            }
        }
    }
}

fn take_digits(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut digits = String::new();
    while let Some(c) = chars.peek().copied().filter(char::is_ascii_digit) {
        digits.push(c);
        chars.next();
    }
    digits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_cmp_orders_numbers_by_value() {
        let mut names = vec!["img10.png", "img2.png", "img1.png", "img002.png"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, ["img1.png", "img2.png", "img002.png", "img10.png"]);
    }

    #[test]
    fn natural_cmp_handles_plain_text_and_prefixes() {
        assert_eq!(natural_cmp("a.png", "b.png"), Ordering::Less);
        assert_eq!(natural_cmp("photo", "photo1"), Ordering::Less);
        assert_eq!(natural_cmp("same", "same"), Ordering::Equal);
    }

    #[test]
    fn is_supported_image_ignores_case_and_unknown_extensions() {
        assert!(is_supported_image(Path::new("a/B.JPG")));
        assert!(is_supported_image(Path::new("x.webp")));
        assert!(!is_supported_image(Path::new("notes.txt")));
        assert!(!is_supported_image(Path::new("no_extension")));
    }

    #[test]
    fn sibling_images_lists_only_images_in_natural_order() {
        let dir = temp_dir("lists_only_images");
        for name in ["b10.png", "b2.jpg", "A1.PNG", "readme.txt"] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        std::fs::create_dir(dir.join("folder.png")).unwrap();

        let (images, index) = sibling_images(&dir.join("b2.jpg"));
        let names: Vec<_> = images
            .iter()
            .map(|path| path.file_name().unwrap().to_str().unwrap())
            .collect();

        assert_eq!(names, ["A1.PNG", "b2.jpg", "b10.png"]);
        assert_eq!(index, 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sibling_images_falls_back_to_the_given_path() {
        let missing = Path::new("/definitely/not/here/pic.png");
        assert_eq!(sibling_images(missing), (vec![missing.to_path_buf()], 0));
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mini-view-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
