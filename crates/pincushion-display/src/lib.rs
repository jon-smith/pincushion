//! Headless e-ink drawing and PNG preview for host applications.

use embedded_graphics::{
    pixelcolor::{BinaryColor, Gray2, GrayColor},
    prelude::*,
};
use std::{convert::Infallible, fs::File, io, path::Path, process::Command};

pub struct Frame<C = BinaryColor> {
    size: Size,
    pixels: Vec<u8>,
    luminance: fn(C) -> u8,
}

impl Frame {
    /// Black ink on white paper.
    pub fn new(size: Size) -> io::Result<Self> {
        Self::allocate(size, |color| if color.is_on() { 0 } else { 255 })
    }

    /// Maps four ink levels to evenly spaced PNG intensities.
    pub fn four_levels(size: Size) -> io::Result<Frame<Gray2>> {
        Frame::allocate(size, |color: Gray2| color.luma() * 85)
    }
}

impl<C> Frame<C> {
    fn allocate(size: Size, luminance: fn(C) -> u8) -> io::Result<Self> {
        let count = usize::try_from(u64::from(size.width) * u64::from(size.height))
            .map_err(io::Error::other)?;
        if count == 0 {
            return Err(io::Error::other("empty display"));
        }
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(count).map_err(io::Error::other)?;
        pixels.resize(count, 255);
        Ok(Self {
            size,
            pixels,
            luminance,
        })
    }

    /// Rows from top to bottom, with zero for black and 255 for white.
    pub fn rows(&self) -> impl Iterator<Item = &[u8]> {
        self.pixels.chunks_exact(self.size.width as usize)
    }

    pub fn save(&self, path: &Path) -> Result<(), png::EncodingError> {
        let mut encoder = png::Encoder::new(File::create(path)?, self.size.width, self.size.height);
        encoder.set_color(png::ColorType::Grayscale);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&self.pixels)?;
        writer.finish()
    }
}

impl<C> OriginDimensions for Frame<C> {
    fn size(&self) -> Size {
        self.size
    }
}

impl<C: PixelColor> DrawTarget for Frame<C> {
    type Color = C;
    type Error = Infallible;
    fn draw_iter<I: IntoIterator<Item = Pixel<C>>>(&mut self, pixels: I) -> Result<(), Infallible> {
        let bounds = self.bounding_box();
        for Pixel(point, color) in pixels {
            if bounds.contains(point) {
                let (Ok(x), Ok(y)) = (usize::try_from(point.x), usize::try_from(point.y)) else {
                    continue;
                };
                let index = y * self.size.width as usize + x;
                if let Some(value) = self.pixels.get_mut(index) {
                    *value = (self.luminance)(color);
                }
            }
        }
        Ok(())
    }
}

/// Opens an exported image with the desktop's registered viewer.
pub fn preview(path: &Path) -> io::Result<()> {
    let viewer = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer.exe"
    } else {
        "xdg-open"
    };
    if Command::new(viewer)
        .arg(path.canonicalize()?)
        .status()?
        .success()
    {
        Ok(())
    } else {
        Err(io::Error::other("image viewer failed"))
    }
}

#[cfg(feature = "window")]
pub mod window;
