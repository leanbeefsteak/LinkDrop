//! How Link Drop looks: an old television with a front panel. Only draws; it never acts on a click.

use crate::gfx::{Align, BLACK, Canvas, Colour, Factories, Fill, Rect, WHITE, font, semibold};
use std::{f32::consts::TAU, path::PathBuf, sync::Arc};
use windows::{
    Win32::Graphics::Direct2D::{ID2D1Bitmap, ID2D1Geometry},
    core::Result,
};

pub const WIDTH: f32 = 700.0;
pub const HEIGHT: f32 = 680.0;
const PANEL_TOP: f32 = 550.0;

const GLASS: Rect = Rect::new(22.0, 22.0, 656.0, 512.0);
pub const TUBE: Rect = Rect::new(80.0, 56.0, 540.0, 416.0);
const LAMP: (f32, f32) = (640.0, 509.0);
const LINK: Rect = Rect::new(98.0, 589.0, 236.0, 44.0);
/// Where the link is typed
pub const LINK_TEXT: Rect = Rect::new(98.0, 589.0, 194.0, 44.0);

/// The words themselves
pub const LINK_WORDS: Rect = Rect::new(110.0, 589.0, 180.0, 44.0);
pub const LINK_HEIGHT: f32 = 16.0;

const CASING: Colour = Colour::rgb(0x303235);
const GLASS_COLOUR: Colour = Colour::rgb(0x1d2030);
const TUBE_COLOUR: Colour = Colour::rgb(0x64746a);
const INK: Colour = Colour::rgb(0xd9dad6);
const KEY: Colour = Colour::rgb(0xdcdad2);
const DARK_INK: Colour = Colour::rgb(0x1c1d1f);
const WELL: Colour = Colour::rgb(0x0b0c0d);
const PHOSPHOR: Colour = Colour::rgb(0xe2f7e8);
const WARNING: Colour = Colour::rgb(0xffb8a8);
const LAMP_BUSY: Colour = Colour::rgb(0xff4b3a);
const LAMP_READY: Colour = Colour::rgb(0x5fe08a);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Control {
    Screen,
    Power,
    Link,
    Enter,
    Hold,
    Bright,
    Glitch,
    Folder,
    Paste,
}

impl Control {
    pub const ALL: [Control; 9] = [
        Control::Screen,
        Control::Power,
        Control::Link,
        Control::Enter,
        Control::Hold,
        Control::Bright,
        Control::Glitch,
        Control::Folder,
        Control::Paste,
    ];

    pub const fn area(self) -> Rect {
        match self {
            Control::Screen => TUBE,
            Control::Power => Rect::new(26.0, 581.0, 60.0, 60.0),
            Control::Link => LINK_TEXT,
            Control::Enter => Rect::new(290.0, 589.0, 44.0, 44.0),
            Control::Hold => Rect::new(350.0, 583.0, 55.0, 78.0),
            Control::Bright => Rect::new(405.0, 583.0, 55.0, 78.0),
            Control::Glitch => Rect::new(460.0, 583.0, 55.0, 78.0),
            Control::Folder => Rect::new(515.0, 583.0, 55.0, 78.0),
            Control::Paste => Rect::new(574.0, 581.0, 104.0, 60.0),
        }
    }
}

/// How a download is going
#[derive(Clone, Default)]
pub struct State {
    pub status: String,
    pub note: String,
    /// 0 to 1, or nothing while the amount is unknown
    pub progress: Option<f64>,
    pub busy: bool,
    pub failed: bool,
    pub file: Option<PathBuf>,
    /// The cover picture, as a file's contents
    pub cover: Option<Arc<[u8]>>,
}

impl State {
    pub fn headline(&self) -> String {
        if let (true, Some(progress)) = (self.busy, self.progress) {
            return format!("{} {}%", self.status, (progress * 100.0).round());
        }
        match &self.file {
            Some(file) => {
                let name = file.file_stem().unwrap_or_default().to_string_lossy();
                name.rsplit_once(" [").map_or(&*name, |(title, _)| title).to_string()
            }
            None => self.status.clone(),
        }
    }

    pub fn detail(&self) -> impl DoubleEndedIterator<Item = &str> {
        let drag = if self.file.is_some() { "Drag the picture onto a track" } else { "" };
        [drag, self.note.as_str()].into_iter().filter(|line| !line.is_empty())
    }
}

/// A strip of the picture that has slipped sideways
#[derive(Clone, Copy)]
pub struct Tear {
    pub y: f32,
    pub height: f32,
    pub shift: f32,
    pub noise: f32,
}

/// Everything that decides what the window looks like
#[derive(Default)]
pub struct View {
    pub state: State,
    pub cover: Option<ID2D1Bitmap>,
    pub link: String,
    pub hold: f32,
    pub bright: f32,
    pub glitching: bool,
    pub tears: Vec<Tear>,
    pub slip: f32,
    pub over: Option<Control>,
    pub down: Option<Control>,
    pub focus: Option<Control>,
}

impl View {
    pub fn enabled(&self, control: Control) -> bool {
        match control {
            Control::Enter => !self.state.busy && !self.link.trim().is_empty(),
            Control::Folder => self.state.file.is_some(),
            _ => true,
        }
    }

    /// Everything `panel` depends on. While this stays the same, so does the panel.
    pub fn panel_key(&self) -> impl PartialEq + use<> {
        let s = &self.state;
        let lamp = (s.busy, s.failed, s.file.is_some());
        (
            lamp,
            self.enabled(Control::Enter),
            self.link.clone(),
            self.hold,
            self.bright,
            self.glitching,
            self.over,
            self.down,
            self.focus,
        )
    }
}

/// Bursts of trouble with the picture. Between them it leaves the screen alone, so an idle window costs nothing.
pub struct Glitches {
    frames_left: u32,
    until_next: u32,
    effect: u32,
}

impl Default for Glitches {
    fn default() -> Self {
        Self { frames_left: 0, until_next: 40, effect: 0 }
    }
}

impl Glitches {
    /// Called for every frame. True if the picture changed.
    pub fn tick(&mut self, on: bool, random: &mut Random, tears: &mut Vec<Tear>, slip: &mut f32) -> bool {
        if self.frames_left == 0 {
            if !on {
                return false;
            }
            self.until_next = self.until_next.saturating_sub(1);
            if self.until_next > 0 {
                return false;
            }
            self.frames_left = 7 + random.below(8);
            self.until_next = 40 + random.below(80);
            self.effect = (self.effect + 1) % 3; // take turns, so none repeats
        }

        self.frames_left = if on { self.frames_left - 1 } else { 0 };
        tears.clear();
        *slip = 0.0;
        let left = self.frames_left as f32;

        match self.effect {
            _ if self.frames_left == 0 => {} // the last frame of a burst is a clean one
            // The picture tears sideways
            0 => tears.extend((0..3 + random.below(4)).map(|_| Tear {
                y: random.float(),
                height: 6.0 + 34.0 * random.float(),
                shift: 80.0 * (random.float() - 0.5),
                noise: 0.0,
            })),
            // It loses vertical hold, then settles
            1 => *slip = 0.05 * left,
            // Tape tracking noise runs up the screen, worst in its middle
            _ => tears.extend((0..9).map(|i| {
                let strength = 1.0 - (i as f32 - 4.0).abs() / 5.0;
                Tear {
                    y: left / 15.0 + 0.013 * i as f32,
                    height: 5.5,
                    shift: strength * (26.0 + 14.0 * random.float()),
                    noise: strength,
                }
            })),
        }
        true
    }
}

/// Fast, repeatable noise
pub struct Random(pub u64);

impl Random {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(0x5deece66d).wrapping_add(11) & 0xffff_ffff_ffff;
        (self.0 >> 16) as u32
    }
    /// 0 up to 1
    pub fn float(&mut self) -> f32 {
        (self.next() >> 8) as f32 / (1 << 24) as f32
    }
    pub fn below(&mut self, limit: u32) -> u32 {
        ((self.next() as u64 * limit as u64) >> 32) as u32
    }
}

/// A rounded rectangle with bulging sides, like the face of a picture tube
fn tube_shape(f: &Factories, r: Rect, corner: f32) -> Result<ID2D1Geometry> {
    let c = r.centre();
    let mut outline = Vec::new();

    for (i, (x, y)) in [
        (r.right() - corner, r.y + corner),
        (r.right() - corner, r.bottom() - corner),
        (r.x + corner, r.bottom() - corner),
        (r.x + corner, r.y + corner),
    ]
    .into_iter()
    .enumerate()
    {
        for n in 0..=16 {
            let angle = (i as f32 - 1.0 + n as f32 / 16.0) * TAU / 4.0;
            outline.push((x + corner * angle.cos(), y + corner * angle.sin()));
        }
    }

    let mut bulged = Vec::new();
    for (i, &(ax, ay)) in outline.iter().enumerate() {
        let (bx, by) = outline[(i + 1) % outline.len()];
        let steps = ((bx - ax).hypot(by - ay) / 6.0).round().max(1.0);
        for n in 0..steps as u32 {
            let t = n as f32 / steps;
            let (x, y) = (ax + (bx - ax) * t - c.0, ay + (by - ay) * t - c.1);
            let (u, v) = (2.0 * x / r.w, 2.0 * y / r.h);
            bulged.push((c.0 + x * (1.0 - 0.035 * v * v), c.1 + y * (1.0 - 0.04 * u * u)));
        }
    }
    f.lines(&[&bulged], true)
}

/// A hollow cut into the casing: dark inside, with light catching its lower edge
fn recess(c: &Canvas, shape: &ID2D1Geometry, fill: Colour) -> Result<()> {
    c.moved(0.0, 1.2, || c.fill(shape, WHITE.alpha(0.13)))?;
    c.fill(shape, fill)?;
    c.inner_shadow(shape, BLACK.alpha(0.9), 7.0, 3.0)
}

fn focus_ring(c: &Canvas, r: Rect, corner: f32) -> Result<()> {
    c.stroke(&c.f.rounded(r, corner)?, 1.5, PHOSPHOR)
}

fn caption(c: &Canvas, text: &str, area: Rect) -> Result<()> {
    c.text(text, Rect::new(area.x, area.bottom() - 16.0, area.w, 16.0), font(13.0), 0.0, Align::Centre, INK)
}

/// The casing and the empty glass. Never changes.
pub fn cabinet(c: &Canvas) -> Result<()> {
    let all = Rect::new(0.0, 0.0, WIDTH, HEIGHT);
    c.rect(all, Fill::Linear((0.0, 0.0), CASING.brighter(0.16), (0.0, HEIGHT), CASING.darker(0.35)))?;

    // Grain. The fixed seed keeps it still.
    let mut random = Random(7);
    let mut grain = vec![0; 256 * 256 * 4];
    for pixel in grain.as_chunks_mut::<4>().0 {
        let light = random.below(2) == 1;
        let alpha = (0.035 * 255.0 * random.float()).round() as u8;
        pixel.copy_from_slice(&if light { [alpha; 4] } else { [0, 0, 0, alpha] });
    }
    c.tile(&c.bitmap(256, 256, &grain)?, all)?;

    // Moulded outer edge
    c.rect(Rect { h: 1.0, ..all }, WHITE.alpha(0.20))?;
    c.rect(Rect { w: 1.0, ..all }, WHITE.alpha(0.07))?;
    c.rect(Rect::new(0.0, HEIGHT - 2.0, WIDTH, 2.0), BLACK.alpha(0.45))?;

    glass(c)?;

    // Seam between the picture section and the front panel
    let seam = PANEL_TOP - 5.0;
    c.rect(Rect::new(0.0, seam, WIDTH, 2.0), BLACK.alpha(0.75))?;
    c.rect(Rect::new(0.0, seam + 2.0, WIDTH, 1.0), WHITE.alpha(0.12))?;

    recess(c, &c.f.rounded(LINK, 7.0)?, Colour::rgb(0x141518))
}

fn glass(c: &Canvas) -> Result<()> {
    let shape = c.f.rounded(GLASS, 14.0)?;

    // The frame's lip, then the dark gap the glass sits in
    c.moved(0.0, 1.0, || c.stroke(&shape, 9.0, WHITE.alpha(0.14)))?;
    c.stroke(&shape, 8.0, Colour::rgb(0x0a0b0d))?;

    let corner = (GLASS.right(), GLASS.bottom());
    c.fill(&shape, Fill::Linear((GLASS.x, GLASS.y), GLASS_COLOUR.brighter(0.22), corner, GLASS_COLOUR.darker(0.55)))?;
    c.inner_shadow(&shape, BLACK.alpha(0.7), 16.0, 5.0)?;

    // The mask slopes back towards the tube: shaded at the top, lit along the bottom
    for i in 0..16 {
        let t = i as f32 / 15.0;
        c.fill_vertical(
            &tube_shape(&c.f, TUBE.grow(20.0 * (1.0 - t)), 58.0 - 10.0 * t)?,
            GLASS_COLOUR.darker(0.35 + 2.2 * t),
            GLASS_COLOUR.brighter(0.16 * (1.0 - t)).darker(0.9 * t),
        )?;
    }

    let name = Rect::new(GLASS.x, GLASS.bottom() - 40.0, GLASS.w, 30.0);
    c.text("Link Drop", name, semibold(17.0), 0.34, Align::Centre, INK)
}

/// The picture tube: the cover and messages
pub fn screen(c: &Canvas, view: &View, random: &mut Random) -> Result<()> {
    let area = TUBE.grow(-2.0);
    let tube = tube_shape(&c.f, area, 46.0)?;

    c.inside(&tube, || {
        // Made once, so torn strips show the same snow as the rest
        let snow = if view.cover.is_none() && view.state.busy { Some(snow(c, random)?) } else { None };
        picture(c, view, snow.as_ref(), area)?;

        for tear in &view.tears {
            let band = Rect::new(area.x, area.y + tear.y * area.h, area.w, tear.height);
            c.inside_rect(band, || {
                picture(c, view, snow.as_ref(), area.moved(tear.shift, 0.0))?;
                let tint = Colour::rgb(if tear.shift > 0.0 { 0x35e0ff } else { 0xff3d7f });
                c.rect(band, tint.alpha(if tear.noise > 0.0 { 0.05 } else { 0.13 }))?;

                for _ in 0..(tear.noise * 34.0).round() as u32 {
                    let light = WHITE.alpha(0.15 + 0.65 * random.float());
                    let (x, y) = (band.x + random.float() * band.w, band.y + random.float() * band.h);
                    c.rect(Rect::new(x, y, 2.0 + 30.0 * random.float() * random.float(), 1.2), light)?;
                }
                Ok(())
            })?;
        }

        let tint = if view.bright > 0.0 { WHITE } else { BLACK };
        c.rect(area, tint.alpha(0.5 * view.bright.abs()))?;
        message(c, &view.state, area)
    })?;

    if view.focus == Some(Control::Screen) {
        c.stroke(&tube, 1.5, PHOSPHOR)?;
    }
    Ok(())
}

fn picture(c: &Canvas, view: &View, snow: Option<&ID2D1Bitmap>, area: Rect) -> Result<()> {
    // Losing vertical hold slips the picture, showing the black bar between frames
    let spacing = area.h + 26.0;
    let offset = (view.hold * 0.5 + view.slip) * spacing;
    c.rect(area, BLACK)?;

    for frame in [area.moved(0.0, offset - spacing), area.moved(0.0, offset), area.moved(0.0, offset + spacing)] {
        if frame.bottom() <= area.y || frame.y >= area.bottom() {
            continue;
        }
        if let Some(image) = view.cover.as_ref().or(snow) {
            c.image(image, frame);
        } else {
            let middle = (frame.centre().0, frame.centre().1 - 30.0);
            let radius = (frame.x - 30.0 - middle.0).hypot(frame.bottom() - middle.1);
            c.rect(frame, Fill::Radial(middle, TUBE_COLOUR, radius, TUBE_COLOUR.darker(2.2)))?;
            c.inside_rect(frame, || test_card(c, frame))?;
        }
    }
    Ok(())
}

fn snow(c: &Canvas, random: &mut Random) -> Result<ID2D1Bitmap> {
    const SIZE: (u32, u32) = (248, 191);
    let band = random.below(SIZE.1);
    let mut pixels = Vec::with_capacity((SIZE.0 * SIZE.1 * 4) as usize);

    for y in 0..SIZE.1 {
        for _ in 0..SIZE.0 {
            let level = random.float();
            let v = 255.0 * (0.07 + 0.42 * level * level + if y.abs_diff(band) < 9 { 0.07 } else { 0.0 });
            pixels.extend([(v * 0.98) as u8, v as u8, (v * 0.94) as u8, 255]);
        }
    }
    c.bitmap(SIZE.0, SIZE.1, &pixels)
}

fn test_card(c: &Canvas, area: Rect) -> Result<()> {
    let (x, y) = area.centre();
    let step = area.h / 12.0;

    for i in -9..=9 {
        let at = i as f32 * step - 0.5;
        c.rect(Rect::new(x + at, area.y, 1.0, area.h), PHOSPHOR.alpha(0.10))?;
        c.rect(Rect::new(area.x, y + at, area.w, 1.0), PHOSPHOR.alpha(0.10))?;
    }

    let line = PHOSPHOR.alpha(0.38);
    let circle = Rect::around((x, y), step * 9.0, step * 9.0);
    c.stroke(&c.f.ellipse(circle)?, 1.4, line)?;
    c.stroke(&c.f.ellipse(circle.grow(step * -3.5))?, 1.4, line)?;
    c.rect(Rect::new(x - 0.7, circle.y, 1.4, circle.h), line)?;
    c.rect(Rect::new(circle.x, y - 0.7, circle.w, 1.4), line)?;

    // Grey steps through the middle of the circle, as on a broadcast card
    for i in 0..6 {
        let left = x + (i as f32 - 3.0) * step;
        c.rect(Rect::new(left, y - step * 3.0, step, step), PHOSPHOR.alpha(0.16 + 0.12 * i as f32))?;
    }
    Ok(())
}

fn message(c: &Canvas, state: &State, area: Rect) -> Result<()> {
    let (top, bottom) = ((0.0, area.y + area.h * 0.48), (0.0, area.bottom() - 20.0));
    c.rect(area, Fill::Linear(top, BLACK.alpha(0.0), bottom, BLACK.alpha(0.88)))?;

    let (left, width) = (area.x + 38.0, area.w - 76.0);
    let mut bottom = area.bottom() - 34.0;

    if state.busy {
        bottom -= 3.0;
        c.rect(Rect::new(left, bottom, width, 3.0), PHOSPHOR.alpha(0.25))?;
        c.rect(Rect::new(left, bottom, width * state.progress.unwrap_or(0.0) as f32, 3.0), PHOSPHOR)?;
        bottom -= 12.0;
    }

    for line in state.detail().rev() {
        bottom -= 21.0;
        c.text(line, Rect::new(left, bottom, width, 21.0), font(15.0), 0.0, Align::Left, PHOSPHOR.alpha(0.86))?;
    }

    if state.detail().next().is_some() {
        bottom -= 5.0;
    }

    let (colour, height) = if state.failed { (WARNING, 19.0) } else { (PHOSPHOR, 25.0) };
    let space = Rect::new(left, area.y + 34.0, width, bottom - area.y - 34.0);
    c.text(&state.headline(), space, semibold(height), 0.0, Align::Bottom(4), colour)
}

/// Scan lines, the tube's shaded edge and light on the glass. Never changes.
pub fn reflections(c: &Canvas) -> Result<()> {
    let shape = c.f.rounded(GLASS, 14.0)?;

    c.inside(&shape, || {
        let face = TUBE.grow(-2.0);
        let edge = tube_shape(&c.f, face, 46.0)?;
        c.inside(&edge, || {
            for i in 0..(face.h / 2.5).ceil() as u32 {
                c.rect(Rect::new(face.x, face.y + 2.5 * i as f32, face.w, 1.0), BLACK.alpha(0.16))?;
            }
            Ok(())
        })?;
        c.inner_shadow(&edge, BLACK.alpha(0.85), 26.0, 0.0)?;
        c.stroke(&edge, 2.0, BLACK)?;

        // Light rolling over the top of the tube
        let tube = TUBE.grow(-5.0);
        let top = tube_shape(&c.f, Rect { h: tube.h * 0.42, ..tube }, 44.0)?;
        c.fill_vertical(&top, WHITE.alpha(0.09), WHITE.alpha(0.0))?;

        // A window, reflected across the flat glass
        for (x, width, alpha) in [(0.60, 0.17, 0.075), (0.79, 0.045, 0.055)] {
            let (left, w, lean) = (GLASS.x + GLASS.w * x, GLASS.w * width, GLASS.h * 0.42);
            let (top, bottom) = (GLASS.y, GLASS.bottom());
            let pane = [(left, top), (left + w, top), (left + w - lean, bottom), (left - lean, bottom)];
            c.fill_vertical(&c.f.lines(&[&pane], true)?, WHITE.alpha(alpha), WHITE.alpha(alpha * 0.15))?;
        }

        c.stroke(&shape, 1.6, WHITE.alpha(0.16))
    })
}

/// The lamp and everything on the front panel
pub fn panel(c: &Canvas, view: &View) -> Result<()> {
    lamp(c, &view.state)?;
    link_text(c, view)?;

    if view.focus == Some(Control::Link) {
        focus_ring(c, LINK_TEXT.grow(-1.0), 6.0)?;
    }

    for key in [Control::Power, Control::Enter, Control::Folder, Control::Paste] {
        button(c, view, key)?;
    }
    knob(c, view, Control::Hold, "V hold", view.hold)?;
    knob(c, view, Control::Bright, "Bright", view.bright)?;
    switch(c, view)
}

/// Red while working or after a failure, green when there's a file to drag
fn lamp(c: &Canvas, state: &State) -> Result<()> {
    let bulb = Rect::around(LAMP, 9.0, 9.0);
    let on = state.busy || state.failed || state.file.is_some();
    let colour = match state.file {
        Some(_) => LAMP_READY,
        None if on => LAMP_BUSY,
        None => Colour::rgb(0x3b2626),
    };

    if on {
        let glow = Fill::Radial(LAMP, colour.alpha(0.55), 17.0, colour.alpha(0.0));
        c.fill(&c.f.ellipse(bulb.grow(13.0))?, glow)?;
    }

    c.fill(&c.f.ellipse(bulb.grow(2.0))?, BLACK)?;
    let shine = (LAMP.0 - 1.5, LAMP.1 - 2.0);
    let radius = (bulb.right() - shine.0).hypot(bulb.bottom() - shine.1);
    c.fill(&c.f.ellipse(bulb)?, Fill::Radial(shine, colour.brighter(if on { 0.7 } else { 0.2 }), radius, colour))
}

fn knob(c: &Canvas, view: &View, control: Control, name: &str, value: f32) -> Result<()> {
    let area = control.area();
    caption(c, name, area)?;
    let middle = (area.x + 27.0, area.y + 28.0);
    // Angles run clockwise from straight up, a little over three quarters of a turn in all
    let at = |radius: f32, angle: f32| (middle.0 + radius * angle.sin(), middle.1 - radius * angle.cos());
    let turn = |position: f32| TAU * 0.4 * position;
    let angle = turn(value);

    for i in -5..=5 {
        let a = turn(i as f32 / 5.0);
        c.line(at(23.0, a), at(26.0, a), 1.2, INK.alpha(if i % 5 == 0 { 0.9 } else { 0.4 }))?;
    }

    let body = Rect::around(middle, 38.0, 38.0);
    let round = c.f.ellipse(body)?;
    c.shadow(&round, BLACK.alpha(0.75), 10.0, 5.0)?;
    c.fill_vertical(&round, Colour::rgb(0x3c3d40), Colour::rgb(0x0d0e0f))?;

    for i in 0..40 {
        // knurled grip
        let a = angle + TAU * i as f32 / 40.0;
        c.line(at(15.5, a), at(18.6, a), 1.0, WHITE.alpha(0.05 + 0.15 * a.cos().max(0.0)))?;
    }

    c.fill_vertical(&c.f.ellipse(body.grow(-4.5))?, Colour::rgb(0x56585c), Colour::rgb(0x1f2022))?;
    c.fill_vertical(&c.f.ellipse(body.grow(-5.7))?, Colour::rgb(0x36383b), Colour::rgb(0x292a2d))?;
    c.line(at(6.0, angle), at(12.0, angle), 2.2, INK)?;

    if view.focus == Some(control) {
        focus_ring(c, body.grow(2.0), 21.0)?;
    }
    Ok(())
}

fn button(c: &Canvas, view: &View, control: Control) -> Result<()> {
    let area = control.area();
    let enabled = view.enabled(control);
    let down = view.down == Some(control) && view.over == Some(control);
    let pale = control == Control::Paste || (control == Control::Enter && enabled);
    let (well, corner) = match control {
        Control::Folder => (Rect::around((area.x + 27.0, area.y + 28.0), 34.0, 34.0), 17.0),
        _ => (area.grow(-4.0), 8.0),
    };
    recess(c, &c.f.rounded(well, corner)?, WELL)?;

    let cap = well.grow(-3.0).moved(0.0, if down { 0.5 } else { -1.0 });
    let shape = c.f.rounded(cap, corner - 2.5)?;
    let mut colour = if pale { KEY } else { Colour::rgb(0x46484c) };
    if !enabled {
        colour = colour.darker(0.5);
    } else if view.over == Some(control) {
        colour = colour.brighter(0.12);
    }

    if !down {
        c.shadow(&shape, BLACK.alpha(0.8), 6.0, 3.0)?;
    }
    c.fill_vertical(&shape, colour.brighter(0.25), colour.darker(0.32))?;
    let face = c.f.rounded(cap.grow(-1.3), corner - 3.5)?;
    c.fill_vertical(&face, colour, colour.darker(if pale { 0.08 } else { 0.3 }))?;

    let (x, y) = cap.centre();
    match control {
        Control::Paste => {
            let name = if view.state.busy { "Cancel" } else { "Paste" };
            c.text(name, cap, semibold(18.0), 0.0, Align::Centre, DARK_INK)?;
        }
        Control::Enter => {
            // The arrow from a keyboard's Enter key
            let stem = [(x + 7.0, y - 6.0), (x + 7.0, y + 2.0), (x - 6.5, y + 2.0)];
            let head = [(x - 2.5, y - 2.5), (x - 7.0, y + 2.0), (x - 2.5, y + 6.5)];
            c.stroke(&c.f.lines(&[&stem, &head], false)?, 2.0, if enabled { DARK_INK } else { INK.alpha(0.35) })?;
        }
        Control::Power => {
            let arc: Vec<_> = (0..=32)
                .map(|i| 0.65 + (TAU - 1.3) * i as f32 / 32.0)
                .map(|a| (x + 9.5 * a.sin(), y + 1.0 - 9.5 * a.cos()))
                .collect();
            c.stroke_round(&c.f.lines(&[&arc, &[(x, y - 11.0), (x, y - 1.0)]], false)?, 2.4, INK)?;
        }
        _ => {
            // "Opens elsewhere"
            let stem = [(x - 4.0, y + 4.0), (x + 4.0, y - 4.0)];
            let head = [(x - 2.5, y - 4.0), (x + 4.0, y - 4.0), (x + 4.0, y + 2.5)];
            c.stroke(&c.f.lines(&[&stem, &head], false)?, 1.8, INK.alpha(if enabled { 1.0 } else { 0.35 }))?;
            caption(c, "Folder", area)?;
        }
    }

    if view.focus == Some(control) {
        focus_ring(c, well.grow(1.5), corner + 1.5)?;
    }
    Ok(())
}

fn switch(c: &Canvas, view: &View) -> Result<()> {
    let area = Control::Glitch.area();
    let slot = Rect::around((area.x + 27.0, area.y + 28.0), 20.0, 38.0);
    recess(c, &c.f.rounded(slot, 4.0)?, WELL)?;

    let on = view.glitching;
    let thumb = Rect { h: 17.0, ..slot.grow(-2.5) }.moved(0.0, if on { 0.0 } else { 16.0 });
    let shape = c.f.rounded(thumb, 2.5)?;
    c.shadow(&shape, BLACK.alpha(0.8), 5.0, 2.0)?;
    let mut colour = if on { KEY } else { Colour::rgb(0x5a5c60) };
    if view.over == Some(Control::Glitch) {
        colour = colour.brighter(0.12);
    }
    c.fill_vertical(&shape, colour.brighter(0.2), colour.darker(0.3))?;

    for i in 0..3 {
        // grip ridges
        let y = thumb.y + 4.5 + 3.5 * i as f32;
        c.rect(Rect::new(thumb.x + 3.0, y, thumb.w - 6.0, 1.2), BLACK.alpha(0.45))?;
    }
    caption(c, "Glitch", area)?;

    if view.focus == Some(Control::Glitch) {
        focus_ring(c, slot.grow(2.0), 5.0)?;
    }
    Ok(())
}

/// The link as it looks when it isn't being typed in: a text box covers this one while it is
fn link_text(c: &Canvas, view: &View) -> Result<()> {
    let (text, colour) = match view.link.as_str() {
        "" => ("Link to a song or video", INK.alpha(0.6)),
        link => (link, INK),
    };
    c.text(text, LINK_WORDS, font(LINK_HEIGHT), 0.0, Align::Left, colour)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glitches_come_go_and_stop() {
        let (mut g, mut random, mut tears, mut slip) = (Glitches::default(), Random(1), Vec::new(), 0.0);
        assert!((0..500).all(|_| !g.tick(false, &mut random, &mut tears, &mut slip)));

        let frames = (0..2000).filter(|_| g.tick(true, &mut random, &mut tears, &mut slip)).count();
        assert!((100..500).contains(&frames), "{frames}");

        while !(g.tick(true, &mut random, &mut tears, &mut slip) && (!tears.is_empty() || slip > 0.0)) {}
        assert!(g.tick(false, &mut random, &mut tears, &mut slip), "turning it off cleans the picture");
        assert!(tears.is_empty() && slip == 0.0);
    }
}
