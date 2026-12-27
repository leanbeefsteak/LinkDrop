#include <juce_audio_utils/juce_audio_utils.h>
#include <BinaryData.h>

using namespace juce;

// Runs grab.py in the background. Owned by the processor, so closing the window doesn't stop a download.
class Grabber : private Thread
{
public:
    struct State
    {
        String status { "Paste a link to a song or video." }, note;
        double progress = -1.0;     // below zero: busy, amount unknown
        bool busy = false, failed = false;
        File file;
        Image cover;
    };

    Grabber() : Thread ("Link Drop") {}
    ~Grabber() override { cancel(); stopThread (-1); }

    State getState() const { const ScopedLock sl (lock); return state; }

    void start (const String& link)
    {
        if (getState().busy)
            return;

        stopThread (-1);
        url = link.trim();
        const auto valid = (url.startsWithIgnoreCase ("https://") || url.startsWithIgnoreCase ("http://"))
                             && ! url.containsAnyOf (" \t\r\n\"");

        update ([&] (State& s)
        {
            s = {};
            s.busy = valid;
            s.failed = ! valid;
            s.status = valid ? "Starting..." : "That isn't a web link. Copy a link, then press Paste.";
        });

        if (valid)
            startThread();
    }

    void cancel()
    {
        const ScopedLock sl (processLock);
        signalThreadShouldExit();
        process.kill();
    }

private:
    template <typename Fn> void update (Fn&& change) { const ScopedLock sl (lock); change (state); }

    void fail (const String& why)
    {
        update ([&] (State& s) { s.busy = false; s.failed = true; s.status = why; });
    }

    // The installer puts Python, yt-dlp, ffmpeg and Deno inside the plugin's folder, and the standalone app shares them.
    // Without them (a copy built from source), use the Python on this PC.
    static String findPython()
    {
        for (const auto& resources : { File::getSpecialLocation (File::currentExecutableFile).getParentDirectory().getSiblingFile ("Resources"),
                                       File::getSpecialLocation (File::globalApplicationsDirectory).getChildFile ("Common Files/VST3/Link Drop.vst3/Contents/Resources") })
            if (const auto python = resources.getChildFile ("python/python.exe"); python.existsAsFile())
                return python.getFullPathName();

        return "python";
    }

    void run() override
    {
        const auto script = File::getSpecialLocation (File::userApplicationDataDirectory).getChildFile ("Link Drop/grab.py");
        // Permanent, because a DAW may keep playing the dropped file from here.
        const auto folder = File::getSpecialLocation (File::userMusicDirectory).getChildFile ("Link Drop");

        if (! script.getParentDirectory().createDirectory()
             || ! script.replaceWithData (BinaryData::grab_py, (size_t) BinaryData::grab_pySize))
            return fail ("Couldn't write " + script.getFullPathName());

        {
            const ScopedLock sl (processLock);

            if (! threadShouldExit()
                 && ! process.start (StringArray { findPython(), "-X", "utf8", script.getFullPathName(), url, folder.getFullPathName() }))
                return fail ("Couldn't start the downloader. Run the Link Drop installer again.");
        }

        std::string line;

        for (char c; ! threadShouldExit() && process.readProcessOutput (&c, 1) == 1;)
        {
            if (c != '\n') { line += c; continue; }
            handle (String::fromUTF8 (line.data(), (int) line.size()).trimEnd());
            line.clear();
        }

        if (threadShouldExit())
            update ([] (State& s) { s = {}; s.status = "Cancelled."; });
        else if (getState().busy)
            fail ("The download stopped unexpectedly. Try the link again.");
    }

    void handle (const String& text)
    {
        const auto tag = text.upToFirstOccurrenceOf ("\t", false, false);
        const auto value = text.fromFirstOccurrenceOf ("\t", false, false);

        if (tag == "error")
            return fail (value);

        // Load it now: the helper deletes the picture when it finishes.
        const auto cover = tag == "cover" ? ImageFileFormat::loadFrom (File (value)) : Image();

        update ([&] (State& s)
        {
            if (cover.isValid())    s.cover = cover;
            if (tag == "status")    { s.status = value; s.progress = -1.0; }
            if (tag == "progress")  { s.status = "Downloading..."; s.progress = value.getDoubleValue() / 100.0; }
            if (tag == "note")      s.note = value;
            if (tag == "done")      { s.file = File (value); s.status = "Ready."; s.busy = false; }
        });
    }

    CriticalSection lock, processLock;
    State state;
    String url;
    ChildProcess process;
};

//==============================================================================
namespace Palette
{
    const Colour casing (0xff303235), glass (0xff1d2030), tube (0xff64746a), ink (0xffd9dad6), key (0xffdcdad2),
                 phosphor (0xffe2f7e8), warning (0xffffb8a8), lampBusy (0xffff4b3a), lampReady (0xff5fe08a);
}

static FontOptions type (float height, const char* style = "Regular")
{
    return FontOptions ("Bahnschrift", height, Font::plain).withStyle (style);
}

static Path rounded (Rectangle<float> r, float corner)
{
    Path p;
    p.addRoundedRectangle (r, corner);
    return p;
}

// A rounded rectangle with bulging sides, like the face of a picture tube
static Path tubeShape (Rectangle<float> r, float corner)
{
    const auto flat = rounded (r, corner);
    const auto c = r.getCentre();
    Path bulged;
    auto started = false;

    for (PathFlatteningIterator i (flat, {}, 0.05f); i.next();)
    {
        const auto steps = jmax (1, roundToInt (Point<float> (i.x1, i.y1).getDistanceFrom ({ i.x2, i.y2 }) / 6.0f));

        for (int n = 0; n <= steps; ++n)
        {
            const auto t = (float) n / (float) steps;
            const auto x = i.x1 + (i.x2 - i.x1) * t - c.x, y = i.y1 + (i.y2 - i.y1) * t - c.y;
            const auto u = 2.0f * x / r.getWidth(), v = 2.0f * y / r.getHeight();
            const Point<float> p (c.x + x * (1.0f - 0.035f * v * v), c.y + y * (1.0f - 0.04f * u * u));
            std::exchange (started, true) ? bulged.lineTo (p) : bulged.startNewSubPath (p);
        }
    }

    bulged.closeSubPath();
    return bulged;
}

static void fillVertical (Graphics& g, const Path& p, Colour top, Colour bottom)
{
    const auto b = p.getBounds();
    g.setGradientFill (ColourGradient::vertical (top, b.getY(), bottom, b.getBottom()));
    g.fillPath (p);
}

static void innerShadow (Graphics& g, const Path& p, Colour colour, int radius, Point<int> offset)
{
    const Graphics::ScopedSaveState saved (g);
    g.reduceClipRegion (p);
    Path outside;
    outside.addRectangle (p.getBounds().expanded ((float) radius * 3.0f));
    outside.addPath (p);
    outside.setUsingNonZeroWinding (false);
    DropShadow (colour, radius, offset).drawForPath (g, outside);
}

// A hollow cut into the casing: dark inside, with light catching its lower edge
static void drawRecess (Graphics& g, const Path& p, Colour fill)
{
    g.setColour (Colours::white.withAlpha (0.13f));
    g.fillPath (p, AffineTransform::translation (0.0f, 1.2f));
    g.setColour (fill);
    g.fillPath (p);
    innerShadow (g, p, Colours::black.withAlpha (0.9f), 7, { 0, 3 });
}

static void drawFocusRing (Graphics& g, Rectangle<float> r, float corner)
{
    g.setColour (Palette::phosphor);
    g.drawRoundedRectangle (r, corner, 1.5f);
}

namespace Layout
{
    constexpr int width = 700, height = 680, panelTop = 550, controlsY = 611;
    const Rectangle<int> glass (22, 22, 656, 512), tube (80, 56, 540, 416), power (26, 581, 60, 60), lamp (620, 489, 40, 40), link (98, 589, 236, 44);
}

//==============================================================================
// Everything that never changes. Cached as an image, so redrawing the screen stays cheap.
struct Cabinet : public Component
{
    Cabinet() { setBufferedToImage (true); setInterceptsMouseClicks (false, false); }

    static Path glassShape() { return rounded (Layout::glass.toFloat(), 14.0f); }

    void paint (Graphics& g) override
    {
        const auto all = getLocalBounds().toFloat();
        g.setGradientFill (ColourGradient::vertical (Palette::casing.brighter (0.16f), 0.0f, Palette::casing.darker (0.35f), all.getBottom()));
        g.fillAll();
        drawGrain (g);

        // Moulded outer edge
        g.setColour (Colours::white.withAlpha (0.20f));  g.fillRect (all.withHeight (1.0f));
        g.setColour (Colours::white.withAlpha (0.07f));  g.fillRect (all.withWidth (1.0f));
        g.setColour (Colours::black.withAlpha (0.45f));  g.fillRect (all.withTop (all.getBottom() - 2.0f));

        drawGlass (g);

        // Seam between the picture section and the front panel
        const auto seam = (float) Layout::panelTop - 5.0f;
        g.setColour (Colours::black.withAlpha (0.75f));  g.fillRect (0.0f, seam, all.getWidth(), 2.0f);
        g.setColour (Colours::white.withAlpha (0.12f));  g.fillRect (0.0f, seam + 2.0f, all.getWidth(), 1.0f);

        drawRecess (g, rounded (Layout::link.toFloat(), 7.0f), Colour (0xff141518));
    }

private:
    static void drawGrain (Graphics& g)
    {
        Random random (7);      // a fixed seed keeps the texture still
        Image grain (Image::ARGB, 256, 256, true);
        {
            Image::BitmapData pixels (grain, Image::BitmapData::writeOnly);
            for (int y = 0; y < 256; ++y)
                for (int x = 0; x < 256; ++x)
                    pixels.setPixelColour (x, y, (random.nextBool() ? Colours::white : Colours::black).withAlpha (0.035f * random.nextFloat()));
        }
        g.setTiledImageFill (grain, 0, 0, 1.0f);
        g.fillAll();
    }

    static void drawGlass (Graphics& g)
    {
        const auto shape = glassShape();
        const auto r = shape.getBounds();

        // The frame's lip, then the dark gap the glass sits in
        g.setColour (Colours::white.withAlpha (0.14f));
        g.strokePath (shape, PathStrokeType (9.0f), AffineTransform::translation (0.0f, 1.0f));
        g.setColour (Colour (0xff0a0b0d));
        g.strokePath (shape, PathStrokeType (8.0f));

        g.setGradientFill ({ Palette::glass.brighter (0.22f), r.getTopLeft(), Palette::glass.darker (0.55f), r.getBottomRight(), false });
        g.fillPath (shape);
        innerShadow (g, shape, Colours::black.withAlpha (0.7f), 16, { 0, 5 });

        // The mask slopes back towards the tube: shaded at the top, lit along the bottom
        const auto tube = Layout::tube.toFloat();
        for (int i = 0; i < 16; ++i)
        {
            const auto t = (float) i / 15.0f;
            fillVertical (g, tubeShape (tube.expanded (20.0f * (1.0f - t)), 58.0f - 10.0f * t),
                          Palette::glass.darker (0.35f + 2.2f * t), Palette::glass.brighter (0.16f * (1.0f - t)).darker (0.9f * t));
        }

        g.setColour (Palette::ink);
        g.setFont (FontOptions (type (17.0f, "SemiBold")).withKerningFactor (0.02f));
        g.drawText ("Link Drop", r.withTop (r.getBottom() - 40.0f).withTrimmedBottom (10.0f), Justification::centred);
    }
};

//==============================================================================
// The picture tube. Shows the cover and messages, and is what you drag into the DAW.
struct Screen : public Component
{
    void paint (Graphics& g) override
    {
        const auto area = getLocalBounds().toFloat().reduced (2.0f);
        const auto tube = tubeShape (area, 46.0f);

        {
            const Graphics::ScopedSaveState saved (g);
            g.reduceClipRegion (tube);
            drawPicture (g, area);

            for (const auto& tear : tears)
            {
                const Graphics::ScopedSaveState strip (g);
                const auto band = Rectangle<float> (area.getX(), area.getY() + tear.y * area.getHeight(), area.getWidth(), tear.height);
                g.reduceClipRegion (band.toNearestInt());
                drawPicture (g, area.translated (tear.shift, 0.0f));
                g.setColour ((tear.shift > 0.0f ? Colour (0xff35e0ff) : Colour (0xffff3d7f)).withAlpha (tear.noise > 0.0f ? 0.05f : 0.13f));
                g.fillRect (band);

                for (int i = roundToInt (tear.noise * 34.0f); --i >= 0;)
                {
                    g.setColour (Colours::white.withAlpha (0.15f + 0.65f * random.nextFloat()));
                    g.fillRect (band.getX() + random.nextFloat() * band.getWidth(), band.getY() + random.nextFloat() * band.getHeight(),
                                2.0f + 30.0f * random.nextFloat() * random.nextFloat(), 1.2f);
                }
            }

            g.setColour ((bright > 0.0f ? Colours::white : Colours::black).withAlpha (0.5f * std::abs (bright)));
            g.fillRect (area);
            drawMessage (g, area);
        }

        if (hasKeyboardFocus (false))
        {
            g.setColour (Palette::phosphor);
            g.strokePath (tube, PathStrokeType (1.5f));
        }
    }

    // Called for every frame. Between bursts of glitches it leaves the screen alone, so an idle window costs nothing.
    void tick (bool glitching)
    {
        if (framesLeft == 0 && (! glitching || --framesUntilNext > 0))
            return;

        if (framesLeft == 0)
        {
            framesLeft = 7 + random.nextInt (8);
            framesUntilNext = 40 + random.nextInt (80);
            effect = (effect + 1) % 3;      // take turns, so none repeats
        }

        framesLeft = glitching ? framesLeft - 1 : 0;
        tears.clear();
        slip = 0.0f;

        if (framesLeft > 0)     // the last frame of a burst is a clean one
        {
            if (effect == 0)            // the picture tears sideways
                for (int i = 3 + random.nextInt (4); --i >= 0;)
                    tears.push_back ({ random.nextFloat(), 6.0f + 34.0f * random.nextFloat(), 80.0f * (random.nextFloat() - 0.5f), 0.0f });
            else if (effect == 1)       // it loses vertical hold, then settles
                slip = 0.05f * (float) framesLeft;
            else                        // tape tracking noise runs up the screen, worst in its middle
                for (int i = 0; i < 9; ++i)
                {
                    const auto strength = 1.0f - std::abs ((float) i - 4.0f) / 5.0f;
                    tears.push_back ({ (float) framesLeft / 15.0f + 0.013f * (float) i, 5.5f,
                                       strength * (26.0f + 14.0f * random.nextFloat()), strength });
                }
        }

        repaint();
    }

    void mouseDown (const MouseEvent&) override { dragging = false; }

    void mouseDrag (const MouseEvent& e) override
    {
        if (dragging || state.file == File() || e.getDistanceFromDragStart() < 5)
            return;

        dragging = true;
        DragAndDropContainer::performExternalDragDropOfFiles ({ state.file.getFullPathName() }, false, this);
    }

    String getHeadline() const
    {
        if (state.busy && state.progress >= 0.0)
            return state.status + " " + String (roundToInt (state.progress * 100.0)) + "%";

        return state.file == File() ? state.status
                                    : state.file.getFileNameWithoutExtension().upToLastOccurrenceOf (" [", false, false);
    }

    String getDetail() const
    {
        const auto detail = state.file == File() ? String() : "Drag the picture onto a track";
        return state.note.isEmpty() ? detail : detail + "\n" + state.note;
    }

    Grabber::State state;
    float hold = 0.0f, bright = 0.0f;       // the two picture knobs, -1 to 1

private:
    struct Tear { float y, height, shift, noise; };

    void drawPicture (Graphics& g, Rectangle<float> area)
    {
        // Losing vertical hold slips the picture, showing the black bar between frames
        const auto spacing = area.getHeight() + 26.0f;
        const auto offset = (hold * 0.5f + slip) * spacing;
        g.setColour (Colours::black);
        g.fillRect (area);

        for (auto frame : { area.translated (0.0f, offset - spacing), area.translated (0.0f, offset), area.translated (0.0f, offset + spacing) })
            if (g.getClipBounds().toFloat().intersects (frame))
                drawFrame (g, frame);
    }

    void drawFrame (Graphics& g, Rectangle<float> area)
    {
        if (state.cover.isValid())
            return g.drawImage (state.cover, area, RectanglePlacement::stretchToFit);

        if (state.busy)
            return drawStatic (g, area);

        g.setGradientFill ({ Palette::tube, area.getCentreX(), area.getCentreY() - 30.0f, Palette::tube.darker (2.2f), area.getX() - 30.0f, area.getBottom(), true });
        g.fillRect (area);
        drawTestCard (g, area);
    }

    void drawStatic (Graphics& g, Rectangle<float> area)
    {
        Image snow (Image::ARGB, 248, 191, false);
        {
            Image::BitmapData pixels (snow, Image::BitmapData::writeOnly);
            const auto band = random.nextInt (snow.getHeight());

            for (int y = 0; y < snow.getHeight(); ++y)
                for (int x = 0; x < snow.getWidth(); ++x)
                {
                    const auto level = random.nextFloat();
                    const auto v = 0.07f + 0.42f * level * level + (std::abs (y - band) < 9 ? 0.07f : 0.0f);
                    pixels.setPixelColour (x, y, Colour::fromFloatRGBA (v * 0.94f, v, v * 0.98f, 1.0f));
                }
        }
        g.drawImage (snow, area, RectanglePlacement::stretchToFit);
    }

    static void drawTestCard (Graphics& g, Rectangle<float> area)
    {
        const Graphics::ScopedSaveState saved (g);
        g.reduceClipRegion (area.toNearestInt());
        const auto c = area.getCentre();
        const auto step = area.getHeight() / 12.0f;

        g.setColour (Palette::phosphor.withAlpha (0.10f));
        for (int i = -9; i <= 9; ++i)
        {
            g.fillRect (c.x + (float) i * step - 0.5f, area.getY(), 1.0f, area.getHeight());
            g.fillRect (area.getX(), c.y + (float) i * step - 0.5f, area.getWidth(), 1.0f);
        }

        g.setColour (Palette::phosphor.withAlpha (0.38f));
        const auto circle = Rectangle<float> (step * 9.0f, step * 9.0f).withCentre (c);
        g.drawEllipse (circle, 1.4f);
        g.drawEllipse (circle.reduced (step * 3.5f), 1.4f);
        g.fillRect (c.x - 0.7f, circle.getY(), 1.4f, circle.getHeight());
        g.fillRect (circle.getX(), c.y - 0.7f, circle.getWidth(), 1.4f);

        // Grey steps through the middle of the circle, as on a broadcast card
        const auto bar = Rectangle<float> (step * 6.0f, step).withCentre ({ c.x, c.y - step * 2.5f });
        for (int i = 0; i < 6; ++i)
        {
            g.setColour (Palette::phosphor.withAlpha (0.16f + 0.12f * (float) i));
            g.fillRect (bar.withWidth (step).translated ((float) i * step, 0.0f));
        }
    }

    void drawMessage (Graphics& g, Rectangle<float> area)
    {
        g.setGradientFill (ColourGradient::vertical (Colours::transparentBlack, area.getY() + area.getHeight() * 0.48f,
                                                     Colours::black.withAlpha (0.88f), area.getBottom() - 20.0f));
        g.fillRect (area);

        auto text = area.reduced (38.0f, 34.0f);

        if (state.busy)
        {
            auto bar = text.removeFromBottom (3.0f);
            text.removeFromBottom (12.0f);
            g.setColour (Palette::phosphor.withAlpha (0.25f));
            g.fillRect (bar);
            g.setColour (Palette::phosphor);
            g.fillRect (bar.withWidth (bar.getWidth() * (float) jmax (0.0, state.progress)));
        }

        auto lines = StringArray::fromLines (getDetail());
        lines.removeEmptyStrings();
        g.setColour (Palette::phosphor.withAlpha (0.86f));
        g.setFont (type (15.0f));

        for (int i = lines.size(); --i >= 0;)
            g.drawFittedText (lines[i], text.removeFromBottom (21.0f).toNearestInt(), Justification::centredLeft, 1);

        text.removeFromBottom (lines.isEmpty() ? 0.0f : 5.0f);

        g.setColour (state.failed ? Palette::warning : Palette::phosphor);
        g.setFont (type (state.failed ? 19.0f : 25.0f, "SemiBold"));
        g.drawFittedText (getHeadline(), text.toNearestInt(), Justification::bottomLeft, 4, 1.0f);
    }

    Random random;
    std::vector<Tear> tears;
    float slip = 0.0f;
    int framesLeft = 0, framesUntilNext = 40, effect = 0;
    bool dragging = false;
};

//==============================================================================
// Scan lines, the tube's shaded edge and reflections. Cached, because the screen beneath can redraw often.
struct Reflections : public Component
{
    Reflections() { setBufferedToImage (true); setInterceptsMouseClicks (false, false); }

    void paint (Graphics& g) override
    {
        const auto shape = Cabinet::glassShape();
        const auto r = shape.getBounds();
        g.reduceClipRegion (shape);

        const auto face = Layout::tube.toFloat().reduced (2.0f);
        const auto edge = tubeShape (face, 46.0f);
        {
            const Graphics::ScopedSaveState saved (g);
            g.reduceClipRegion (edge);
            g.setColour (Colours::black.withAlpha (0.16f));
            for (auto y = face.getY(); y < face.getBottom(); y += 2.5f)
                g.fillRect (face.getX(), y, face.getWidth(), 1.0f);
        }
        innerShadow (g, edge, Colours::black.withAlpha (0.85f), 26, {});
        g.setColour (Colours::black);
        g.strokePath (edge, PathStrokeType (2.0f));

        // Light rolling over the top of the tube
        const auto tube = Layout::tube.toFloat().reduced (5.0f);
        fillVertical (g, tubeShape (tube.withHeight (tube.getHeight() * 0.42f), 44.0f), Colours::white.withAlpha (0.09f), Colours::white.withAlpha (0.0f));

        // A window, reflected across the flat glass
        for (auto [x, width, alpha] : { std::tuple { 0.60f, 0.17f, 0.075f }, std::tuple { 0.79f, 0.045f, 0.055f } })
        {
            Path pane;
            const auto left = r.getX() + r.getWidth() * x, w = r.getWidth() * width, lean = r.getHeight() * 0.42f;
            pane.addQuadrilateral (left, r.getY(), left + w, r.getY(), left + w - lean, r.getBottom(), left - lean, r.getBottom());
            fillVertical (g, pane, Colours::white.withAlpha (alpha), Colours::white.withAlpha (alpha * 0.15f));
        }

        g.setColour (Colours::white.withAlpha (0.16f));
        g.strokePath (shape, PathStrokeType (1.6f));
    }
};

//==============================================================================
// Red while working or after a failure, green when there's a file to drag
struct Lamp : public Component
{
    explicit Lamp (const Grabber::State& s) : state (s) { setInterceptsMouseClicks (false, false); }

    void paint (Graphics& g) override
    {
        const auto lamp = Rectangle<float> (9.0f, 9.0f).withCentre (getLocalBounds().toFloat().getCentre());
        const auto on = state.busy || state.failed || state.file != File();
        const auto colour = ! on ? Colour (0xff3b2626) : state.file != File() ? Palette::lampReady : Palette::lampBusy;

        if (on)
        {
            g.setGradientFill ({ colour.withAlpha (0.55f), lamp.getCentre(), colour.withAlpha (0.0f), lamp.getCentre().translated (17.0f, 0.0f), true });
            g.fillEllipse (lamp.expanded (13.0f));
        }

        g.setColour (Colours::black);
        g.fillEllipse (lamp.expanded (2.0f));
        g.setGradientFill ({ colour.brighter (on ? 0.7f : 0.2f), lamp.getCentre().translated (-1.5f, -2.0f), colour, lamp.getBottomRight(), true });
        g.fillEllipse (lamp);
    }

    const Grabber::State& state;
};

//==============================================================================
struct Look : public LookAndFeel_V4
{
    Look() { setDefaultSansSerifTypefaceName ("Bahnschrift"); }

    void fillTextEditorBackground (Graphics&, int, int, TextEditor&) override {}

    void drawTextEditorOutline (Graphics& g, int w, int h, TextEditor& e) override
    {
        if (e.hasKeyboardFocus (true))
            drawFocusRing (g, Rectangle<int> (w, h).toFloat().reduced (1.0f), 6.0f);
    }

    static void drawCaption (Graphics& g, const String& text, Rectangle<int> area)
    {
        g.setColour (Palette::ink);
        g.setFont (type (13.0f));
        g.drawText (text, area.removeFromBottom (16), Justification::centred);
    }

    void drawRotarySlider (Graphics& g, int x, int y, int w, int h, float position, float start, float end, Slider& s) override
    {
        const Rectangle<int> area (x, y, w, h);
        drawCaption (g, s.getName(), area);
        const Point<float> c ((float) area.getCentreX(), (float) y + 28.0f);
        const auto angle = start + position * (end - start);

        for (int i = 0; i <= 10; ++i)
        {
            const auto a = start + (float) i * (end - start) / 10.0f;
            g.setColour (Palette::ink.withAlpha (i % 5 == 0 ? 0.9f : 0.4f));
            g.drawLine ({ c.getPointOnCircumference (23.0f, a), c.getPointOnCircumference (26.0f, a) }, 1.2f);
        }

        const auto body = Rectangle<float> (38.0f, 38.0f).withCentre (c);
        Path round;
        round.addEllipse (body);
        DropShadow (Colours::black.withAlpha (0.75f), 10, { 0, 5 }).drawForPath (g, round);
        fillVertical (g, round, Colour (0xff3c3d40), Colour (0xff0d0e0f));

        for (int i = 0; i < 40; ++i)        // knurled grip
        {
            const auto a = angle + MathConstants<float>::twoPi * (float) i / 40.0f;
            g.setColour (Colours::white.withAlpha (0.05f + 0.15f * jmax (0.0f, std::cos (a))));
            g.drawLine ({ c.getPointOnCircumference (15.5f, a), c.getPointOnCircumference (18.6f, a) }, 1.0f);
        }

        Path cap;
        cap.addEllipse (body.reduced (4.5f));
        fillVertical (g, cap, Colour (0xff56585c), Colour (0xff1f2022));
        cap.clear();
        cap.addEllipse (body.reduced (5.7f));
        fillVertical (g, cap, Colour (0xff36383b), Colour (0xff292a2d));

        g.setColour (Palette::ink);
        g.drawLine ({ c.getPointOnCircumference (6.0f, angle), c.getPointOnCircumference (12.0f, angle) }, 2.2f);

        if (s.hasKeyboardFocus (true))
            drawFocusRing (g, body.expanded (2.0f), 21.0f);
    }
};

struct Knob : public Slider
{
    explicit Knob (const String& name) : Slider (RotaryHorizontalVerticalDrag, NoTextBox)
    {
        setName (name);
        setTitle (name);
        setRange (-1.0, 1.0);
        setDoubleClickReturnValue (true, 0.0);
        setMouseCursor (MouseCursor::UpDownResizeCursor);
    }
};

// The front panel's keys and switches. Pale keys start something; the power key is only for show.
struct PanelButton : public Button
{
    enum Kind { mainKey, enterKey, roundButton, powerKey, slideSwitch };

    explicit PanelButton (Kind k) : Button ({}), kind (k) {}

    void paintButton (Graphics& g, bool over, bool down) override
    {
        const auto area = getLocalBounds();

        if (kind == slideSwitch)
            return paintSwitch (g, area, over);

        const auto key = kind == mainKey || (kind == enterKey && isEnabled()), square = kind != roundButton;
        const auto well = square ? area.toFloat().reduced (4.0f)
                              : Rectangle<float> (34.0f, 34.0f).withCentre ({ (float) area.getCentreX(), 28.0f });
        const auto corner = square ? 8.0f : 17.0f;
        drawRecess (g, rounded (well, corner), Colour (0xff0b0c0d));

        const auto cap = well.reduced (3.0f).translated (0.0f, down ? 0.5f : -1.0f);
        const auto shape = rounded (cap, corner - 2.5f);
        auto colour = (key ? Palette::key : Colour (0xff46484c)).brighter (over && isEnabled() ? 0.12f : 0.0f);

        if (! isEnabled())
            colour = colour.darker (0.5f);

        if (! down)
            DropShadow (Colours::black.withAlpha (0.8f), 6, { 0, 3 }).drawForPath (g, shape);

        fillVertical (g, shape, colour.brighter (0.25f), colour.darker (0.32f));
        fillVertical (g, rounded (cap.reduced (1.3f), corner - 3.5f), colour, colour.darker (key ? 0.08f : 0.3f));

        if (kind == mainKey)
        {
            g.setColour (Colour (0xff1c1d1f));
            g.setFont (type (18.0f, "SemiBold"));
            g.drawText (getButtonText(), cap, Justification::centred);
        }
        else if (kind == enterKey)
        {
            Path symbol;    // the arrow from a keyboard's Enter key
            const auto c = cap.getCentre();
            symbol.startNewSubPath (c.x + 7.0f, c.y - 6.0f);  symbol.lineTo (c.x + 7.0f, c.y + 2.0f);  symbol.lineTo (c.x - 6.5f, c.y + 2.0f);
            symbol.startNewSubPath (c.x - 2.5f, c.y - 2.5f);  symbol.lineTo (c.x - 7.0f, c.y + 2.0f);  symbol.lineTo (c.x - 2.5f, c.y + 6.5f);
            g.setColour (isEnabled() ? Colour (0xff1c1d1f) : Palette::ink.withAlpha (0.35f));
            g.strokePath (symbol, PathStrokeType (2.0f));
        }
        else if (kind == powerKey)
        {
            Path symbol;
            const auto c = cap.getCentre();
            symbol.addCentredArc (c.x, c.y + 1.0f, 9.5f, 9.5f, 0.0f, 0.65f, MathConstants<float>::twoPi - 0.65f, true);
            symbol.startNewSubPath (c.x, c.y - 11.0f);  symbol.lineTo (c.x, c.y - 1.0f);
            g.setColour (Palette::ink);
            g.strokePath (symbol, PathStrokeType (2.4f, PathStrokeType::curved, PathStrokeType::rounded));
        }
        else
        {
            Path arrow;     // "opens elsewhere"
            const auto c = cap.getCentre();
            arrow.startNewSubPath (c.x - 4.0f, c.y + 4.0f);  arrow.lineTo (c.x + 4.0f, c.y - 4.0f);
            arrow.startNewSubPath (c.x - 2.5f, c.y - 4.0f);  arrow.lineTo (c.x + 4.0f, c.y - 4.0f);  arrow.lineTo (c.x + 4.0f, c.y + 2.5f);
            g.setColour (Palette::ink.withAlpha (isEnabled() ? 1.0f : 0.35f));
            g.strokePath (arrow, PathStrokeType (1.8f));
            Look::drawCaption (g, getButtonText(), area);
        }

        if (hasKeyboardFocus (true))
            drawFocusRing (g, well.expanded (1.5f), corner + 1.5f);
    }

private:
    void paintSwitch (Graphics& g, Rectangle<int> area, bool over)
    {
        const auto slot = Rectangle<float> (20.0f, 38.0f).withCentre ({ (float) area.getCentreX(), 28.0f });
        drawRecess (g, rounded (slot, 4.0f), Colour (0xff0b0c0d));

        const auto on = getToggleState();
        const auto thumb = slot.reduced (2.5f).withHeight (17.0f).translated (0.0f, on ? 0.0f : 16.0f);
        const auto shape = rounded (thumb, 2.5f);
        DropShadow (Colours::black.withAlpha (0.8f), 5, { 0, 2 }).drawForPath (g, shape);
        const auto colour = (on ? Palette::key : Colour (0xff5a5c60)).brighter (over ? 0.12f : 0.0f);
        fillVertical (g, shape, colour.brighter (0.2f), colour.darker (0.3f));

        for (int i = 0; i < 3; ++i)     // grip ridges
        {
            g.setColour (Colours::black.withAlpha (0.45f));
            g.fillRect (thumb.getX() + 3.0f, thumb.getY() + 4.5f + 3.5f * (float) i, thumb.getWidth() - 6.0f, 1.2f);
        }

        Look::drawCaption (g, getButtonText(), area);

        if (hasKeyboardFocus (true))
            drawFocusRing (g, slot.expanded (2.0f), 5.0f);
    }

    const Kind kind;
};

//==============================================================================
class Editor : public AudioProcessorEditor, private Timer
{
public:
    Editor (AudioProcessor& p, Grabber& g, std::atomic<bool>& glitchSetting)
        : AudioProcessorEditor (p), grabber (g), glitching (glitchSetting)
    {
        setLookAndFeel (&look);

        link.setTitle ("Link");
        link.setFont (type (16.0f));
        link.setJustification (Justification::centredLeft);
        link.setIndents (12, 0);
        link.setTextToShowWhenEmpty ("Link to a song or video", Palette::ink.withAlpha (0.6f));
        link.setColour (TextEditor::textColourId, Palette::ink);
        link.onReturnKey = [this] { submit(); };
        link.onTextChange = [this] { updateEnter(); };

        enter.setTitle ("Get this link");
        enter.onClick = link.onReturnKey;

        paste.onClick = [this]
        {
            if (! grabber.getState().busy)
            {
                link.setText (SystemClipboard::getTextFromClipboard().trim(), false);
                submit();
                pasted = Time::getMillisecondCounter();
            }
            else if (Time::getMillisecondCounter() - pasted > (uint32) MouseEvent::getDoubleClickTimeout())      // not the second half of a double-click
                grabber.cancel();

            refresh();
        };

        // Decoration, so keep it away from the keyboard and screen readers
        power.setWantsKeyboardFocus (false);
        power.setAccessible (false);

        glitch.setButtonText ("Glitch");
        glitch.setTitle ("Screen glitches");
        glitch.setClickingTogglesState (true);
        glitch.setToggleState (glitching, dontSendNotification);
        glitch.onClick = [this] { glitching = glitch.getToggleState(); };

        folder.setButtonText ("Folder");
        folder.setTitle ("Show in folder");
        folder.onClick = [this] { screen.state.file.revealToUser(); };
        hold.onValueChange = [this] { screen.hold = (float) hold.getValue(); screen.repaint(); };
        bright.onValueChange = [this] { screen.bright = (float) bright.getValue(); screen.repaint(); };

        const auto scale = scaleToFit();

        for (auto* c : std::initializer_list<Component*> { &cabinet, &screen, &reflections, &lamp, &power, &link, &enter, &hold, &bright, &glitch, &folder, &paste })
        {
            c->setTransform (AffineTransform::scale (scale));
            addAndMakeVisible (c);
        }

        setOpaque (true);
        setSize (roundToInt (Layout::width * scale), roundToInt (Layout::height * scale));
        refresh();
        startTimerHz (20);
    }

    ~Editor() override { setLookAndFeel (nullptr); }

    void paint (Graphics& g) override { g.fillAll (Palette::casing); }

    void resized() override
    {
        for (auto* c : std::initializer_list<Component*> { &cabinet, &reflections })
            c->setBounds (0, 0, Layout::width, Layout::height);

        screen.setBounds (Layout::tube);
        lamp.setBounds (Layout::lamp);
        power.setBounds (Layout::power);
        link.setBounds (Layout::link.withTrimmedRight (42));
        enter.setBounds (Layout::link.withTrimmedLeft (Layout::link.getWidth() - 44));

        auto controls = Rectangle<int> (350, Layout::controlsY - 28, 220, 78);
        for (auto* c : std::initializer_list<Component*> { &hold, &bright, &glitch, &folder })
            c->setBounds (controls.removeFromLeft (55));

        paste.setBounds (574, Layout::controlsY - 30, 104, 60);
    }

private:
    // Smaller on short screens, such as a 1080p laptop at 150%, leaving room for the title bars around it
    static float scaleToFit()
    {
        const auto* display = Desktop::getInstance().getDisplays().getDisplayForPoint (Desktop::getMousePosition().toFloat());
        return display == nullptr ? 1.0f : jlimit (0.5f, 1.0f, (display->userBounds.getHeight() - 60.0f) / (float) Layout::height);
    }

    void timerCallback() override
    {
        refresh();
        screen.tick (glitching);

        if (glitch.getToggleState() != glitching)       // a project was loaded while the window was open
            glitch.setToggleState (glitching, dontSendNotification);
    }

    void submit()
    {
        link.setCaretPosition (0);      // show the start of a long link, not its end
        grabber.start (link.getText());
        updateEnter();
        refresh();
    }

    void updateEnter() { enter.setEnabled (link.getText().trim().isNotEmpty() && ! grabber.getState().busy); }

    void refresh()
    {
        const auto s = grabber.getState();
        const auto& old = screen.state;
        const auto changed = s.busy != old.busy || s.status != old.status || s.note != old.note || s.file != old.file;

        if (! s.busy && ! changed && screen.getTitle().isNotEmpty())
            return;

        screen.state = s;
        screen.setTitle (screen.getHeadline() + "\n" + screen.getDetail());
        screen.setMouseCursor (s.file == File() ? MouseCursor::NormalCursor : MouseCursor::DraggingHandCursor);
        paste.setButtonText (s.busy ? "Cancel" : "Paste");
        paste.setTitle (s.busy ? "Cancel" : "Paste link");
        folder.setEnabled (s.file != File());
        updateEnter();
        screen.repaint();
        lamp.repaint();
    }

    Look look;
    Grabber& grabber;
    std::atomic<bool>& glitching;
    uint32 pasted = 0;
    Cabinet cabinet;
    Screen screen;
    Reflections reflections;
    Lamp lamp { screen.state };
    TextEditor link;
    Knob hold { "V hold" }, bright { "Bright" };
    PanelButton paste { PanelButton::mainKey }, folder { PanelButton::roundButton }, power { PanelButton::powerKey },
                enter { PanelButton::enterKey }, glitch { PanelButton::slideSwitch };
};

//==============================================================================
class Processor : public AudioProcessor
{
public:
    Processor() : AudioProcessor (buses()) {}

    const String getName() const override { return JucePlugin_Name; }
    void prepareToPlay (double, int) override {}
    void releaseResources() override {}
    void processBlock (AudioBuffer<float>&, MidiBuffer&) override {}     // audio passes through untouched

    bool isBusesLayoutSupported (const BusesLayout& b) const override
    {
        const auto out = b.getMainOutputChannelSet();
        return (isApp() || out == b.getMainInputChannelSet()) && (out == AudioChannelSet::mono() || out == AudioChannelSet::stereo());
    }

    bool hasEditor() const override { return true; }
    AudioProcessorEditor* createEditor() override { return new Editor (*this, grabber, glitching); }
    bool acceptsMidi() const override { return false; }
    bool producesMidi() const override { return false; }
    double getTailLengthSeconds() const override { return 0.0; }
    int getNumPrograms() override { return 1; }
    int getCurrentProgram() override { return 0; }
    void setCurrentProgram (int) override {}
    const String getProgramName (int) override { return {}; }
    void changeProgramName (int, const String&) override {}
    void getStateInformation (MemoryBlock& data) override { data.append (glitching ? "1" : "0", 1); }
    void setStateInformation (const void* data, int size) override { if (size > 0) glitching = *static_cast<const char*> (data) != '0'; }

private:
    static bool isApp() { return JUCEApplicationBase::isStandaloneApp(); }

    // The app has no sound to pass through, and with an input JUCE shows a warning about feedback.
    static BusesProperties buses()
    {
        const auto output = BusesProperties().withOutput ("Output", AudioChannelSet::stereo());
        return isApp() ? output : output.withInput ("Input", AudioChannelSet::stereo());
    }

    Grabber grabber;
    std::atomic<bool> glitching { true };
};

AudioProcessor* JUCE_CALLTYPE createPluginFilter() { return new Processor(); }
