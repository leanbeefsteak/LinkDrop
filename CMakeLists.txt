cmake_minimum_required(VERSION 3.22)
set(LINKDROP_VERSION "1.0.0" CACHE STRING "Version number")
option(LINKDROP_TESTS "Also build the program that checks the finished plugin" OFF)
project(LinkDrop VERSION ${LINKDROP_VERSION} LANGUAGES C CXX)

# Build Microsoft's runtime in, so the plugin loads on PCs that don't have it installed.
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")

include(FetchContent)
FetchContent_Declare(JUCE
    GIT_REPOSITORY https://github.com/juce-framework/JUCE.git
    GIT_TAG 9.0.7
    GIT_SHALLOW TRUE)
FetchContent_MakeAvailable(JUCE)

juce_add_plugin(LinkDrop
    COMPANY_NAME "Link Drop"
    BUNDLE_ID com.linkdrop.plugin
    PLUGIN_MANUFACTURER_CODE Lnkd
    PLUGIN_CODE Drp1
    FORMATS VST3 Standalone
    VST3_CATEGORIES Fx Tools
    EDITOR_WANTS_KEYBOARD_FOCUS TRUE
    PRODUCT_NAME "Link Drop"
    # The small drawing is used for icons up to its own width, 64 pixels.
    ICON_BIG "${CMAKE_CURRENT_SOURCE_DIR}/logo/icon.svg"
    ICON_SMALL "${CMAKE_CURRENT_SOURCE_DIR}/logo/icon-small.svg")

juce_add_binary_data(LinkDropData SOURCES Source/grab.py)

target_sources(LinkDrop PRIVATE Source/Plugin.cpp)
target_compile_features(LinkDrop PRIVATE cxx_std_17)
target_compile_definitions(LinkDrop PUBLIC
    JUCE_WEB_BROWSER=0
    JUCE_USE_CURL=0
    JUCE_VST3_CAN_REPLACE_VST2=0)
target_link_libraries(LinkDrop
    PRIVATE LinkDropData juce::juce_audio_utils
    PUBLIC juce::juce_recommended_config_flags juce::juce_recommended_warning_flags)

if(LINKDROP_TESTS)
    juce_add_console_app(LinkDropCheck)
    target_sources(LinkDropCheck PRIVATE tests/check_plugin.cpp)
    target_compile_features(LinkDropCheck PRIVATE cxx_std_17)
    target_compile_definitions(LinkDropCheck PRIVATE JUCE_PLUGINHOST_VST3=1 JUCE_WEB_BROWSER=0 JUCE_USE_CURL=0
                               JUCE_MODAL_LOOPS_PERMITTED=1)
    target_link_libraries(LinkDropCheck PRIVATE juce::juce_audio_processors juce::juce_recommended_config_flags)
endif()
