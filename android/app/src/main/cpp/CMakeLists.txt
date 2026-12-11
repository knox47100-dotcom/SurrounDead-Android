cmake_minimum_required(VERSION 3.22.1)
project(surroundead_android_runtime LANGUAGES CXX)

# Build the same Rust translator/runtime crate for Android arm64 and link it
# into the JNI library. This is the real bridge; host-only Rust tests are not
# treated as Android integration.
get_filename_component(PROJECT_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/../../../../.." ABSOLUTE)
set(RUST_TARGET "aarch64-linux-android")
set(RUST_MANIFEST "${PROJECT_ROOT}/translator/Cargo.toml")
set(RUST_TARGET_DIR "${PROJECT_ROOT}/translator/target")
set(RUST_STATIC_LIBRARY "${RUST_TARGET_DIR}/${RUST_TARGET}/release/libsurroundead_x64_inspector.a")

if(CMAKE_HOST_SYSTEM_NAME STREQUAL "Linux")
    set(NDK_HOST_TAG "linux-x86_64")
elseif(CMAKE_HOST_SYSTEM_NAME STREQUAL "Darwin")
    set(NDK_HOST_TAG "darwin-x86_64")
else()
    message(FATAL_ERROR "Rust Android runtime build currently supports Linux/macOS build hosts only.")
endif()
set(RUST_LINKER "${CMAKE_ANDROID_NDK}/toolchains/llvm/prebuilt/${NDK_HOST_TAG}/bin/aarch64-linux-android26-clang")
if(NOT EXISTS "${RUST_LINKER}")
    message(FATAL_ERROR "Rust Android linker not found: ${RUST_LINKER}")
endif()

file(GLOB_RECURSE RUST_RUNTIME_SOURCES CONFIGURE_DEPENDS
    "${PROJECT_ROOT}/translator/src/*.rs")
add_custom_command(
    OUTPUT "${RUST_STATIC_LIBRARY}"
    COMMAND ${CMAKE_COMMAND} -E env
        "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=${RUST_LINKER}"
        "CC_aarch64_linux_android=${CMAKE_ANDROID_NDK}/toolchains/llvm/prebuilt/${NDK_HOST_TAG}/bin/aarch64-linux-android26-clang"
        "CXX_aarch64_linux_android=${CMAKE_ANDROID_NDK}/toolchains/llvm/prebuilt/${NDK_HOST_TAG}/bin/aarch64-linux-android26-clang++"
        "BINDGEN_EXTRA_CLANG_ARGS=--target=aarch64-linux-android26 --sysroot=${CMAKE_ANDROID_NDK}/toolchains/llvm/prebuilt/${NDK_HOST_TAG}/sysroot"
        "CMAKE_TOOLCHAIN_FILE=${CMAKE_ANDROID_NDK}/build/cmake/android.toolchain.cmake"
        "ANDROID_ABI=arm64-v8a"
        "ANDROID_PLATFORM=android-26"
        # Android consumes the static library only. The crate also has a host CLI in src/main.rs;
        # building every Cargo target tries to link that executable against -lpthread,
        # which is not a standalone NDK library (pthread is provided by bionic).
        cargo build --lib --no-default-features --manifest-path "${RUST_MANIFEST}" --target ${RUST_TARGET} --release
    WORKING_DIRECTORY "${PROJECT_ROOT}/translator"
    DEPENDS "${RUST_MANIFEST}" "${PROJECT_ROOT}/translator/Cargo.lock" ${RUST_RUNTIME_SOURCES}
    COMMENT "Building SurrounDead Rust translator/runtime for Android arm64"
    VERBATIM
)
add_custom_target(surroundead_rust_runtime_build DEPENDS "${RUST_STATIC_LIBRARY}")
add_library(surroundead_rust_runtime STATIC IMPORTED GLOBAL)
set_target_properties(surroundead_rust_runtime PROPERTIES
    IMPORTED_LOCATION "${RUST_STATIC_LIBRARY}")
add_library(deviceprobe SHARED device_probe.cpp)
add_dependencies(deviceprobe surroundead_rust_runtime_build)
find_library(VULKAN_LIB vulkan REQUIRED)
find_library(EGL_LIB EGL REQUIRED)
find_library(GLESV3_LIB GLESv3 REQUIRED)
find_library(ANDROID_LOG_LIB log REQUIRED)
find_library(ANDROID_LIB android REQUIRED)
find_library(DL_LIB dl REQUIRED)
find_library(M_LIB m REQUIRED)

target_compile_features(deviceprobe PRIVATE cxx_std_17)
target_compile_options(deviceprobe PRIVATE -Wall -Wextra -Werror=return-type)
target_link_libraries(deviceprobe PRIVATE
    surroundead_rust_runtime
    ${VULKAN_LIB} ${EGL_LIB} ${GLESV3_LIB}
    ${ANDROID_LOG_LIB} ${ANDROID_LIB} ${DL_LIB} ${M_LIB})
