cmake_minimum_required(VERSION 3.20)
project(CallWhisper LANGUAGES C CXX)

set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
set(WHISPER_BUILD_EXAMPLES OFF CACHE BOOL "" FORCE)
set(WHISPER_BUILD_TESTS OFF CACHE BOOL "" FORCE)
set(WHISPER_BUILD_SERVER OFF CACHE BOOL "" FORCE)
set(GGML_NATIVE OFF CACHE BOOL "" FORCE)

if(APPLE)
    set(GGML_METAL ON CACHE BOOL "" FORCE)
    set(GGML_METAL_EMBED_LIBRARY ON CACHE BOOL "" FORCE)
    set(GGML_ACCELERATE ON CACHE BOOL "" FORCE)
endif()

add_subdirectory("${WHISPER_SOURCE}" whisper EXCLUDE_FROM_ALL)

add_library(CallWhisper SHARED CallWhisper.cpp)
target_compile_features(CallWhisper PRIVATE cxx_std_17)
target_link_libraries(CallWhisper PRIVATE whisper)
if(APPLE)
    set_target_properties(CallWhisper PROPERTIES INSTALL_NAME_DIR "@rpath" BUILD_WITH_INSTALL_NAME_DIR YES)
endif()

if(WIN32)
    # Export the exact interface used by Backend/src/whisper.rs. This includes
    # seven C functions linked into the adapter from the static whisper library.
    target_sources(CallWhisper PRIVATE CallWhisper.def)
endif()
