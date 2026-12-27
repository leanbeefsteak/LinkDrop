// Checks the finished plugin the way a DAW and a person would use it.
//   LinkDropCheck plugin "...\Link Drop.vst3" URL WAV      load it, check the sound is untouched, then press Paste
//   LinkDropCheck app "...\Link Drop.exe" URL WAV          start the standalone app, then press Paste
// WAV is the file that pressing Paste should save.
#include <juce_audio_processors/juce_audio_processors.h>
#include <iostream>
#include <windows.h>

using namespace juce;

static int fail (const String& why)
{
    std::cout << "FAILED: " << why << std::endl;
    return 1;
}

static void wait (int ms)
{
    MessageManager::getInstance()->runDispatchLoopUntil (ms);
}

// The Paste button is at (626, 611) in the 700 x 680 window, which is drawn smaller on short screens. Any title bar is above that.
static void pressPaste (HWND window, const String& url)
{
    // Clicks don't count on a window that's covered by another one.
    SetWindowPos (GetAncestor (window, GA_ROOT), HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    SystemClipboard::copyTextToClipboard (url);
    RECT r {};
    GetClientRect (window, &r);
    const auto scale = r.right / 700.0;
    const auto at = MAKELPARAM (roundToInt (626 * scale), roundToInt (r.bottom - (680 - 611) * scale));
    PostMessage (window, WM_MOUSEMOVE, 0, at);

    for (int i = 0; i < 2; ++i)     // twice, because people double-click, and Paste turns into Cancel
    {
        PostMessage (window, WM_LBUTTONDOWN, MK_LBUTTON, at);
        PostMessage (window, WM_LBUTTONUP, 0, at);
        wait (150);
    }
}

static bool saves (const File& wav)
{
    for (int i = 0; i < 120 && ! wav.existsAsFile(); ++i)
        wait (500);

    wait (1000);
    return wav.existsAsFile();
}

static int checkPlugin (const String& path, const String& url, const File& wav)
{
    VST3PluginFormat format;
    OwnedArray<PluginDescription> found;
    format.findAllTypesForFile (found, path);

    if (found.size() != 1)
        return fail ("expected one plugin, found " + String (found.size()));

    for (const auto rate : { 44100.0, 96000.0 })
    {
        String error;
        const auto plugin = format.createInstanceFromDescription (*found[0], rate, 512, error);

        if (plugin == nullptr)
            return fail (error);

        plugin->prepareToPlay (rate, 512);
        AudioBuffer<float> sound (2, 512), before;
        MidiBuffer midi;
        Random random (1);

        for (int c = 0; c < 2; ++c)
            for (int i = 0; i < 512; ++i)
                sound.setSample (c, i, random.nextFloat() - 0.5f);

        before.makeCopyOf (sound);
        plugin->processBlock (sound, midi);

        for (int c = 0; c < 2; ++c)
            for (int i = 0; i < 512; ++i)
                if (! exactlyEqual (sound.getSample (c, i), before.getSample (c, i)))
                    return fail ("the plugin changed the sound");

        if (rate < 96000.0)
            continue;

        const std::unique_ptr<AudioProcessorEditor> editor (plugin->createEditorIfNeeded());

        if (editor == nullptr)
            return fail ("the plugin has no window");

        editor->addToDesktop (0);
        editor->setVisible (true);
        wait (1500);

        // The plugin's own window is the innermost one inside the host's.
        auto window = (HWND) editor->getWindowHandle();
        while (const auto child = GetWindow (window, GW_CHILD))
            window = child;

        pressPaste (window, url);

        if (! saves (wav))
            return fail ("pressing Paste in the plugin didn't save a WAV");

        plugin->releaseResources();
    }

    std::cout << "The plugin loads, leaves the sound alone and opens its window" << std::endl;
    return 0;
}

static int checkApp (const String& path, const String& url, const File& wav)
{
    ChildProcess app;

    if (! app.start (StringArray { path }))
        return fail ("the app didn't start");

    // The app replaces its first window while starting, so wait for one that's still there 1.5 seconds later.
    HWND window = nullptr, before = nullptr;
    for (int i = 0; i < 20 && (window == nullptr || window != before); ++i)
    {
        wait (1500);
        before = std::exchange (window, FindWindowW (nullptr, L"Link Drop"));
    }

    if (window == nullptr)
        return fail ("the app has no window");

    pressPaste (window, url);
    const auto saved = saves (wav), running = app.isRunning();
    app.kill();

    if (! saved)
        return fail ("pressing Paste in the app didn't save a WAV");

    if (! running)
        return fail ("the app stopped by itself");

    std::cout << "The app starts and opens its window" << std::endl;
    return 0;
}

int main (int count, char** values)
{
    if (count != 5)
        return fail ("expected: plugin|app, path, URL, WAV");

    ScopedJuceInitialiser_GUI gui;
    const auto path = String::fromUTF8 (values[2]), url = String::fromUTF8 (values[3]), wav = String::fromUTF8 (values[4]);
    return String (values[1]) == "plugin" ? checkPlugin (path, url, File (wav)) : checkApp (path, url, File (wav));
}
