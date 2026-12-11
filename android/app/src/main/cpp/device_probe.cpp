#include <jni.h>
#include <vulkan/vulkan.h>
#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GLES3/gl3.h>

#include <algorithm>
#include <cstdint>
#include <cstring>
#include <cerrno>
#include <sys/stat.h>
#include <unistd.h>
#include <iomanip>
#include <sstream>
#include <string>
#include <vector>

extern "C" uint32_t surroundead_runtime_abi_version();
struct RuntimeDecodeSummary {
    uint64_t instruction_count;
    uint64_t invalid_count;
    uint64_t control_flow_count;
    uint64_t direct_branch_count;
    uint64_t internal_branch_count;
};
extern "C" int32_t surroundead_runtime_inventory_x64(
    const uint8_t* data, size_t length, uint64_t instruction_pointer,
    RuntimeDecodeSummary* output);

namespace {
std::string versionString(uint32_t version) {
    std::ostringstream out;
    out << VK_VERSION_MAJOR(version) << "."
        << VK_VERSION_MINOR(version) << "."
        << VK_VERSION_PATCH(version);
    return out.str();
}

std::string vendorName(uint32_t vendor) {
    switch (vendor) {
        case 0x13B5: return "Arm";
        case 0x5143: return "Qualcomm";
        case 0x1010: return "Imagination Technologies";
        case 0x10DE: return "NVIDIA";
        case 0x1002: return "AMD";
        case 0x8086: return "Intel";
        default: {
            std::ostringstream out;
            out << "Unknown (0x" << std::hex << vendor << ")";
            return out.str();
        }
    }
}

std::string deviceTypeName(VkPhysicalDeviceType type) {
    switch (type) {
        case VK_PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU: return "Integrated GPU";
        case VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU: return "Discrete GPU";
        case VK_PHYSICAL_DEVICE_TYPE_VIRTUAL_GPU: return "Virtual GPU";
        case VK_PHYSICAL_DEVICE_TYPE_CPU: return "CPU";
        default: return "Other/unknown";
    }
}

std::string collectOpenGlReport() {
    std::ostringstream out;
    out << "OPENGL ES / EGL DRIVER ENUMERATION\n";

    EGLDisplay display = eglGetDisplay(EGL_DEFAULT_DISPLAY);
    if (display == EGL_NO_DISPLAY) {
        out << "eglGetDisplay failed: 0x" << std::hex << eglGetError();
        return out.str();
    }

    EGLint major = 0;
    EGLint minor = 0;
    if (eglInitialize(display, &major, &minor) != EGL_TRUE) {
        out << "eglInitialize failed: 0x" << std::hex << eglGetError();
        return out.str();
    }

    out << "EGL version: " << major << "." << minor << "\n";
    const char* eglVendor = eglQueryString(display, EGL_VENDOR);
    const char* eglVersion = eglQueryString(display, EGL_VERSION);
    const char* eglExtensions = eglQueryString(display, EGL_EXTENSIONS);
    out << "EGL vendor: " << (eglVendor ? eglVendor : "Unavailable") << "\n";
    out << "EGL runtime: " << (eglVersion ? eglVersion : "Unavailable") << "\n";

    const EGLint configAttributes[] = {
        EGL_SURFACE_TYPE, EGL_PBUFFER_BIT,
        EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT_KHR,
        EGL_RED_SIZE, 8,
        EGL_GREEN_SIZE, 8,
        EGL_BLUE_SIZE, 8,
        EGL_ALPHA_SIZE, 8,
        EGL_NONE
    };
    EGLConfig config = nullptr;
    EGLint configCount = 0;
    if (eglChooseConfig(display, configAttributes, &config, 1, &configCount) != EGL_TRUE ||
        configCount == 0) {
        out << "No EGL config for an OpenGL ES 3 context. EGL error: 0x"
            << std::hex << eglGetError() << "\n";
        if (eglExtensions) out << "EGL extensions: " << eglExtensions << "\n";
        eglTerminate(display);
        return out.str();
    }

    const EGLint contextAttributes[] = {
        EGL_CONTEXT_CLIENT_VERSION, 3,
        EGL_NONE
    };
    EGLContext context = eglCreateContext(display, config, EGL_NO_CONTEXT, contextAttributes);
    if (context == EGL_NO_CONTEXT) {
        out << "eglCreateContext (ES 3) failed: 0x" << std::hex << eglGetError() << "\n";
        eglTerminate(display);
        return out.str();
    }

    const EGLint surfaceAttributes[] = {EGL_WIDTH, 1, EGL_HEIGHT, 1, EGL_NONE};
    EGLSurface surface = eglCreatePbufferSurface(display, config, surfaceAttributes);
    if (surface == EGL_NO_SURFACE) {
        out << "eglCreatePbufferSurface failed: 0x" << std::hex << eglGetError() << "\n";
        eglDestroyContext(display, context);
        eglTerminate(display);
        return out.str();
    }

    if (eglMakeCurrent(display, surface, surface, context) != EGL_TRUE) {
        out << "eglMakeCurrent failed: 0x" << std::hex << eglGetError() << "\n";
        eglDestroySurface(display, surface);
        eglDestroyContext(display, context);
        eglTerminate(display);
        return out.str();
    }

    const auto glText = [](GLenum name) -> const char* {
        const GLubyte* value = glGetString(name);
        return value ? reinterpret_cast<const char*>(value) : "Unavailable";
    };
    out << "GL vendor: " << glText(GL_VENDOR) << "\n";
    out << "GL renderer: " << glText(GL_RENDERER) << "\n";
    out << "GL version: " << glText(GL_VERSION) << "\n";
    out << "GLSL version: " << glText(GL_SHADING_LANGUAGE_VERSION) << "\n";

    GLint extensionCount = 0;
    glGetIntegerv(GL_NUM_EXTENSIONS, &extensionCount);
    out << "GL extensions (" << extensionCount << "):\n";
    for (GLint i = 0; i < extensionCount; ++i) {
        const GLubyte* extension = glGetStringi(GL_EXTENSIONS, static_cast<GLuint>(i));
        if (extension) out << "  " << reinterpret_cast<const char*>(extension) << "\n";
    }
    if (eglExtensions) out << "EGL extensions: " << eglExtensions << "\n";

    eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
    eglDestroySurface(display, surface);
    eglDestroyContext(display, context);
    eglTerminate(display);
    eglReleaseThread();
    return out.str();
}

std::string collectVulkanReport() {
    uint32_t loaderVersion = VK_API_VERSION_1_0;
    auto enumerateVersion = reinterpret_cast<PFN_vkEnumerateInstanceVersion>(
        vkGetInstanceProcAddr(VK_NULL_HANDLE, "vkEnumerateInstanceVersion"));
    if (enumerateVersion != nullptr) {
        enumerateVersion(&loaderVersion);
    }

    VkApplicationInfo appInfo{VK_STRUCTURE_TYPE_APPLICATION_INFO};
    appInfo.pApplicationName = "SurrounDead Android Device Probe";
    appInfo.applicationVersion = 1;
    appInfo.pEngineName = "Device Probe";
    appInfo.engineVersion = 1;
    appInfo.apiVersion = std::min(loaderVersion, static_cast<uint32_t>(VK_API_VERSION_1_1));

    VkInstanceCreateInfo createInfo{VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO};
    createInfo.pApplicationInfo = &appInfo;

    VkInstance instance = VK_NULL_HANDLE;
    VkResult createResult = vkCreateInstance(&createInfo, nullptr, &instance);
    if (createResult != VK_SUCCESS) {
        std::ostringstream error;
        error << "Vulkan instance creation failed: VkResult " << createResult;
        return error.str();
    }

    std::ostringstream out;
    out << "VULKAN NATIVE ENUMERATION\n";
    out << "Loader/API version: " << versionString(loaderVersion) << "\n";

    uint32_t deviceCount = 0;
    VkResult countResult = vkEnumeratePhysicalDevices(instance, &deviceCount, nullptr);
    if (countResult != VK_SUCCESS || deviceCount == 0) {
        out << "No Vulkan physical device enumerated. VkResult=" << countResult
            << ", count=" << deviceCount << "\n";
        vkDestroyInstance(instance, nullptr);
        return out.str();
    }

    std::vector<VkPhysicalDevice> devices(deviceCount);
    VkResult devicesResult = vkEnumeratePhysicalDevices(instance, &deviceCount, devices.data());
    if (devicesResult != VK_SUCCESS) {
        out << "Physical device enumeration failed: VkResult " << devicesResult << "\n";
        vkDestroyInstance(instance, nullptr);
        return out.str();
    }

    out << "Physical devices: " << deviceCount << "\n\n";
    for (uint32_t i = 0; i < deviceCount; ++i) {
        VkPhysicalDeviceProperties properties{};
        vkGetPhysicalDeviceProperties(devices[i], &properties);

        VkPhysicalDeviceMemoryProperties memoryProperties{};
        vkGetPhysicalDeviceMemoryProperties(devices[i], &memoryProperties);

        VkPhysicalDeviceFeatures deviceFeatures{};
        vkGetPhysicalDeviceFeatures(devices[i], &deviceFeatures);

        uint32_t extensionCount = 0;
        vkEnumerateDeviceExtensionProperties(devices[i], nullptr, &extensionCount, nullptr);
        std::vector<VkExtensionProperties> extensions(extensionCount);
        if (extensionCount > 0) {
            vkEnumerateDeviceExtensionProperties(devices[i], nullptr, &extensionCount, extensions.data());
        }

        uint32_t queueCount = 0;
        vkGetPhysicalDeviceQueueFamilyProperties(devices[i], &queueCount, nullptr);
        std::vector<VkQueueFamilyProperties> queues(queueCount);
        if (queueCount > 0) {
            vkGetPhysicalDeviceQueueFamilyProperties(devices[i], &queueCount, queues.data());
        }

        out << "DEVICE " << (i + 1) << "\n";
        out << "Name: " << properties.deviceName << "\n";
        out << "Vendor: " << vendorName(properties.vendorID) << "\n";
        out << "Device ID: 0x" << std::hex << properties.deviceID << std::dec << "\n";
        out << "Type: " << deviceTypeName(properties.deviceType) << "\n";
        out << "Driver version (raw): " << properties.driverVersion << "\n";
        out << "API version: " << versionString(properties.apiVersion) << "\n";
        out << "Max 2D image dimension: " << properties.limits.maxImageDimension2D << "\n";
        out << "Max image array layers: " << properties.limits.maxImageArrayLayers << "\n";
        out << "Max per-stage sampled images: " << properties.limits.maxPerStageDescriptorSampledImages << "\n";
        out << "Max uniform buffer range: " << properties.limits.maxUniformBufferRange << "\n";
        out << "Max storage buffer range: " << properties.limits.maxStorageBufferRange << "\n";
        out << "Max sampler anisotropy: " << properties.limits.maxSamplerAnisotropy << "\n";
        out << "Core feature flags:\n";
        out << "  ASTC LDR texture compression: " << (deviceFeatures.textureCompressionASTC_LDR ? "yes" : "no") << "\n";
        out << "  ETC2 texture compression: " << (deviceFeatures.textureCompressionETC2 ? "yes" : "no") << "\n";
        out << "  BC texture compression: " << (deviceFeatures.textureCompressionBC ? "yes" : "no") << "\n";
        out << "  Sampler anisotropy: " << (deviceFeatures.samplerAnisotropy ? "yes" : "no") << "\n";
        const bool hasDynamicRenderingExtension = std::any_of(
            extensions.begin(), extensions.end(), [](const VkExtensionProperties& extension) {
                return std::string(extension.extensionName) == "VK_KHR_dynamic_rendering";
            });
        const bool dynamicRenderingCore = VK_VERSION_MAJOR(properties.apiVersion) > 1 ||
            (VK_VERSION_MAJOR(properties.apiVersion) == 1 &&
             VK_VERSION_MINOR(properties.apiVersion) >= 3);
        auto getPhysicalDeviceFeatures2 =
            reinterpret_cast<PFN_vkGetPhysicalDeviceFeatures2>(
                vkGetInstanceProcAddr(instance, "vkGetPhysicalDeviceFeatures2"));
        VkPhysicalDeviceDynamicRenderingFeatures dynamicRenderingFeatures{
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DYNAMIC_RENDERING_FEATURES};
        bool dynamicRenderingFeatureSupported = false;
        if (getPhysicalDeviceFeatures2 != nullptr &&
            (dynamicRenderingCore || hasDynamicRenderingExtension)) {
            VkPhysicalDeviceFeatures2 features2{
                VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2};
            features2.pNext = &dynamicRenderingFeatures;
            getPhysicalDeviceFeatures2(devices[i], &features2);
            dynamicRenderingFeatureSupported =
                dynamicRenderingFeatures.dynamicRendering == VK_TRUE;
        }
        out << "  Dynamic rendering feature supported by device: "
            << (dynamicRenderingFeatureSupported ? "yes" : "no")
            << " (core 1.3=" << (dynamicRenderingCore ? "yes" : "no")
            << ", KHR extension=" << (hasDynamicRenderingExtension ? "yes" : "no")
            << ", query entry point="
            << (getPhysicalDeviceFeatures2 != nullptr ? "yes" : "no") << ")\\n";
        out << "  Fragment stores and atomics: " << (deviceFeatures.fragmentStoresAndAtomics ? "yes" : "no") << "\n";
        out << "  Shader storage image extended formats: " << (deviceFeatures.shaderStorageImageExtendedFormats ? "yes" : "no") << "\n";
        out << "  Shader image gather extended: " << (deviceFeatures.shaderImageGatherExtended ? "yes" : "no") << "\n";
        out << "  Geometry shader: " << (deviceFeatures.geometryShader ? "yes" : "no") << "\n";
        out << "  Tessellation shader: " << (deviceFeatures.tessellationShader ? "yes" : "no") << "\n";
        const auto reportTextureFormat = [&](VkFormat format, const char* label) {
            VkFormatProperties formatProperties{};
            vkGetPhysicalDeviceFormatProperties(devices[i], format, &formatProperties);
            const VkFormatFeatureFlags optimal = formatProperties.optimalTilingFeatures;
            out << "  " << label
                << ": sampled=" << ((optimal & VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT) ? "yes" : "no")
                << ", linear-filter=" << ((optimal & VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT) ? "yes" : "no")
                << ", transfer-dst=" << ((optimal & VK_FORMAT_FEATURE_TRANSFER_DST_BIT) ? "yes" : "no")
                << "\n";
        };
        out << "Compressed texture format support (optimal tiling):\n";
        reportTextureFormat(VK_FORMAT_ASTC_4x4_UNORM_BLOCK, "ASTC 4x4");
        reportTextureFormat(VK_FORMAT_ETC2_R8G8B8A8_UNORM_BLOCK, "ETC2 RGBA8");
        reportTextureFormat(VK_FORMAT_BC3_UNORM_BLOCK, "BC3/DXT5");
        reportTextureFormat(VK_FORMAT_BC7_UNORM_BLOCK, "BC7");
        out << "Memory heaps (" << memoryProperties.memoryHeapCount << "):\n";
        for (uint32_t h = 0; h < memoryProperties.memoryHeapCount; ++h) {
            const auto& heap = memoryProperties.memoryHeaps[h];
            out << "  Heap " << h << ": " << (heap.size / (1024ull * 1024ull)) << " MiB"
                << ", device-local=" << ((heap.flags & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT) ? "yes" : "no")
                << "\n";
        }
        out << "Queue families: " << queueCount << "\n";
        for (uint32_t q = 0; q < queueCount; ++q) {
            out << "  Queue " << q << ": count=" << queues[q].queueCount
                << ", graphics=" << ((queues[q].queueFlags & VK_QUEUE_GRAPHICS_BIT) ? "yes" : "no")
                << ", compute=" << ((queues[q].queueFlags & VK_QUEUE_COMPUTE_BIT) ? "yes" : "no")
                << ", transfer=" << ((queues[q].queueFlags & VK_QUEUE_TRANSFER_BIT) ? "yes" : "no") << "\n";
        }
        out << "Extensions (" << extensions.size() << "):\n";
        for (const auto& extension : extensions) {
            out << "  " << extension.extensionName << " (spec " << extension.specVersion << ")\n";
        }
        out << "\n";
    }

    vkDestroyInstance(instance, nullptr);
    return out.str();
}
}  // namespace

extern "C" JNIEXPORT jstring JNICALL
Java_org_surroundead_android_probe_MainActivity_nativeVulkanReport(JNIEnv* env, jobject) {
    const uint8_t smokeCode[] = {0x48, 0x89, 0xD8, 0xC3}; // mov rax, rbx; ret
    RuntimeDecodeSummary summary{};
    const int32_t decodeStatus = surroundead_runtime_inventory_x64(
        smokeCode, sizeof(smokeCode), 0x1000, &summary);
    std::ostringstream bridge;
    bridge << "RUST TRANSLATOR / JNI BRIDGE\\n"
           << "ABI version: " << surroundead_runtime_abi_version() << "\\n"
           << "Decoder smoke status: " << decodeStatus << "\\n"
           << "Decoded instructions: " << summary.instruction_count << "\\n"
           << "Invalid instructions: " << summary.invalid_count << "\\n"
           << "Scope: decoder library linked; this is not full x64 execution.\\n";
    const std::string report = collectOpenGlReport() + "\\n\\n" +
        collectVulkanReport() + "\\n\\n" + bridge.str();
    return env->NewStringUTF(report.c_str());
}


namespace {
bool readExactAt(int fd, void* destination, size_t length, off_t offset) {
    auto* out = static_cast<uint8_t*>(destination);
    size_t done = 0;
    while (done < length) {
        const ssize_t count = pread(fd, out + done, length - done, offset + static_cast<off_t>(done));
        if (count <= 0) return false;
        done += static_cast<size_t>(count);
    }
    return true;
}
uint16_t u16(const uint8_t* p) { return static_cast<uint16_t>(p[0] | (p[1] << 8)); }
uint32_t u32(const uint8_t* p) {
    return static_cast<uint32_t>(p[0]) | (static_cast<uint32_t>(p[1]) << 8) |
           (static_cast<uint32_t>(p[2]) << 16) | (static_cast<uint32_t>(p[3]) << 24);
}
std::string attemptPeImageLoad(int fd, jlong suppliedSize) {
    struct stat st{};
    if (fd < 0 || fstat(fd, &st) != 0) return "ERROR: no se pudo consultar el ejecutable.";
    const uint64_t fileSize = suppliedSize > 0 ? static_cast<uint64_t>(suppliedSize) :
                              static_cast<uint64_t>(st.st_size);
    if (fileSize < 256 || fileSize > 8ULL * 1024 * 1024 * 1024)
        return "ERROR: tamaño de ejecutable inválido o fuera del límite experimental.";
    uint8_t dos[64]{};
    if (!readExactAt(fd, dos, sizeof(dos), 0) || dos[0] != 'M' || dos[1] != 'Z')
        return "ERROR: el archivo seleccionado no contiene una cabecera MZ válida.";
    const uint32_t peOffset = u32(dos + 0x3c);
    if (peOffset > fileSize || fileSize - peOffset < 24)
        return "ERROR: desplazamiento de cabecera PE fuera del archivo.";
    uint8_t nt[24]{};
    if (!readExactAt(fd, nt, sizeof(nt), peOffset) ||
        nt[0] != 'P' || nt[1] != 'E' || nt[2] != 0 || nt[3] != 0)
        return "ERROR: firma PE inválida.";
    const uint16_t machine = u16(nt + 4);
    const uint16_t sectionCount = u16(nt + 6);
    const uint16_t optionalSize = u16(nt + 20);
    if (machine != 0x8664)
        return "ERROR: el ejecutable no es AMD64 x64 (Machine distinto de 0x8664).";
    if (sectionCount == 0 || sectionCount > 96 || optionalSize < 64)
        return "ERROR: tabla de secciones o cabecera opcional no válida.";
    std::vector<uint8_t> optional(optionalSize);
    const uint64_t optionalOffset = static_cast<uint64_t>(peOffset) + 24;
    if (optionalOffset + optionalSize > fileSize ||
        !readExactAt(fd, optional.data(), optional.size(), static_cast<off_t>(optionalOffset)))
        return "ERROR: no se pudo leer la cabecera opcional.";
    if (u16(optional.data()) != 0x20b)
        return "ERROR: el ejecutable no utiliza PE32+.";
    const uint32_t imageSize = u32(optional.data() + 56);
    const uint32_t headersSize = u32(optional.data() + 60);
    if (imageSize == 0 || imageSize > 512U * 1024U * 1024U ||
        headersSize == 0 || headersSize > imageSize || headersSize > fileSize)
        return "ERROR: SizeOfImage/SizeOfHeaders fuera de los límites experimentales.";
    const uint64_t sectionTable = optionalOffset + optionalSize;
    const uint64_t tableBytes = static_cast<uint64_t>(sectionCount) * 40;
    if (sectionTable + tableBytes > fileSize)
        return "ERROR: tabla de secciones truncada.";
    std::vector<uint8_t> headers(headersSize);
    if (!readExactAt(fd, headers.data(), headers.size(), 0))
        return "ERROR: lectura de cabeceras incompleta.";
    std::vector<uint8_t> mapped(imageSize, 0);
    std::memcpy(mapped.data(), headers.data(), headers.size());
    uint32_t mappedSections = 0;
    for (uint16_t i = 0; i < sectionCount; ++i) {
        uint8_t sh[40]{};
        const uint64_t shOffset = sectionTable + static_cast<uint64_t>(i) * 40;
        if (!readExactAt(fd, sh, sizeof(sh), static_cast<off_t>(shOffset)))
            return "ERROR: no se pudo leer una cabecera de sección.";
        const uint32_t rawSize = u32(sh + 16);
        const uint32_t rawOffset = u32(sh + 20);
        const uint32_t virtualAddress = u32(sh + 12);
        if (rawSize == 0) continue;
        if (rawOffset > fileSize || rawSize > fileSize - rawOffset ||
            virtualAddress > imageSize || rawSize > imageSize - virtualAddress)
            return "ERROR: sección PE fuera de los límites del archivo o de la imagen.";
        if (!readExactAt(fd, mapped.data() + virtualAddress, rawSize, rawOffset))
            return "ERROR: lectura de datos de sección incompleta.";
        ++mappedSections;
    }
    std::ostringstream out;
    out << "INTENTO DE CARGA EXPERIMENTAL PE\\n"
        << "Resultado: imagen PE32+ AMD64 preparada en memoria de análisis.\\n"
        << "SizeOfImage: " << imageSize << " bytes\\n"
        << "Secciones copiadas: " << mappedSections << " / " << sectionCount << "\\n"
        << "Estado: DETENIDO ANTES DE EJECUTAR.\\n"
        << "Bloqueo real: falta el traductor x64->ARM64 integrado y el runtime Windows/Unreal. "
        << "No se ha ejecutado código del juego.";
    return out.str();
}
}

extern "C" JNIEXPORT jstring JNICALL
Java_org_surroundead_android_probe_MainActivity_nativeAttemptLoadPe(
    JNIEnv* env, jobject, jint fd, jlong fileSize) {
    const std::string result = attemptPeImageLoad(fd, fileSize);
    return env->NewStringUTF(result.c_str());
}
