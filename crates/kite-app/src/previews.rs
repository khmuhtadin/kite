//! One screenshot per hidden page for both its sleep placeholder and its hover/popup preview.
//! Keep the pixel work independent of CEF so malformed, tiny and high-DPI buffers can be tested directly.

pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The half-size sleep image and quarter-size hover card, sharing one decode.
pub fn scaled(full: &[u8], width: i32, height: i32) -> Option<(Pixels, Pixels)> {
    let (w, h) = (usize::try_from(width).ok()?, usize::try_from(height).ok()?);
    if w < 4 || h < 4 || w.checked_mul(h)?.checked_mul(4)? != full.len() {
        return None;
    }
    let half = shrink(full, w, h);
    let quarter = shrink(&half.rgba, half.width as usize, half.height as usize);
    Some((half, quarter))
}

/// Box-filter RGBA pixels two by two, dropping an odd last row or column.
fn shrink(full: &[u8], w: usize, h: usize) -> Pixels {
    let (sw, sh) = (w / 2, h / 2);
    let mut out = vec![0u8; sw * sh * 4];
    for y in 0..sh {
        for x in 0..sw {
            for c in 0..4 {
                let at = |dx: usize, dy: usize| full[((2 * y + dy) * w + 2 * x + dx) * 4 + c] as u32;
                out[(y * sw + x) * 4 + c] = ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4) as u8;
            }
        }
    }
    Pixels { width: sw as u32, height: sh as u32, rgba: out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrink_averages() {
        let px: Vec<u8> = (0..4 * 4).flat_map(|i| [i as u8 * 10, 0, 0, 255]).collect();
        let (half, quarter) = scaled(&px, 4, 4).unwrap();
        assert_eq!((half.width, half.height), (2, 2));
        assert_eq!(&half.rgba[0..4], &[25, 0, 0, 255]); // (0+10+40+50)/4
        assert_eq!(quarter.rgba, [75, 0, 0, 255]);
    }

    #[test]
    fn incomplete_or_tiny_buffers_are_skipped() {
        assert!(scaled(&[0; 63], 4, 4).is_none());
        assert!(scaled(&[0; 12], 1, 3).is_none());
        assert!(scaled(&[], -1, 0).is_none());
        assert!(scaled(&[], i32::MAX, i32::MAX).is_none());
        let (half, quarter) = scaled(&[1; 9 * 5 * 4], 9, 5).unwrap();
        assert_eq!((half.width, half.height, quarter.width, quarter.height), (4, 2, 2, 1));
        assert_eq!(quarter.rgba, [1; 8]);
    }
}
