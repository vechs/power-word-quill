cmake_minimum_required(VERSION 3.20)
project(CallWhisper LANGUAGES C CXX)

set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
set(WHISPER_BUILD_EXAMPLES OFF CACHE BOOL "" FORCE)
set(WHISPER_BUILD_TESTS OFF CACHE BOOL "" FORCE)
set(WHISPER_BUILD_SERVER OFF CACHE BOOL "" FORCE)
set(GGML_NATIVE OFF CACHE BOOL "" FORCE)
# CI chooses compiler launchers explicitly. Otherwise ggml automatically
# enables whichever ccache or sccache it finds, even on a clean build.
if(DEFINED ENV{GITHUB_ACTIONS})
    set(GGML_CCACHE OFF CACHE BOOL "" FORCE)
endif()

if(APPLE)
    set(GGML_METAL ON CACHE BOOL "" FORCE)
    set(GGML_METAL_EMBED_LIBRARY ON CACHE BOOL "" FORCE)
    set(GGML_ACCELERATE ON CACHE BOOL "" FORCE)
endif()

add_subdirectory("${WHISPER_SOURCE}" whisper EXCLUDE_FROM_ALL)
add_library(CallWhisper SHARED CallWhisper.cpp)
target_compile_features(CallWhisper PRIVATE cxx_std_17)
target_link_libraries(CallWhisper PRIVATE whisper)

# The generated matrix-multiply shaders alone can exhaust a 4 GiB VM in
# clang. Keep upstream generation intact and compile whole arrays in batches.
if(TARGET ggml-vulkan)
    get_target_property(shader_dir ggml-vulkan BINARY_DIR)
    set(shader "${shader_dir}/mul_mm.comp.cpp")
    set_source_files_properties("${shader}" TARGET_DIRECTORY ggml-vulkan
        PROPERTIES HEADER_FILE_ONLY ON)
    set(parts)
    foreach(i RANGE 1 8)
        list(APPEND parts "${shader_dir}/mul_mm_part_${i}.cpp")
    endforeach()
    set(splitter "${CMAKE_CURRENT_SOURCE_DIR}/split-shaders.py")
    add_custom_command(OUTPUT ${parts}
        COMMAND python3 "${splitter}" "${shader}" ${parts}
        DEPENDS "${shader}" "${shader_dir}/ggml-vulkan-shaders.hpp" "${splitter}" VERBATIM)
    target_sources(CallWhisper PRIVATE ${parts})
endif()

if(APPLE)
    set_target_properties(CallWhisper PROPERTIES INSTALL_NAME_DIR "@rpath" BUILD_WITH_INSTALL_NAME_DIR YES)
endif()

if(WIN32)
    # Export the exact interface used by crates/quill_core/src/whisper.rs. This includes
    # seven C functions linked into the adapter from the static whisper library.
    target_sources(CallWhisper PRIVATE CallWhisper.def)
endif()
