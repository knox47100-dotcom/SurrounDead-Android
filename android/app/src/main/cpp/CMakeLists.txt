cmake_minimum_required(VERSION 3.22.1)
project(surroundead_device_probe LANGUAGES CXX)

add_library(deviceprobe SHARED device_probe.cpp)

find_library(VULKAN_LIB vulkan REQUIRED)
find_library(EGL_LIB EGL REQUIRED)
find_library(GLESV3_LIB GLESv3 REQUIRED)
find_library(ANDROID_LOG_LIB log REQUIRED)

target_compile_features(deviceprobe PRIVATE cxx_std_17)
target_compile_options(deviceprobe PRIVATE -Wall -Wextra -Werror=return-type)
target_link_libraries(deviceprobe PRIVATE ${VULKAN_LIB} ${EGL_LIB} ${GLESV3_LIB} ${ANDROID_LOG_LIB})
