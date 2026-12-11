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
#include <limits>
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
extern "C" void* surroundead_runtime_create();
struct RuntimePeLoadSummary {
    uint64_t guest_base;
    uint64_t entry_point;
    uint64_t image_size;
    uint64_t mapped_region_count;
    uint64_t normal_import_count;
    uint64_t delay_import_count;
    uint32_t imports_bound;
    uint32_t reserved;
};
extern "C" int32_t surroundead_runtime_load_pe(
    void* handle, const uint8_t* data, size_t length, uint64_t guest_base,
    RuntimePeLoadSummary* output);
extern "C" void surroundead_runtime_destroy(void* handle);
struct RuntimeModuleFile {
    const uint8_t* name;
    size_t name_length;
    const uint8_t* data;
    size_t data_length;
};
struct RuntimeModuleSetSummary {
    uint64_t module_count;
    uint64_t cycle_edge_count;
    uint64_t unresolved_module_count;
    uint64_t total_file_bytes;
    uint64_t root_entry_point;
    uint64_t root_image_size;
};
extern "C" int32_t surroundead_runtime_load_module_set(
    void* handle, const uint8_t* root_name, size_t root_name_length,
    const RuntimeModuleFile* files, size_t file_count,
    RuntimeModuleSetSummary* output);

struct RuntimeProcessBootstrapSummary {
    uint32_t process_id;
    uint32_t thread_id;
    uint64_t peb_base;
    uint64_t api_set_base;
    uint64_t teb_base;
    uint64_t tls_vector_base;
    uint64_t stack_base;
    uint64_t stack_size;
    uint64_t static_tls_module_count;
    uint64_t attached_tls_block_count;
};
extern "C" int32_t surroundead_runtime_bootstrap_process(
    void* handle, uint32_t process_id, uint32_t thread_id,
    uint64_t peb_base, uint64_t api_set_base,
    const uint8_t* api_set_data, size_t api_set_length,
    uint64_t stack_base, uint64_t stack_size,
    RuntimeProcessBootstrapSummary* output);
extern "C" int32_t surroundead_runtime_validate_api_set_namespace(
    const uint8_t* api_set_data, size_t api_set_length);

struct RuntimeProcessStartSummary {
    uint32_t stop_kind;
    uint32_t reserved;
    uint64_t steps;
    uint64_t guest_rip;
    uint64_t guest_rsp;
    uint64_t guest_rax;
    uint64_t stop_target;
};
extern "C" int32_t surroundead_runtime_start_process(
    void* handle, uint64_t instruction_budget, RuntimeProcessStartSummary* output);
extern "C" int32_t surroundead_runtime_resume_process(
    void* handle, uint64_t instruction_budget, RuntimeProcessStartSummary* output);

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
            << (getPhysicalDeviceFeatures2 != nullptr ? "yes" : "no") << ")\n";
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
    bridge << "RUST TRANSLATOR / JNI BRIDGE\n"
           << "ABI version: " << surroundead_runtime_abi_version() << "\n"
           << "Decoder smoke status: " << decodeStatus << "\n"
           << "Decoded instructions: " << summary.instruction_count << "\n"
           << "Invalid instructions: " << summary.invalid_count << "\n"
           << "Scope: decoder library linked; this is not full x64 execution.\n";
    const std::string report = collectOpenGlReport() + "\n\n" +
        collectVulkanReport() + "\n\n" + bridge.str();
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
std::string attemptModuleSetLoad(
    void* runtime, const std::string& rootName,
    const std::vector<std::string>& names,
    const std::vector<jint>& descriptors,
    const std::vector<jlong>& suppliedSizes) {
    constexpr size_t kMaxModules = 256;
    constexpr uint64_t kMaxFileBytes = 256ULL * 1024 * 1024;
    constexpr uint64_t kMaxSetBytes = 768ULL * 1024 * 1024;
    if (runtime == nullptr) return "ERROR: sesión del runtime no disponible.";
    if (rootName.empty() || names.empty() || names.size() > kMaxModules ||
        names.size() != descriptors.size() || names.size() != suppliedSizes.size())
        return "ERROR: inventario de módulos inválido.";
    std::vector<std::vector<uint8_t>> contents;
    contents.reserve(names.size());
    uint64_t total = 0;
    for (size_t i = 0; i < names.size(); ++i) {
        struct stat st{};
        if (descriptors[i] < 0 || fstat(descriptors[i], &st) != 0)
            return "ERROR: no se pudo consultar un archivo DLL/EXE.";
        const uint64_t size = suppliedSizes[i] > 0
            ? static_cast<uint64_t>(suppliedSizes[i]) : static_cast<uint64_t>(st.st_size);
        if (size < 256 || size > kMaxFileBytes || total > kMaxSetBytes - size)
            return "ERROR: límite de tamaño del conjunto PE excedido.";
        total += size;
        contents.emplace_back(static_cast<size_t>(size));
        if (!readExactAt(descriptors[i], contents.back().data(), contents.back().size(), 0))
            return "ERROR: lectura completa de un módulo fallida.";
    }
    std::vector<RuntimeModuleFile> inputs;
    inputs.reserve(names.size());
    for (size_t i = 0; i < names.size(); ++i) {
        inputs.push_back(RuntimeModuleFile{
            reinterpret_cast<const uint8_t*>(names[i].data()), names[i].size(),
            contents[i].data(), contents[i].size()});
    }
    RuntimeModuleSetSummary summary{};
    const int32_t status = surroundead_runtime_load_module_set(
        runtime, reinterpret_cast<const uint8_t*>(rootName.data()), rootName.size(),
        inputs.data(), inputs.size(), &summary);
    if (status != 0) {
        std::ostringstream error;
        error << "ERROR: el cargador transaccional de módulos rechazó el conjunto (estado "
              << status << "). No se ejecutó código del juego.";
        return error.str();
    }
    std::ostringstream out;
    out << "CARGA TRANSACCIONAL DEL CONJUNTO PE/DLL\n"
        << "Módulos mapeados: " << summary.module_count << "\n"
        << "Ciclos de dependencias detectados: " << summary.cycle_edge_count << "\n"
        << "Dependencias externas no incluidas: " << summary.unresolved_module_count << "\n"
        << "Bytes leídos: " << summary.total_file_bytes << "\n"
        << "Entry point del EXE: 0x" << std::hex << summary.root_entry_point << "\n"
        << "Tamaño de imagen raíz: " << std::dec << summary.root_image_size << " bytes\n"
        << "Estado: CARGADO; EJECUCIÓN AÚN DESHABILITADA.";
    return out.str();
}

std::string attemptPeImageLoad(void* runtime, int fd, jlong suppliedSize) {
    struct stat st{};
    if (fd < 0 || fstat(fd, &st) != 0)
        return "ERROR: no se pudo consultar el ejecutable.";
    const uint64_t fileSize = suppliedSize > 0 ? static_cast<uint64_t>(suppliedSize) :
                              static_cast<uint64_t>(st.st_size);
    constexpr uint64_t kMaxPeFileBytes = 256ULL * 1024 * 1024;
    if (fileSize < 256 || fileSize > kMaxPeFileBytes ||
        fileSize > static_cast<uint64_t>(std::numeric_limits<size_t>::max()))
        return "ERROR: tamaño PE inválido o superior al límite de 256 MiB.";

    std::vector<uint8_t> fileBytes(static_cast<size_t>(fileSize));
    if (!readExactAt(fd, fileBytes.data(), fileBytes.size(), 0))
        return "ERROR: lectura completa del PE fallida.";

    if (runtime == nullptr)
        return "ERROR: la sesión persistente del runtime no está disponible.";

    RuntimePeLoadSummary summary{};
    constexpr uint64_t kGuestBase = 0x0000000100000000ULL;
    const int32_t status = surroundead_runtime_load_pe(
        runtime, fileBytes.data(), fileBytes.size(), kGuestBase, &summary);
    if (status != 0) {
        std::ostringstream error;
        error << "ERROR: el cargador PE Rust rechazó la imagen (estado " << status << "). "
              << "No se ha ejecutado código del juego.";
        return error.str();
    }

    std::ostringstream out;
    out << "CARGADOR PE RUST — MAPEO REAL EN MEMORIA INVITADA\n"
        << "Resultado: imagen PE32+ AMD64 cargada en GuestMemory.\n"
        << "Base invitada: 0x" << std::hex << summary.guest_base << "\n"
        << "Entry point invitado: 0x" << summary.entry_point << "\n"
        << std::dec
        << "SizeOfImage: " << summary.image_size << " bytes\n"
        << "Regiones mapeadas: " << summary.mapped_region_count << "\n"
        << "Importaciones normales resueltas: " << summary.normal_import_count << "\n"
        << "Importaciones delay resueltas: " << summary.delay_import_count << "\n"
        << "IAT validada: " << (summary.imports_bound ? "sí" : "no") << "\n"
        << "Estado: DETENIDO ANTES DE EJECUTAR.\n"
        << "La imagen permanece retenida en la sesión del runtime; todavía no se ejecuta código del juego.";
    return out.str();
}
}

extern "C" JNIEXPORT jlong JNICALL
Java_org_surroundead_android_probe_MainActivity_nativeCreateRuntime(JNIEnv*, jobject) {
    void* runtime = surroundead_runtime_create();
    return static_cast<jlong>(reinterpret_cast<intptr_t>(runtime));
}

extern "C" JNIEXPORT void JNICALL
Java_org_surroundead_android_probe_MainActivity_nativeDestroyRuntime(JNIEnv*, jobject, jlong runtimeHandle) {
    void* runtime = reinterpret_cast<void*>(static_cast<intptr_t>(runtimeHandle));
    if (runtime != nullptr) surroundead_runtime_destroy(runtime);
}

extern "C" JNIEXPORT jstring JNICALL
Java_org_surroundead_android_probe_MainActivity_nativeAttemptLoadPe(
    JNIEnv* env, jobject, jlong runtimeHandle, jint fd, jlong fileSize) {
    void* runtime = reinterpret_cast<void*>(static_cast<intptr_t>(runtimeHandle));
    const std::string result = attemptPeImageLoad(runtime, fd, fileSize);
    return env->NewStringUTF(result.c_str());
}

extern "C" JNIEXPORT jstring JNICALL
Java_org_surroundead_android_probe_MainActivity_nativeLoadModuleSet(
    JNIEnv* env, jobject, jlong runtimeHandle, jstring rootName,
    jobjectArray moduleNames, jintArray fileDescriptors, jlongArray fileSizes) {
    if (rootName == nullptr || moduleNames == nullptr ||
        fileDescriptors == nullptr || fileSizes == nullptr)
        return env->NewStringUTF("ERROR: argumentos JNI incompletos.");
    const jsize count = env->GetArrayLength(moduleNames);
    if (count <= 0 || count > 256 ||
        env->GetArrayLength(fileDescriptors) != count ||
        env->GetArrayLength(fileSizes) != count)
        return env->NewStringUTF("ERROR: inventario JNI fuera de límites.");
    const char* rootChars = env->GetStringUTFChars(rootName, nullptr);
    if (rootChars == nullptr) return env->NewStringUTF("ERROR: no se pudo leer el nombre raíz.");
    const std::string root(rootChars);
    env->ReleaseStringUTFChars(rootName, rootChars);
    std::vector<std::string> names;
    names.reserve(static_cast<size_t>(count));
    for (jsize i = 0; i < count; ++i) {
        auto value = static_cast<jstring>(env->GetObjectArrayElement(moduleNames, i));
        if (value == nullptr) return env->NewStringUTF("ERROR: nombre de módulo nulo.");
        const char* chars = env->GetStringUTFChars(value, nullptr);
        if (chars == nullptr) {
            env->DeleteLocalRef(value);
            return env->NewStringUTF("ERROR: no se pudo leer un nombre de módulo.");
        }
        names.emplace_back(chars);
        env->ReleaseStringUTFChars(value, chars);
        env->DeleteLocalRef(value);
    }
    std::vector<jint> fds(static_cast<size_t>(count));
    std::vector<jlong> sizes(static_cast<size_t>(count));
    env->GetIntArrayRegion(fileDescriptors, 0, count, fds.data());
    env->GetLongArrayRegion(fileSizes, 0, count, sizes.data());
    if (env->ExceptionCheck()) {
        env->ExceptionClear();
        return env->NewStringUTF("ERROR: no se pudieron leer los descriptores de archivos.");
    }
    void* runtime = reinterpret_cast<void*>(static_cast<intptr_t>(runtimeHandle));
    const std::string result = attemptModuleSetLoad(runtime, root, names, fds, sizes);
    return env->NewStringUTF(result.c_str());
}

extern "C" JNIEXPORT jstring JNICALL
Java_org_surroundead_android_probe_MainActivity_nativeBootstrapProcess(
    JNIEnv* env, jobject, jlong runtimeHandle, jbyteArray apiSetData) {
    void* runtime = reinterpret_cast<void*>(static_cast<intptr_t>(runtimeHandle));
    if (runtime == nullptr || apiSetData == nullptr)
        return env->NewStringUTF("ERROR: sesión o datos API-set inválidos.");
    const jsize length = env->GetArrayLength(apiSetData);
    constexpr jsize kMaxApiSetBytes = 16 * 1024 * 1024;
    if (length < 16 || length > kMaxApiSetBytes)
        return env->NewStringUTF("ERROR: el volcado API-set debe medir entre 16 bytes y 16 MiB.");
    std::vector<uint8_t> bytes(static_cast<size_t>(length));
    env->GetByteArrayRegion(apiSetData, 0, length, reinterpret_cast<jbyte*>(bytes.data()));
    if (env->ExceptionCheck())
        return env->NewStringUTF("ERROR: no se pudieron copiar los datos API-set desde Java.");

    const int32_t validation = surroundead_runtime_validate_api_set_namespace(
        bytes.data(), bytes.size());
    if (validation != 0) {
        return env->NewStringUTF(
            "API_SET_INVALID: el archivo no contiene un namespace API-set v6 válido. "
            "La sesión PE permanece intacta; puedes seleccionar otro archivo.");
    }

    RuntimeProcessBootstrapSummary summary{};
    const int32_t status = surroundead_runtime_bootstrap_process(
        runtime, 1, 1, 0x0000000050000000ULL, 0x0000000051000000ULL,
        bytes.data(), bytes.size(), 0x0000000052000000ULL, 1024ULL * 1024ULL,
        &summary);
    if (status != 0) {
        std::ostringstream error;
        error << "BOOTSTRAP RECHAZADO (estado " << status << "). "
              << "Comprueba que el archivo sea un volcado binario real de ApiSetNamespace "
              << "compatible con el parser; no sirve seleccionar apisetschema.dll sin extraer su mapa.";
        return env->NewStringUTF(error.str().c_str());
    }
    std::ostringstream out;
    out << "BOOTSTRAP DEL PROCESO INVITADO COMPLETADO\n"
        << "PEB: 0x" << std::hex << summary.peb_base << "\n"
        << "TEB: 0x" << summary.teb_base << "\n"
        << "Vector TLS: 0x" << summary.tls_vector_base << "\n"
        << std::dec << "Módulos TLS estático: " << summary.static_tls_module_count << "\n"
        << "Bloques TLS asociados: " << summary.attached_tls_block_count << "\n"
        << "Pila invitada: " << summary.stack_size << " bytes\n"
        << "Se procesó el ciclo de carga de DLL (TLS callbacks/DllMain); el entry point del EXE todavía no se ejecutó.";
    return env->NewStringUTF(out.str().c_str());
}

extern "C" JNIEXPORT jstring JNICALL
Java_org_surroundead_android_probe_MainActivity_nativeStartProcess(
    JNIEnv* env, jobject, jlong runtimeHandle, jlong instructionBudget) {
    void* runtime = reinterpret_cast<void*>(static_cast<intptr_t>(runtimeHandle));
    if (runtime == nullptr || instructionBudget <= 0 || instructionBudget > 10000000)
        return env->NewStringUTF("ERROR: sesión o presupuesto de ejecución inválido.");
    RuntimeProcessStartSummary summary{};
    const int32_t status = surroundead_runtime_start_process(
        runtime, static_cast<uint64_t>(instructionBudget), &summary);
    if (status != 0) {
        std::ostringstream error;
        error << "ERROR: no se pudo iniciar el entry point del EXE (estado " << status << ").";
        return env->NewStringUTF(error.str().c_str());
    }
    std::ostringstream out;
    out << "INTENTO DE ARRANQUE DEL EJECUTABLE\n"
        << "Instrucciones ejecutadas: " << summary.steps << "\n"
        << "RIP: 0x" << std::hex << summary.guest_rip << "\n"
        << "RSP: 0x" << summary.guest_rsp << "\n"
        << "RAX: 0x" << summary.guest_rax << "\n";
    switch (summary.stop_kind) {
        case 1:
            out << "Resultado: el entry point regresó al marcador de retorno.";
            break;
        case 2:
            out << "Resultado: detenido en una importación externa no implementada (0x"
                << summary.stop_target << "). El juego NO ha arrancado.";
            break;
        case 3:
            out << "Resultado: terminó el código ejecutable sin retornar al marcador. El juego NO ha arrancado.";
            break;
        case 4:
            out << "Resultado: alcanzó el límite de instrucciones. El juego NO ha arrancado.";
            break;
        default:
            out << "Resultado: estado de parada desconocido.";
            break;
    }
    return env->NewStringUTF(out.str().c_str());
}


extern "C" JNIEXPORT jstring JNICALL
Java_org_surroundead_android_probe_MainActivity_nativeResumeProcess(
    JNIEnv* env, jobject, jlong runtimeHandle, jlong instructionBudget) {
    void* runtime = reinterpret_cast<void*>(static_cast<intptr_t>(runtimeHandle));
    if (runtime == nullptr || instructionBudget <= 0 || instructionBudget > 10000000)
        return env->NewStringUTF("ERROR: sesión o presupuesto de reanudación inválido.");
    RuntimeProcessStartSummary summary{};
    const int32_t status = surroundead_runtime_resume_process(
        runtime, static_cast<uint64_t>(instructionBudget), &summary);
    if (status != 0) {
        std::ostringstream error;
        error << "ERROR: no se pudo reanudar el hilo invitado (estado " << status << ").";
        return env->NewStringUTF(error.str().c_str());
    }
    std::ostringstream out;
    out << "REANUDACIÓN DEL HILO INVITADO\\n"
        << "Instrucciones ejecutadas: " << summary.steps << "\\n"
        << "RIP: 0x" << std::hex << summary.guest_rip << "\\n"
        << "RSP: 0x" << summary.guest_rsp << "\\n";
    switch (summary.stop_kind) {
        case 2: out << "Detenido en una llamada externa no implementada. El juego NO ha arrancado."; break;
        case 3: out << "El código terminó sin volver al marcador. El juego NO ha arrancado."; break;
        case 4: out << "Presupuesto agotado; se puede reanudar otra vez."; break;
        default: out << "Estado de parada desconocido."; break;
    }
    return env->NewStringUTF(out.str().c_str());
}
