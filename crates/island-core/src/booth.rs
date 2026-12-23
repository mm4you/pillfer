use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Filter {
    #[default]
    Original,
    Noir,
    Cool,
    Warm,
    Bright,
    Pink,
}

impl Filter {
    pub const ALL: [Self; 6] = [
        Self::Original,
        Self::Noir,
        Self::Cool,
        Self::Warm,
        Self::Bright,
        Self::Pink,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Original => "photo_original",
            Self::Noir => "photo_noir",
            Self::Cool => "photo_cool",
            Self::Warm => "photo_warm",
            Self::Bright => "photo_bright",
            Self::Pink => "photo_pink",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Off,
    Starting,
    Live,
    Unavailable,
    AccessDenied,
    Review,
    Saving,
    Saved,
    SaveFailed,
    Recoverable,
    Missing,
}

#[derive(Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub swatches: Vec<u8>,
    pub filter: Filter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileAction {
    Done,
    Failed,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedPhoto {
    pub path: std::path::PathBuf,
    pub bytes: u64,
    pub sha256: [u8; 32],
}

impl From<bool> for FileAction {
    fn from(ok: bool) -> Self {
        if ok { Self::Done } else { Self::Failed }
    }
}

#[derive(Debug, Clone)]
pub enum PhotoCopy {
    Image(Arc<Frame>),
    File(SavedPhoto),
}

#[derive(Default)]
pub struct View {
    pub phase: Phase,
    pub filter: Filter,
    pub frame: Option<Arc<Frame>>,
    pub saved: Option<SavedPhoto>,
    pub open_failed: bool,
    pub recovery_seconds: u8,
}

impl View {
    pub fn can_shoot(&self) -> bool {
        self.phase == Phase::Live && self.frame.as_ref().is_some_and(|f| f.filter == self.filter)
    }
}

// Per-channel lookup tables are built once, outside the frame loop.
const fn curves(gains: [i32; 3], lift: [i32; 3]) -> [[u8; 256]; 3] {
    let mut lut = [[0; 256]; 3];
    let mut c = 0;
    while c < 3 {
        let mut i = 0;
        while i < 256 {
            let value = (i as i32 * gains[c] + 50) / 100 + lift[c];
            lut[c][i] = if value < 0 {
                0
            } else if value > 255 {
                255
            } else {
                value as u8
            };
            i += 1;
        }
        c += 1;
    }
    lut
}

static LUTS: [[[u8; 256]; 3]; 6] = [
    curves([100; 3], [0; 3]),
    curves([128; 3], [-35; 3]),
    curves([93, 100, 106], [0, 3, 9]),
    curves([105, 100, 91], [8, 2, 0]),
    curves([97; 3], [19; 3]),
    curves([104, 94, 99], [11, 4, 9]),
];

impl Filter {
    #[inline]
    fn apply(self, [b, g, r, _]: [u8; 4]) -> [u8; 4] {
        let lut = &LUTS[self as usize];
        if self == Self::Noir {
            let y = (r as usize * 54 + g as usize * 183 + b as usize * 19) >> 8;
            let v = lut[0][y];
            [v, v, v, 255]
        } else {
            [
                lut[0][r as usize],
                lut[1][g as usize],
                lut[2][b as usize],
                255,
            ]
        }
    }
}

pub const SWATCH_W: u32 = 48;
pub const SWATCH_H: u32 = 32;
pub const STRIP_HEIGHT: u32 = SWATCH_H * Filter::ALL.len() as u32;

impl Frame {
    pub fn from_bgra(width: u32, height: u32, mut bgra: Vec<u8>, filter: Filter) -> Option<Self> {
        if width == 0
            || height == 0
            || width.checked_mul(height)?.checked_mul(4)? as usize != bgra.len()
        {
            return None;
        }
        let pixels = bgra.as_chunks_mut::<4>().0;
        for row in pixels.chunks_exact_mut(width as usize) {
            row.reverse();
        }

        // All six tiles sample the same ungraded center crop. Only one full
        // frame is transformed, and all thumbnails share a single GPU upload.
        let mut swatches = vec![0; (SWATCH_W * STRIP_HEIGHT * 4) as usize];
        let scale = (width as f32 / SWATCH_W as f32).min(height as f32 / SWATCH_H as f32);
        for y in 0..SWATCH_H {
            for x in 0..SWATCH_W {
                let dx = x as f32 + 0.5 - SWATCH_W as f32 * 0.5;
                let dy = y as f32 + 0.5 - SWATCH_H as f32 * 0.5;
                let corner_x = (dx.abs() - 17.).max(0.);
                let corner_y = (dy.abs() - 9.).max(0.);
                if corner_x * corner_x + corner_y * corner_y > 49. {
                    continue;
                }
                let sx = ((width as f32 * 0.5 + dx * scale) as u32).min(width - 1);
                let sy = ((height as f32 * 0.5 + dy * scale) as u32).min(height - 1);
                let pixel = pixels[(sy * width + sx) as usize];
                for f in Filter::ALL {
                    let offset = ((f as u32 * SWATCH_H + y) * SWATCH_W + x) as usize * 4;
                    swatches[offset..offset + 4].copy_from_slice(&f.apply(pixel));
                }
            }
        }
        for pixel in pixels {
            *pixel = filter.apply(*pixel);
        }
        Some(Self {
            width,
            height,
            rgba: bgra,
            swatches,
            filter,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_button_matches_the_full_frame_without_stacking_filters() {
        let color = vec![54, 128, 179, 255];
        let base = Frame::from_bgra(1, 1, color.clone(), Filter::Noir).unwrap();
        for filter in Filter::ALL {
            let frame = Frame::from_bgra(1, 1, color.clone(), filter).unwrap();
            let pos =
                ((filter as u32 * SWATCH_H + SWATCH_H / 2) * SWATCH_W + SWATCH_W / 2) as usize * 4;
            assert_eq!(&base.swatches[pos..pos + 4], frame.rgba);
            assert_eq!(base.swatches, frame.swatches);
        }
        assert!(Frame::from_bgra(2, 2, color, Filter::Warm).is_none());
    }
}
