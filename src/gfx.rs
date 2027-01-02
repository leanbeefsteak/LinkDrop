//! A thin layer over Direct2D and DirectWrite, the drawing tools built into Windows.

use std::{mem::ManuallyDrop, rc::Rc};
use windows::Win32::Graphics::Imaging::*;
use windows::{
    Win32::{
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::{Interface, Result, w},
};
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy)]
pub struct Colour {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

pub const WHITE: Colour = Colour::rgb(0xffffff);
pub const BLACK: Colour = Colour::rgb(0);

impl Colour {
    pub const fn rgb(c: u32) -> Self {
        Self { r: (c >> 16 & 255) as f32 / 255.0, g: (c >> 8 & 255) as f32 / 255.0, b: (c & 255) as f32 / 255.0, a: 1.0 }
    }
    pub const fn alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }
    pub fn darker(self, amount: f32) -> Self {
        let k = 1.0 / (1.0 + amount);
        Self { r: self.r * k, g: self.g * k, b: self.b * k, ..self }
    }
    pub fn brighter(self, amount: f32) -> Self {
        let k = 1.0 / (1.0 + amount);
        let up = |v: f32| 1.0 - k * (1.0 - v);
        Self { r: up(self.r), g: up(self.g), b: up(self.b), ..self }
    }
    fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.r, g: self.g, b: self.b, a: self.a }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn around(c: (f32, f32), w: f32, h: f32) -> Self {
        Self::new(c.0 - w / 2.0, c.1 - h / 2.0, w, h)
    }
    pub fn right(self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
    pub fn centre(self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn grow(self, by: f32) -> Self {
        Self::new(self.x - by, self.y - by, self.w + 2.0 * by, self.h + 2.0 * by)
    }
    pub fn moved(self, x: f32, y: f32) -> Self {
        Self::new(self.x + x, self.y + y, self.w, self.h)
    }
    pub fn contains(self, (x, y): (f32, f32)) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    fn d2d(self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.right(), bottom: self.bottom() }
    }
}

pub enum Fill {
    Solid(Colour),
    Linear((f32, f32), Colour, (f32, f32), Colour),
    /// Centre, colour there, radius, colour at the edge
    Radial((f32, f32), Colour, f32, Colour),
}

impl From<Colour> for Fill {
    fn from(c: Colour) -> Self {
        Fill::Solid(c)
    }
}

/// The parts that don't depend on what is being drawn to.
pub struct Factories {
    pub d2d: ID2D1Factory1,
    dwrite: IDWriteFactory,
    pub wic: IWICImagingFactory,
    round_ends: ID2D1StrokeStyle,
}

impl Factories {
    /// COM must be running on this thread, which it is in every DAW's window thread.
    pub fn new() -> Result<Self> {
        unsafe {
            let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let round_ends = d2d.cast::<ID2D1Factory>()?.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    ..Default::default()
                },
                None,
            )?;
            Ok(Self {
                d2d,
                dwrite,
                wic: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?,
                round_ends,
            })
        }
    }

    pub fn rounded(&self, r: Rect, corner: f32) -> Result<ID2D1Geometry> {
        let shape = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: corner, radiusY: corner };
        unsafe { self.d2d.CreateRoundedRectangleGeometry(&shape)?.cast() }
    }

    pub fn ellipse(&self, r: Rect) -> Result<ID2D1Geometry> {
        self.rounded(r, r.w / 2.0)
    }

    /// Straight lines through the points of each part
    pub fn lines(&self, parts: &[&[(f32, f32)]], closed: bool) -> Result<ID2D1Geometry> {
        unsafe {
            let path = self.d2d.cast::<ID2D1Factory>()?.CreatePathGeometry()?;
            let sink = path.Open()?;
            for part in parts {
                let points: Vec<_> = part.iter().map(|&(x, y)| Vector2 { X: x, Y: y }).collect();
                sink.BeginFigure(points[0], D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLines(&points[1..]);
                sink.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            }
            sink.Close()?;
            path.cast()
        }
    }
}

pub enum Align {
    /// Left, up to this many lines, sitting on the bottom of the box
    Bottom(u32),
    Left,
    Centre,
}

pub struct Font {
    pub height: f32,
    pub semibold: bool,
}

pub const fn font(height: f32) -> Font {
    Font { height, semibold: false }
}

pub const fn semibold(height: f32) -> Font {
    Font { height, semibold: true }
}

pub struct Canvas {
    pub f: Rc<Factories>,
    pub dc: ID2D1DeviceContext,
    /// Records shapes to blur, because `dc` can't change target while it's clipped
    side: ID2D1DeviceContext,
}

impl Canvas {
    pub fn new(f: Rc<Factories>, target: &ID2D1RenderTarget) -> Result<Self> {
        unsafe {
            let dc: ID2D1DeviceContext = target.cast()?;
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let side = dc.GetDevice()?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            Ok(Self { f, dc, side })
        }
    }

    fn brush(&self, fill: &Fill) -> Result<ID2D1Brush> {
        let v = |p: (f32, f32)| Vector2 { X: p.0, Y: p.1 };
        let stops = |a: Colour, b: Colour| unsafe {
            self.dc.cast::<ID2D1RenderTarget>()?.CreateGradientStopCollection(
                &[
                    D2D1_GRADIENT_STOP { position: 0.0, color: a.d2d() },
                    D2D1_GRADIENT_STOP { position: 1.0, color: b.d2d() },
                ],
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )
        };
        unsafe {
            match *fill {
                Fill::Solid(c) => self.dc.CreateSolidColorBrush(&c.d2d(), None)?.cast(),
                Fill::Linear(from, a, to, b) => self
                    .dc
                    .CreateLinearGradientBrush(
                        &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v(from), endPoint: v(to) },
                        None,
                        &stops(a, b)?,
                    )?
                    .cast(),
                Fill::Radial(centre, a, radius, b) => self
                    .dc
                    .CreateRadialGradientBrush(
                        &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                            center: v(centre),
                            gradientOriginOffset: v((0.0, 0.0)),
                            radiusX: radius,
                            radiusY: radius,
                        },
                        None,
                        &stops(a, b)?,
                    )?
                    .cast(),
            }
        }
    }

    pub fn rect(&self, r: Rect, fill: impl Into<Fill>) -> Result<()> {
        unsafe { self.dc.FillRectangle(&r.d2d(), &self.brush(&fill.into())?) };
        Ok(())
    }

    pub fn fill(&self, shape: &ID2D1Geometry, fill: impl Into<Fill>) -> Result<()> {
        unsafe { self.dc.FillGeometry(shape, &self.brush(&fill.into())?, None) };
        Ok(())
    }

    /// From `top` at the shape's highest point to `bottom` at its lowest
    pub fn fill_vertical(&self, shape: &ID2D1Geometry, top: Colour, bottom: Colour) -> Result<()> {
        let b = unsafe { shape.GetBounds(None)? };
        self.fill(shape, Fill::Linear((0.0, b.top), top, (0.0, b.bottom), bottom))
    }

    pub fn stroke(&self, shape: &ID2D1Geometry, width: f32, colour: Colour) -> Result<()> {
        unsafe { self.dc.DrawGeometry(shape, &self.brush(&colour.into())?, width, None) };
        Ok(())
    }

    pub fn stroke_round(&self, shape: &ID2D1Geometry, width: f32, colour: Colour) -> Result<()> {
        unsafe { self.dc.DrawGeometry(shape, &self.brush(&colour.into())?, width, &self.f.round_ends) };
        Ok(())
    }

    pub fn line(&self, a: (f32, f32), b: (f32, f32), width: f32, colour: Colour) -> Result<()> {
        let v = |p: (f32, f32)| Vector2 { X: p.0, Y: p.1 };
        unsafe { self.dc.DrawLine(v(a), v(b), &self.brush(&colour.into())?, width, None) };
        Ok(())
    }

    /// Draws moved by this much
    pub fn moved(&self, x: f32, y: f32, draw: impl FnOnce() -> Result<()>) -> Result<()> {
        unsafe {
            self.dc.SetTransform(&Matrix3x2::translation(x, y));
            let drawn = draw();
            self.dc.SetTransform(&Matrix3x2::identity());
            drawn
        }
    }

    /// Draws only inside a shape
    pub fn inside(&self, shape: &ID2D1Geometry, draw: impl FnOnce() -> Result<()>) -> Result<()> {
        let everything = f32::MAX / 4.0;
        let mut layer = D2D1_LAYER_PARAMETERS1 {
            contentBounds: D2D_RECT_F { left: -everything, top: -everything, right: everything, bottom: everything },
            geometricMask: ManuallyDrop::new(Some(shape.clone())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        unsafe {
            self.dc.PushLayer(&layer, None);
            ManuallyDrop::drop(&mut layer.geometricMask);
            let drawn = draw();
            self.dc.PopLayer();
            drawn
        }
    }

    pub fn inside_rect(&self, r: Rect, draw: impl FnOnce() -> Result<()>) -> Result<()> {
        unsafe {
            self.dc.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
            let drawn = draw();
            self.dc.PopAxisAlignedClip();
            drawn
        }
    }

    pub fn shadow(&self, shape: &ID2D1Geometry, colour: Colour, radius: f32, offset: f32) -> Result<()> {
        unsafe {
            let picture = self.side.CreateCommandList()?;
            self.side.SetTarget(&picture);
            self.side.BeginDraw();
            self.side.FillGeometry(shape, &self.side.CreateSolidColorBrush(&BLACK.d2d(), None)?, None);
            self.side.EndDraw(None, None)?;
            self.side.SetTarget(None);
            picture.Close()?;

            let blur = self.dc.CreateEffect(&CLSID_D2D1Shadow)?;
            blur.SetInput(0, &picture, true);
            let deviation = (radius * 4.0 / 3.0).sqrt();
            blur.SetValue(
                D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION.0 as u32,
                D2D1_PROPERTY_TYPE_FLOAT,
                &deviation.to_ne_bytes(),
            )?;
            let c: Vec<u8> = [colour.r, colour.g, colour.b, colour.a].iter().flat_map(|v| v.to_ne_bytes()).collect();
            blur.SetValue(D2D1_SHADOW_PROP_COLOR.0 as u32, D2D1_PROPERTY_TYPE_VECTOR4, &c)?;
            let at = Vector2 { X: 0.0, Y: offset };
            self.dc.DrawImage(
                &blur.GetOutput()?,
                Some(&at),
                None,
                D2D1_INTERPOLATION_MODE_LINEAR,
                D2D1_COMPOSITE_MODE_SOURCE_OVER,
            );
        }
        Ok(())
    }

    /// A shadow cast by the shape's own edge onto what's inside it
    pub fn inner_shadow(&self, shape: &ID2D1Geometry, colour: Colour, radius: f32, offset: f32) -> Result<()> {
        unsafe {
            let b = shape.GetBounds(None)?;
            let around = Rect::new(b.left, b.top, b.right - b.left, b.bottom - b.top).grow(radius * 3.0);
            let outside = self
                .f
                .d2d
                .CreateGeometryGroup(D2D1_FILL_MODE_ALTERNATE, &[Some(self.f.rounded(around, 0.0)?), Some(shape.clone())])?;
            self.inside(shape, || self.shadow(&outside.cast()?, colour, radius, offset))
        }
    }

    /// Pixels are blue, green, red, alpha, already multiplied by the alpha
    pub fn bitmap(&self, width: u32, height: u32, pixels: &[u8]) -> Result<ID2D1Bitmap> {
        assert_eq!(pixels.len(), (width * height * 4) as usize);
        let properties = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        unsafe {
            self.dc.cast::<ID2D1RenderTarget>()?.CreateBitmap(
                D2D_SIZE_U { width, height },
                Some(pixels.as_ptr().cast()),
                width * 4,
                &properties,
            )
        }
    }

    /// From a PNG or JPEG file's contents
    pub fn load(&self, file: &[u8]) -> Result<ID2D1Bitmap> {
        unsafe {
            let stream = self.f.wic.CreateStream()?;
            stream.InitializeFromMemory(file)?;
            let decoder = self.f.wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
            let converted = self.f.wic.CreateFormatConverter()?;
            converted.Initialize(
                &decoder.GetFrame(0)?,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            self.dc.CreateBitmapFromWicBitmap(&converted, None)?.cast()
        }
    }

    pub fn image(&self, image: &ID2D1Bitmap, r: Rect) {
        unsafe { self.dc.DrawBitmap(image, Some(&r.d2d()), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) };
    }

    /// Draws into a see-through picture the size of the window, to use again and again
    pub fn layer(&self, draw: impl FnOnce(&Canvas) -> Result<()>) -> Result<ID2D1Bitmap> {
        let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
        unsafe {
            let target = self.dc.CreateCompatibleRenderTarget(
                None,
                None,
                Some(&format),
                D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE,
            )?;
            let canvas = Canvas::new(self.f.clone(), &target.cast()?)?;
            target.BeginDraw();
            target.Clear(None);
            let drawn = draw(&canvas);
            target.EndDraw(None, None)?;
            drawn?;
            target.GetBitmap()
        }
    }

    pub fn show_layer(&self, layer: &ID2D1Bitmap) {
        unsafe { self.dc.DrawBitmap(layer, None, 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None) };
    }

    pub fn tile(&self, image: &ID2D1Bitmap, r: Rect) -> Result<()> {
        let repeat = D2D1_BITMAP_BRUSH_PROPERTIES {
            extendModeX: D2D1_EXTEND_MODE_WRAP,
            extendModeY: D2D1_EXTEND_MODE_WRAP,
            interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
        };
        unsafe {
            let brush = self.dc.cast::<ID2D1RenderTarget>()?.CreateBitmapBrush(image, Some(&repeat), None)?;
            self.dc.FillRectangle(&r.d2d(), &brush);
        }
        Ok(())
    }

    /// Text that doesn't fit ends in "..."
    pub fn text(&self, text: &str, r: Rect, font: Font, spacing: f32, align: Align, colour: Colour) -> Result<()> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let weight = if font.semibold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
            let format = self.f.dwrite.CreateTextFormat(
                w!("Bahnschrift"),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                font.height,
                w!(""),
            )?;
            let sign = self.f.dwrite.CreateEllipsisTrimmingSign(&format)?;
            format.SetTrimming(
                &DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() },
                &sign,
            )?;
            format.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, font.height, font.height * 0.794)?;

            let mut r = r;
            if let Align::Bottom(lines) = align {
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_FAR)?;
                let height = r.h.min(lines as f32 * font.height + 1.0);
                r = Rect::new(r.x, r.bottom() - height, r.w, height);
            } else {
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            }
            if let Align::Centre = align {
                format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            }

            let layout: IDWriteTextLayout1 = self.f.dwrite.CreateTextLayout(&wide, &format, r.w, r.h)?.cast()?;
            if spacing != 0.0 {
                layout.SetCharacterSpacing(
                    0.0,
                    spacing,
                    0.0,
                    DWRITE_TEXT_RANGE { startPosition: 0, length: wide.len() as u32 },
                )?;
            }
            let brush = self.brush(&colour.into())?;
            self.dc.cast::<ID2D1RenderTarget>()?.DrawTextLayout(
                Vector2 { X: r.x, Y: r.y },
                &layout,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
        Ok(())
    }
}
