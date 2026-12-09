#include <jni.h>
#include <vulkan/vulkan.h>

#include <algorithm>
#include <cstdint>
#include <iomanip>
#include <sstream>
#include <string>
#include <vector>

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
        out << "Vulkan driver/device limits\n";
        out << "  Max 2D image dimension: " << properties.limits.maxImageDimension2D << "\n";
        out << "  Max image array layers: " << properties.limits.maxImageArrayLayers << "\n";
        out << "  Max per-stage sampled images: " << properties.limits.maxPerStageDescriptorSampledImages << "\n";
        out << "  Max uniform buffer range: " << properties.limits.maxUniformBufferRange << "\n";
        out << "  Max storage buffer range: " << properties.limits.maxStorageBufferRange << "\n";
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
Java_org_surroundead_android_MainActivity_nativeVulkanReport(JNIEnv* env, jobject) {
    const std::string report = collectVulkanReport();
    return env->NewStringUTF(report.c_str());
}
