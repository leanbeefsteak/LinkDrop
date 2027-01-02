//! Saves pictures of the window in its different states: preview <folder> <cover image>

use link_drop::{
    gfx::{Canvas, Factories},
    tv::{self, Random, State, Tear, View},
};
use std::rc::Rc;
use windows::{
    Win32::{
        Foundation::GENERIC_WRITE,
        Graphics::{Direct2D::*, Imaging::*},
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
    },
    core::{HSTRING, Result},
};

const SCALE: f32 = 1.25;

fn save(f: &Rc<Factories>, file: &std::path::Path, draw: impl FnOnce(&Canvas) -> Result<()>) -> Result<()> {
    let (w, h) = ((tv::WIDTH * SCALE) as u32, (tv::HEIGHT * SCALE) as u32);
    unsafe {
        let bitmap = f.wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand)?;
        let properties = D2D1_RENDER_TARGET_PROPERTIES { dpiX: 96.0 * SCALE, dpiY: 96.0 * SCALE, ..Default::default() };
        let target = f.d2d.CreateWicBitmapRenderTarget(&bitmap, &properties)?;
        let canvas = Canvas::new(f.clone(), &target)?;
        target.BeginDraw();
        draw(&canvas)?;
        target.EndDraw(None, None)?;

        let stream = f.wic.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(file), GENERIC_WRITE.0)?;
        let encoder = f.wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.unwrap();
        frame.Initialize(None)?;
        frame.WriteSource(&bitmap, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    let (folder, cover) = (std::path::Path::new(&args[1]), std::path::Path::new(&args[2]));
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let f = Rc::new(Factories::new()?);
    let cover = std::fs::read(cover).expect("the cover image");

    let say = |status: &str| State { status: status.into(), ..Default::default() };
    let busy = || State { busy: true, progress: Some(0.42), ..say("Downloading...") };
    let ready = || State {
        file: Some(
            "C:\\Music\\Link Drop\\Some Artist - A Fairly Long Song Title That Wraps Onto Two Lines [abc].wav".into(),
        ),
        note: "That's a playlist: this is its first song.".into(),
        ..say("Ready.")
    };
    let tear = |y, height, shift, noise| Tear { y, height, shift, noise };
    let view = |state, link: &str| View { state, link: link.into(), glitching: true, ..Default::default() };
    let link = "https://example.com/a-song";

    let shots = [
        ("1-idle", false, view(say("Paste a link to a song or video."), "")),
        ("2-busy", false, view(busy(), link)),
        ("3-busy-cover", true, view(busy(), link)),
        ("4-ready", true, view(ready(), link)),
        (
            "5-glitch",
            true,
            View {
                tears: vec![
                    tear(0.15, 30.0, 34.0, 0.0),
                    tear(0.4, 18.0, -30.0, 0.0),
                    tear(0.62, 5.5, 20.0, 0.6),
                    tear(0.64, 5.5, 30.0, 1.0),
                ],
                ..view(ready(), link)
            },
        ),
        ("6-knobs", true, View { hold: 0.3, bright: 0.4, ..view(ready(), link) }),
        (
            "7-failed",
            false,
            View {
                glitching: false,
                ..view(State { failed: true, ..say("That isn't a web link. Copy a link, then press Paste.") }, link)
            },
        ),
        (
            "8-long-title",
            true,
            view(
                State {
                    file: Some(format!("夜に駆ける 하루 {}[x].wav", "a very long title that never ends ".repeat(9)).into()),
                    ..ready()
                },
                "",
            ),
        ),
    ];

    for (name, covered, mut view) in shots {
        save(&f, &folder.join(name).with_extension("png"), |c| {
            if covered {
                view.cover = Some(c.load(&cover)?);
            }
            tv::cabinet(c)?;
            tv::screen(c, &view, &mut Random(1))?;
            tv::reflections(c)?;
            tv::panel(c, &view)
        })?;
    }
    Ok(())
}
