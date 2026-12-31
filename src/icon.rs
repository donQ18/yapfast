//! Desktop icon artwork, imported icons, and pictures drawn from SVG.

use std::{
    io::{Cursor, Read, Write},
    path::Path,
};

use image::{ImageFormat, ImageReader, RgbaImage, imageops};
use yapfast_core::theme::{self, Theme};
use yapfast_iced::{IconChoice, IconTarget};

#[cfg(any(target_os = "linux", windows))]
pub use crate::APP_ID;

/// A picture as straight (not premultiplied) RGBA, four bytes a pixel.
#[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

const ICON_SIZE: u32 = 256;
const MAX_FILE: u64 = 8 * 1024 * 1024;
const MAX_SIDE: u32 = 4096;

fn filename(target: IconTarget) -> &'static str {
    match target {
        IconTarget::Application => "application-icon.png",
        IconTarget::Tray => "tray-icon.png",
    }
}

/// Reads a supported image and fits it on a square canvas.
pub fn prepare(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_FILE + 1).read_to_end(&mut bytes))
        .map_err(|_| yapfast_core::i18n::tr("Could not read the chosen image."))?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(yapfast_core::i18n::tr("Choose an image no larger than 8 MiB.").into());
    }
    let invalid = yapfast_core::i18n::tr("Choose a readable PNG, ICO, JPEG, WebP or SVG image.");
    let mut reader = ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|_| invalid)?;
    let mut resized = match reader.format() {
        None => {
            let rendered = rasterize(&bytes, ICON_SIZE).ok_or(invalid)?;
            // Text, raster pictures and linked files are not drawn, which can leave nothing.
            if rendered
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[3] == 0)
            {
                return Err(
                    "Choose an SVG drawn with shapes. Text, pictures and linked \
                     files in it are left out."
                        .into(),
                );
            }
            RgbaImage::from_raw(rendered.width, rendered.height, rendered.pixels).ok_or(invalid)?
        }
        Some(ImageFormat::Png | ImageFormat::Ico | ImageFormat::Jpeg | ImageFormat::WebP) => {
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(MAX_SIDE);
            limits.max_image_height = Some(MAX_SIDE);
            limits.max_alloc = Some(128 * 1024 * 1024);
            reader.limits(limits);
            let decoded = reader.decode().map_err(|err| match err {
                image::ImageError::Limits(_) => "Choose an image up to 4096 × 4096 pixels.",
                _ => invalid,
            })?;
            if (decoded.width(), decoded.height()) == (ICON_SIZE, ICON_SIZE) {
                decoded.into_rgba8()
            } else {
                decoded
                    .resize(ICON_SIZE, ICON_SIZE, imageops::FilterType::Lanczos3)
                    .into_rgba8()
            }
        }
        Some(_) => return Err(invalid.into()),
    };
    if resized.dimensions() != (ICON_SIZE, ICON_SIZE) {
        let mut square = RgbaImage::new(ICON_SIZE, ICON_SIZE);
        imageops::replace(
            &mut square,
            &resized,
            i64::from((ICON_SIZE - resized.width()) / 2),
            i64::from((ICON_SIZE - resized.height()) / 2),
        );
        resized = square;
    }
    let mut png = Cursor::new(Vec::new());
    resized
        .write_to(&mut png, ImageFormat::Png)
        .map_err(|_| "Could not prepare the icon.")?;
    Ok(png.into_inner())
}

/// Replaces the saved copy only once the new file is complete.
pub fn save(root: &Path, target: IconTarget, png: &[u8]) -> Result<(), String> {
    let save = "Could not save the icon in Yapfast’s data folder.";
    std::fs::create_dir_all(root).map_err(|_| save)?;
    let mut file = tempfile::NamedTempFile::new_in(root).map_err(|_| save)?;
    file.write_all(png).map_err(|_| save)?;
    file.persist(root.join(filename(target)))
        .map_err(|_| save)?;
    Ok(())
}

#[cfg_attr(
    not(any(target_os = "linux", windows, test)),
    allow(
        dead_code,
        reason = "this platform validates artwork without drawing a tray icon"
    )
)]
pub enum Artwork {
    Default,
    Theme(&'static Theme),
    Custom(RgbaImage),
}

impl Artwork {
    pub fn load(root: &Path, target: IconTarget, choice: &IconChoice) -> Self {
        match choice {
            IconChoice::Default => Self::Default,
            IconChoice::Theme(id) => {
                theme::find(id).map_or(Self::Default, |preset| Self::Theme(&preset.theme))
            }
            IconChoice::Custom => {
                let path = root.join(filename(target));
                let result = ImageReader::open(path).ok().and_then(|mut reader| {
                    let mut limits = image::Limits::default();
                    limits.max_image_width = Some(ICON_SIZE);
                    limits.max_image_height = Some(ICON_SIZE);
                    reader.limits(limits);
                    reader.decode().ok()
                });
                result.map_or(Self::Default, |image| Self::Custom(image.into_rgba8()))
            }
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    pub fn window(&self, size: u32) -> Option<Rgba> {
        let svg = include_str!("../assets/icons/app/icon.svg");
        match self {
            Self::Default => rasterize(svg.as_bytes(), size),
            Self::Theme(theme) => {
                let svg = svg
                    .replace("#ffbf47", &format!("#{:06x}", theme.accent.rgb_part()))
                    .replace("#1d1607", &format!("#{:06x}", theme.on_accent.rgb_part()));
                rasterize(svg.as_bytes(), size)
            }
            Self::Custom(image) => Some(rgba(scale(image, size))),
        }
    }

    #[cfg(any(target_os = "linux", windows))]
    pub fn tray_voice(
        &self,
        size: u32,
        unread: bool,
        voice: yapfast_iced::TrayVoice,
    ) -> Option<Rgba> {
        use yapfast_iced::TrayVoice;
        let svg = match voice {
            TrayVoice::Disconnected => return self.tray(size, unread),
            TrayVoice::Idle => {
                return rasterize(
                    br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
                        <circle cx="12" cy="12" r="9.5" fill="#43b581" fill-opacity="0.15" stroke="#43b581" stroke-opacity="0.8" stroke-width="1.5"/>
                    </svg>"##,
                    size,
                );
            }
            TrayVoice::Speaking => {
                return rasterize(
                    br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
                        <circle cx="12" cy="12" r="10.25" fill="#43b581"/>
                    </svg>"##,
                    size,
                );
            }
            TrayVoice::Muted => include_str!("../assets/icons/ui/mic-off.svg"),
            TrayVoice::Deafened => include_str!("../assets/icons/ui/headphone-off.svg"),
        };
        // The existing symbols cut a transparent gap around the diagonal.
        // Color the slash red and the symbol white for the system tray.
        let svg = svg
            .replace(
                r#"stroke="currentColor" stroke-linecap="round" stroke-width="2""#,
                r##"stroke="#f0545e" stroke-linecap="round" stroke-width="2""##,
            )
            .replace("currentColor", "#fff");
        rasterize(svg.as_bytes(), size)
    }

    #[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
    pub fn tray(&self, size: u32, unread: bool) -> Option<Rgba> {
        let accent = match self {
            Self::Default => 0xffbf47,
            Self::Theme(theme) => theme.accent.rgb_part(),
            Self::Custom(image) => {
                let mut pixels = scale(image, size);
                if unread {
                    let badge = rasterize(
                        br##"<svg xmlns="http://www.w3.org/2000/svg" width="78" height="78">
                            <circle cx="61" cy="61" r="16" fill="#202126"/>
                            <circle cx="61" cy="61" r="12" fill="#f0545e"/>
                        </svg>"##,
                        size,
                    )?;
                    let badge = RgbaImage::from_raw(badge.width, badge.height, badge.pixels)?;
                    imageops::overlay(&mut pixels, &badge, 0, 0);
                }
                return Some(rgba(pixels));
            }
        };
        let mut svg = include_str!("../assets/icons/ui/logo.svg").replacen(
            r##"fill="#fff" mask"##,
            &format!("fill=\"#{accent:06x}\" mask"),
            1,
        );
        if unread {
            svg = svg
                .replacen("</mask>", r#"<circle cx="74" cy="74" r="21" /></mask>"#, 1)
                .replacen(
                    "</svg>",
                    r##"<circle cx="74" cy="74" r="15" fill="#f0545e" /></svg>"##,
                    1,
                );
        }
        rasterize(svg.as_bytes(), size)
    }
}

#[cfg(target_os = "macos")]
impl Rgba {
    pub fn png(&self) -> image::ImageResult<Vec<u8>> {
        use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};

        let mut png = Vec::new();
        PngEncoder::new(&mut png).write_image(
            &self.pixels,
            self.width,
            self.height,
            ExtendedColorType::Rgba8,
        )?;
        Ok(png)
    }
}

#[cfg(target_os = "macos")]
pub fn set_application(artwork: &Artwork) {
    unsafe extern "C" {
        fn yapfast_set_application_icon(png: *const u8, len: usize);
    }
    if let Some(icon) = artwork.window(256)
        && let Ok(png) = icon.png()
    {
        // SAFETY: AppKit copies the PNG during this call on the event loop.
        unsafe { yapfast_set_application_icon(png.as_ptr(), png.len()) };
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
fn scale(image: &RgbaImage, size: u32) -> RgbaImage {
    imageops::resize(image, size, size, imageops::FilterType::Lanczos3)
}

#[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
fn rgba(image: RgbaImage) -> Rgba {
    let (width, height) = image.dimensions();
    Rgba {
        width,
        height,
        pixels: image.into_raw(),
    }
}

/// The unread count as Windows lays it over the taskbar's icon: a red circle
/// 14 of the 16 pixels Windows gives it across, as Discord's. Discord's
/// comes out of a larger picture, which leaves its edges and its digit
/// crisper than drawing it this small does, so this one is drawn large and
/// brought down as that is.
#[cfg(any(windows, test))]
fn badge(size: u32, count: u8) -> Option<Rgba> {
    // The outlines of 1 to 9 and "9+" in Fira Sans Medium (SIL Open Font
    // License), placed in the 16 pixels.
    #[rustfmt::skip]
    const COUNTS: [&str; 10] = [
        "M9.79 4.51V12.1H8.35V5.97L6.65 6.99L6.01 6.02L8.5 4.51Z",
        "M10.3 6.51Q10.3 7.15 10.02 7.74Q9.74 8.34 9.09 9.06Q8.45 9.78 7.19 10.96H10.47L10.31 12.1H5.55V11.04Q7 9.58 7.63 8.87Q8.26 8.17 8.53 7.66Q8.8 7.16 8.8 6.62Q8.8 6.1 8.5 5.81Q8.2 5.52 7.7 5.52Q7.25 5.52 6.92 5.7Q6.58 5.89 6.22 6.32L5.33 5.62Q6.3 4.38 7.81 4.38Q8.58 4.38 9.15 4.66Q9.71 4.94 10 5.43Q10.3 5.91 10.3 6.51Z",
        "M10.28 6.31Q10.28 6.99 9.88 7.45Q9.48 7.91 8.79 8.09Q9.55 8.16 10.04 8.63Q10.53 9.1 10.53 9.94Q10.53 10.59 10.19 11.12Q9.86 11.65 9.23 11.96Q8.61 12.27 7.75 12.27Q6.18 12.27 5.27 11.18L6.08 10.41Q6.47 10.79 6.84 10.97Q7.22 11.14 7.67 11.14Q8.29 11.14 8.66 10.8Q9.03 10.45 9.03 9.87Q9.03 9.21 8.68 8.93Q8.33 8.65 7.65 8.65H7.05L7.22 7.63H7.63Q8.18 7.63 8.52 7.32Q8.86 7.02 8.86 6.48Q8.86 6.01 8.55 5.75Q8.24 5.48 7.73 5.48Q7.29 5.48 6.92 5.65Q6.56 5.81 6.19 6.15L5.45 5.35Q6.49 4.38 7.85 4.38Q8.62 4.38 9.17 4.64Q9.72 4.9 10 5.34Q10.28 5.78 10.28 6.31Z",
        "M10.7 9.26V10.36H9.78V12.1H8.35V10.36H5.1V9.37L7.33 4.37L8.57 4.83L6.61 9.26H8.37L8.51 7.35H9.78V9.26Z",
        "M10.04 5.59H7.18V7.47Q7.75 7.19 8.34 7.19Q8.97 7.19 9.48 7.48Q9.98 7.77 10.25 8.32Q10.53 8.88 10.53 9.63Q10.53 10.41 10.18 11.01Q9.83 11.6 9.18 11.94Q8.53 12.27 7.68 12.27Q6.92 12.27 6.33 11.99Q5.74 11.72 5.27 11.2L6.1 10.43Q6.76 11.15 7.64 11.15Q8.29 11.15 8.66 10.76Q9.03 10.36 9.03 9.63Q9.03 8.22 7.8 8.22Q7.54 8.22 7.31 8.28Q7.09 8.35 6.81 8.48H5.78V4.51H10.21Z",
        "M10.59 9.52Q10.59 10.31 10.26 10.93Q9.93 11.56 9.33 11.91Q8.74 12.27 7.97 12.27Q6.56 12.27 5.89 11.29Q5.21 10.31 5.21 8.59Q5.21 7.33 5.59 6.38Q5.97 5.43 6.68 4.9Q7.39 4.38 8.35 4.38Q9.29 4.38 10.02 4.86L9.48 5.75Q8.95 5.45 8.37 5.45Q7.64 5.45 7.21 6.1Q6.77 6.75 6.71 7.88Q7.41 7.05 8.43 7.05Q9.03 7.05 9.53 7.34Q10.02 7.63 10.31 8.18Q10.59 8.74 10.59 9.52ZM9.12 9.54Q9.12 8.76 8.86 8.43Q8.59 8.1 8.08 8.1Q7.69 8.1 7.34 8.31Q7 8.52 6.72 8.88Q6.75 10.11 7.04 10.65Q7.33 11.2 7.97 11.2Q8.54 11.2 8.83 10.75Q9.12 10.31 9.12 9.54Z",
        "M10.27 4.51V5.53L7.43 12.25L6.1 11.82L8.76 5.63H5.53V4.51Z",
        "M10.71 10.06Q10.71 10.68 10.36 11.18Q10 11.68 9.36 11.98Q8.72 12.27 7.87 12.27Q7.02 12.27 6.4 11.98Q5.77 11.69 5.43 11.2Q5.09 10.7 5.09 10.08Q5.09 8.78 6.55 8.17Q5.4 7.55 5.4 6.37Q5.4 5.78 5.73 5.32Q6.07 4.86 6.64 4.62Q7.22 4.38 7.9 4.38Q8.59 4.38 9.16 4.6Q9.73 4.83 10.07 5.27Q10.4 5.71 10.4 6.32Q10.4 7.39 9.14 8.03Q10.71 8.73 10.71 10.06ZM6.81 6.4Q6.81 6.85 7.08 7.11Q7.35 7.38 7.96 7.59L8.17 7.67Q8.62 7.4 8.8 7.1Q8.99 6.8 8.99 6.39Q8.99 5.92 8.71 5.66Q8.42 5.39 7.9 5.39Q7.39 5.39 7.1 5.65Q6.81 5.91 6.81 6.4ZM9.23 10.06Q9.23 9.54 8.92 9.24Q8.62 8.94 7.83 8.66L7.48 8.54Q6.56 9.02 6.56 10.04Q6.56 10.58 6.92 10.89Q7.29 11.2 7.9 11.2Q8.53 11.2 8.88 10.88Q9.23 10.57 9.23 10.06Z",
        "M10.57 7.32Q10.57 8.87 10.11 9.85Q9.64 10.84 8.67 11.42Q7.71 12.01 6.11 12.38L5.81 11.36Q7.31 10.96 8.09 10.34Q8.87 9.71 9.01 8.63Q8.39 9.42 7.38 9.42Q6.79 9.42 6.29 9.12Q5.8 8.82 5.51 8.26Q5.23 7.69 5.23 6.95Q5.23 6.17 5.58 5.59Q5.93 5.01 6.54 4.69Q7.15 4.38 7.89 4.38Q9.19 4.38 9.88 5.17Q10.57 5.97 10.57 7.32ZM9.08 7.59Q9.09 6.43 8.82 5.94Q8.54 5.45 7.89 5.45Q7.32 5.45 7 5.83Q6.68 6.22 6.68 6.93Q6.68 7.67 6.98 8.02Q7.29 8.37 7.77 8.37Q8.55 8.37 9.08 7.59Z",
        "M7.85 7.49Q7.85 8.82 7.45 9.67Q7.05 10.51 6.22 11.02Q5.38 11.52 4.01 11.84L3.75 10.96Q5.04 10.62 5.71 10.08Q6.38 9.55 6.51 8.61Q5.97 9.29 5.1 9.29Q4.59 9.29 4.17 9.04Q3.74 8.78 3.5 8.29Q3.25 7.81 3.25 7.17Q3.25 6.5 3.55 6Q3.86 5.5 4.38 5.23Q4.9 4.96 5.54 4.96Q6.66 4.96 7.25 5.64Q7.85 6.33 7.85 7.49ZM6.57 7.72Q6.58 6.72 6.34 6.3Q6.1 5.88 5.54 5.88Q5.05 5.88 4.78 6.21Q4.5 6.54 4.5 7.15Q4.5 7.79 4.76 8.09Q5.02 8.39 5.44 8.39Q6.11 8.39 6.57 7.72ZM11.29 6.41V7.9H12.75V8.88H11.29V10.36H10.22V8.88H8.77V7.9H10.22V6.41Z",
    ];
    // Times the size it's drawn at first.
    const LARGE: u32 = 8;
    let digit = COUNTS[usize::from(count.clamp(1, 10) - 1)];
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="7" fill="#ee5757"/><path d="{digit}" fill="#fff"/></svg>"##
    );
    let large = rasterize(svg.as_bytes(), size * LARGE)?;
    // Colours weigh by their opacity on the way down, or the circle's edge
    // would take in the black of what is clear.
    let weighed = image::Rgba32FImage::from_fn(large.width, large.height, |x, y| {
        let at = ((y * large.width + x) * 4) as usize;
        let [red, green, blue, alpha] =
            std::array::from_fn(|channel| f32::from(large.pixels[at + channel]) / 255.0);
        image::Rgba([red * alpha, green * alpha, blue * alpha, alpha])
    });
    let small = imageops::resize(&weighed, size, size, imageops::FilterType::Lanczos3);
    let pixels = small
        .pixels()
        .flat_map(|image::Rgba([red, green, blue, alpha])| {
            let alpha = alpha.clamp(0.0, 1.0);
            let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
            let shown = |colour: &f32| {
                if alpha > 0.0 { byte(colour / alpha) } else { 0 }
            };
            [shown(red), shown(green), shown(blue), byte(alpha)]
        })
        .collect();
    Some(Rgba {
        width: size,
        height: size,
        pixels,
    })
}

/// An SVG drawn `size` pixels across its wider side, with resvg.
#[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
pub fn rasterize(svg: &[u8], size: u32) -> Option<Rgba> {
    use resvg::{tiny_skia, usvg};
    let mut resolvers = usvg::Resolvers::default();
    // Imported icons must be self-contained and may not read other files.
    resolvers.image_href.resolve_string = Box::new(|_, _, _| None);
    let tree = usvg::Tree::from_str(
        std::str::from_utf8(svg).ok()?,
        &usvg::Options::default(),
        &resolvers,
    )
    .ok()?;
    let view = tree.size();
    let scale = size as f32 / view.width().max(view.height());
    if !scale.is_finite() {
        return None;
    }
    let width = (view.width() * scale).round().max(1.0) as u32;
    let height = (view.height() * scale).round().max(1.0) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let pixels = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let pixel = pixel.demultiply();
            [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
        })
        .collect();
    Some(Rgba {
        width,
        height,
        pixels,
    })
}

/// The icon in packaging/windows/yapfast.rc.
#[cfg(windows)]
const RESOURCE: u16 = 1;

#[cfg(windows)]
pub(crate) struct NativeIcon(pub windows_sys::Win32::UI::WindowsAndMessaging::HICON);

#[cfg(windows)]
impl NativeIcon {
    pub fn from_rgba(mut image: Rgba) -> Option<Self> {
        use windows_sys::Win32::{
            System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::CreateIcon,
        };
        for pixel in image.pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        // Rows of the 1-bit mask are padded to 16 bits.
        let mask = vec![0u8; image.width.div_ceil(16) as usize * 2 * image.height as usize];
        // SAFETY: both buffers hold the requested number of rows and live across the call.
        let handle = unsafe {
            CreateIcon(
                GetModuleHandleW(std::ptr::null()),
                image.width as i32,
                image.height as i32,
                1,
                32,
                mask.as_ptr(),
                image.pixels.as_ptr(),
            )
        };
        (!handle.is_null()).then(|| Self(handle))
    }

    fn from_resource(size: i32) -> Option<Self> {
        use windows_sys::Win32::{
            System::LibraryLoader::GetModuleHandleW,
            UI::WindowsAndMessaging::{IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW},
        };
        // SAFETY: RESOURCE identifies the icon in this executable's resource table.
        let handle = unsafe {
            LoadImageW(
                GetModuleHandleW(std::ptr::null()),
                RESOURCE as usize as *const u16,
                IMAGE_ICON,
                size,
                size,
                LR_DEFAULTCOLOR,
            )
        };
        (!handle.is_null()).then(|| Self(handle))
    }
}

#[cfg(windows)]
impl Drop for NativeIcon {
    fn drop(&mut self) {
        // SAFETY: this icon is owned here and no longer in use.
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon(self.0) };
    }
}

/// What a window shows: its icons, and the count laid over the taskbar's.
#[cfg(windows)]
struct WindowIcons {
    small: NativeIcon,
    big: NativeIcon,
    unread: u8,
}
#[cfg(windows)]
const ICON_PROPERTY: windows_sys::core::PCWSTR = windows_sys::w!("YapfastWindowIcons");

/// Gives the running window its own icons at the Windows title bar and
/// taskbar sizes. The window owns both until they are replaced or it closes.
#[cfg(windows)]
pub fn set_on(window: windows_sys::Win32::Foundation::HWND, artwork: Artwork, unread: u8) {
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                GWL_STYLE, GetPropW, GetSystemMetrics, GetWindowLongW, ICON_BIG, ICON_SMALL,
                RemovePropW, SM_CXICON, SM_CXSMICON, SendMessageW, SetPropW, WM_DESTROY,
                WM_NCCALCSIZE, WM_NCDESTROY, WM_SETICON, WS_CAPTION,
            },
        },
    };

    const SUBCLASS_ID: usize = 0;

    unsafe extern "system" fn dispose(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        id: usize,
        _: usize,
    ) -> LRESULT {
        // SAFETY: the subclass runs on the window's thread. On destruction
        // its property owns the box installed by set_on.
        unsafe {
            // winit keeps a maximized window without the desktop's frame to
            // the monitor's work area, and still does once it's full screen,
            // which left the taskbar's strip black. Only full screen takes
            // the caption's style away: all of that window is content.
            if message == WM_NCCALCSIZE
                && wparam != 0
                && GetWindowLongW(window, GWL_STYLE) as u32 & WS_CAPTION == 0
            {
                return 0;
            }
            // The button is new: the window just showed, or Explorer started
            // again. Nothing laid over the last one is on it.
            if message == crate::taskbar_identity::button_created() {
                let icons = GetPropW(window, ICON_PROPERTY).cast::<WindowIcons>();
                if let Some(icons) = icons.as_ref() {
                    lay_count(window, icons.unread);
                }
            }
            if message == WM_DESTROY {
                crate::taskbar_identity::clear(window);
            }
            if message == WM_NCDESTROY {
                RemoveWindowSubclass(window, Some(dispose), id);
                let icons = RemovePropW(window, ICON_PROPERTY).cast::<WindowIcons>();
                let result = DefSubclassProc(window, message, wparam, lparam);
                if !icons.is_null() {
                    drop(Box::from_raw(icons));
                }
                return result;
            }
            DefSubclassProc(window, message, wparam, lparam)
        }
    }

    let load = |metric| {
        // SAFETY: the metric has no pointer arguments and is a system icon size.
        let size = unsafe { GetSystemMetrics(metric) }.clamp(16, ICON_SIZE as i32);
        if matches!(&artwork, Artwork::Default)
            && let Some(icon) = NativeIcon::from_resource(size)
        {
            return Some(icon);
        }
        NativeIcon::from_rgba(artwork.window(size as u32)?)
    };
    let (Some(small), Some(big)) = (load(SM_CXSMICON), load(SM_CXICON)) else {
        return;
    };
    let (small_handle, big_handle) = (small.0, big.0);
    let icons = Box::into_raw(Box::new(WindowIcons { small, big, unread }));
    // SAFETY: the caller owns the live window on this thread. The subclass
    // releases its icon property on destruction. Only the previous box can
    // be released after replacing the icons.
    unsafe {
        let previous = GetPropW(window, ICON_PROPERTY).cast::<WindowIcons>();
        if SetWindowSubclass(window, Some(dispose), SUBCLASS_ID, 0) == 0
            || SetPropW(window, ICON_PROPERTY, icons.cast()) == 0
        {
            drop(Box::from_raw(icons));
            return;
        }
        SendMessageW(
            window,
            WM_SETICON,
            ICON_SMALL as usize,
            small_handle as isize,
        );
        SendMessageW(window, WM_SETICON, ICON_BIG as usize, big_handle as isize);
        lay_count(window, unread);
        if !previous.is_null() {
            drop(Box::from_raw(previous));
        }
    }
}

/// Changes the count over the window's taskbar icon; 0 takes it away.
#[cfg(windows)]
pub fn set_taskbar(window: windows_sys::Win32::Foundation::HWND, unread: u8) {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetPropW;

    // SAFETY: calls for this window run on its owning thread, one at a time.
    // Its icon property, when present, is the box installed by set_on.
    if let Some(icons) = unsafe {
        GetPropW(window, ICON_PROPERTY)
            .cast::<WindowIcons>()
            .as_mut()
    } {
        icons.unread = unread;
        lay_count(window, unread);
    }
}

/// Windows lays the count over the corner of the taskbar's icon and past its
/// edge, as it does Discord's, so the icon under it stays whole.
#[cfg(windows)]
fn lay_count(window: windows_sys::Win32::Foundation::HWND, unread: u8) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};

    let icon = (unread > 0)
        .then(|| {
            // SAFETY: the metric has no pointer arguments.
            let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, ICON_SIZE as i32) as u32;
            NativeIcon::from_rgba(badge(size, unread)?)
        })
        .flatten();
    // The taskbar copies the icon, which goes after the call.
    crate::taskbar_identity::overlay(window, icon.as_ref().map(|icon| icon.0), unread);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_supported_icon_formats() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let green = image::Rgba([40, 180, 60, 255]);
        for extension in ["png", "jpg", "jpeg", "ico", "webp", "svg"] {
            let source = root.join(format!("source.{extension}"));
            if extension == "svg" {
                std::fs::write(&source, br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 32"><rect width="64" height="32" fill="#28b43c"/></svg>"##).unwrap();
            } else if matches!(extension, "jpg" | "jpeg") {
                image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
                    64,
                    32,
                    image::Rgb([40, 180, 60]),
                ))
                .save(&source)
                .unwrap();
            } else {
                RgbaImage::from_pixel(64, 32, green).save(&source).unwrap();
            }
            let png = prepare(&source).unwrap_or_else(|error| panic!("{extension}: {error}"));
            let image = image::load_from_memory_with_format(&png, ImageFormat::Png)
                .unwrap()
                .into_rgba8();
            assert_eq!(image.dimensions(), (ICON_SIZE, ICON_SIZE), "{extension}");
            let center = image.get_pixel(128, 128);
            assert!(
                center
                    .0
                    .iter()
                    .zip(green.0)
                    .all(|(a, b)| a.abs_diff(b) <= 3),
                "{extension}"
            );
            assert_eq!(image.get_pixel(128, 0)[3], 0, "{extension}");
        }
        let invalid = root.join("invalid.svg");
        std::fs::write(&invalid, b"not an image").unwrap();
        assert!(prepare(&invalid).is_err());
    }

    #[test]
    fn an_svg_that_draws_nothing_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let linked = root.join("linked.svg");
        std::fs::write(&linked, br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><rect width="8" height="8" fill="#28b43c"/></svg>"##).unwrap();
        let source = root.join("source.svg");
        std::fs::write(
            &source,
            format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><image href="{}" width="8" height="8"/><text y="8">A</text></svg>"#,
                linked.display()
            ),
        )
        .unwrap();
        assert!(
            prepare(&source)
                .unwrap_err()
                .starts_with("Choose an SVG drawn")
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_window_icon_is_drawn_square() {
        let icon = Artwork::Default.window(64).unwrap();
        assert_eq!((icon.width, icon.height), (64, 64));
        assert!(
            icon.pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] == 255)
        );
    }

    #[test]
    fn a_custom_icon_is_kept_independently_and_the_tray_badges_it() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let source = root.join("source.png");
        let green = image::Rgba([40, 180, 60, 255]);
        RgbaImage::from_pixel(64, 32, green).save(&source).unwrap();
        let prepared = prepare(&source).unwrap();
        save(root, IconTarget::Tray, &prepared).unwrap();
        std::fs::remove_file(source).unwrap();

        let artwork = Artwork::load(root, IconTarget::Tray, &IconChoice::Custom);
        let Artwork::Custom(image) = &artwork else {
            panic!("the saved tray icon should survive removal of its source");
        };
        assert_eq!(image.dimensions(), (ICON_SIZE, ICON_SIZE));
        assert_eq!(image.get_pixel(128, 128), &green);
        assert_eq!(image.get_pixel(128, 0)[3], 0);
        assert!(matches!(
            Artwork::load(root, IconTarget::Application, &IconChoice::Custom),
            Artwork::Default
        ));

        let red = |pixel: &[u8]| pixel == [0xf0, 0x54, 0x5e, 255];
        assert!(
            !artwork
                .tray(32, false)
                .unwrap()
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| red(pixel))
        );
        assert!(
            artwork
                .tray(32, true)
                .unwrap()
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| red(pixel))
        );
    }

    #[test]
    fn a_count_is_a_white_number_on_a_whole_red_circle() {
        for count in [1, 9, 10] {
            let shown = badge(64, count).unwrap();
            assert_eq!((shown.width, shown.height), (64, 64));
            let at = |x: usize, y: usize| shown.pixels.as_chunks::<4>().0[y * 64 + x];
            for past in [(0, 0), (32, 1), (1, 32), (62, 32), (32, 62)] {
                assert!(at(past.0, past.1)[3] < 8, "nothing past the circle");
            }
            for inside in [(32, 7), (7, 32), (56, 32), (32, 56)] {
                let [red, green, blue, alpha] = at(inside.0, inside.1);
                assert!(red > 0xe0 && green < 0x70 && blue < 0x70 && alpha == 255);
            }
            assert!(shown.pixels.as_chunks::<4>().0.contains(&[255; 4]));
        }
        assert_ne!(badge(16, 9).unwrap().pixels, badge(16, 10).unwrap().pixels);
    }

    /// Discord's own 5 on a taskbar, by the green of its pixels: 14 by 14
    /// less the corners, where the taskbar shows through.
    #[test]
    fn the_count_is_as_crisp_as_discords() {
        const DISCORDS: [[u8; 10]; 10] = [
            [0x57, 0x53, 0x4d, 0x4b, 0x4b, 0x4a, 0x51, 0x57, 0x5d, 0x46],
            [0x58, 0x54, 0x60, 0xa4, 0xb0, 0xb0, 0xb0, 0x6c, 0x52, 0x58],
            [0x56, 0x50, 0x74, 0xff, 0xdc, 0xd2, 0xd6, 0x7c, 0x4f, 0x56],
            [0x58, 0x4e, 0x7d, 0xe9, 0x54, 0x41, 0x49, 0x55, 0x57, 0x56],
            [0x58, 0x4e, 0x89, 0xff, 0xc9, 0xc5, 0x87, 0x53, 0x58, 0x56],
            [0x58, 0x52, 0x74, 0xc2, 0xb2, 0xcc, 0xfd, 0x82, 0x50, 0x57],
            [0x57, 0x58, 0x4e, 0x46, 0x46, 0x49, 0xe6, 0xb4, 0x4b, 0x59],
            [0x57, 0x52, 0x81, 0x8a, 0x65, 0x86, 0xfb, 0x96, 0x4c, 0x57],
            [0x5a, 0x4f, 0xa3, 0xf7, 0xec, 0xf5, 0xbe, 0x59, 0x55, 0x58],
            [0x5d, 0x57, 0x54, 0x6a, 0x7e, 0x6d, 0x51, 0x53, 0x57, 0x5d],
        ];
        let mine = badge(16, 5).unwrap();
        let mut off = 0;
        for (y, row) in DISCORDS.iter().enumerate() {
            for (x, theirs) in row.iter().enumerate() {
                let at = ((y + 3) * 16 + x + 3) * 4 + 1;
                off += u32::from(mine.pixels[at].abs_diff(*theirs));
            }
        }
        assert!(off / 100 <= 10, "{} of 255 off on average", off / 100);
    }
}
