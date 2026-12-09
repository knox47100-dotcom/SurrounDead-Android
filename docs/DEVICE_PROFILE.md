# Target device profile — POCO C71

**Target configuration:** 3 GB physical RAM / 64 GB storage unless later verified otherwise.

| Item | Officially published specification | Porting implication |
|---|---|---|
| SoC | UNISOC T7250 (regional support pages may identify UMS9230E) | Low-power mobile SoC; CPU/GPU budget is constrained |
| CPU | 2 × Cortex-A75 up to 1.8 GHz + 6 × Cortex-A55 up to 1.6 GHz | ARM64 is suitable as an ABI target; performance is not established |
| CPU ABI | 64-bit | Android arm64-v8a is the relevant ABI |
| GPU | Mali-G57 | Arm documents GLES 3.2, Vulkan 1.0–1.3 and ASTC for the GPU architecture; Epic does not explicitly list G57 in UE 5.6 Android supported GPU families, so phone driver/profile compatibility remains unverified |
| RAM | LPDDR4X, 3 GB or 4 GB configurations | Use 3 GB physical for the conservative target |
| Storage | eMMC 5.1, 64 GB or 128 GB configurations | Asset streaming and I/O latency need measurement |
| OS | Android 15 Go Edition | Android API and driver behavior must be checked on this OS |
| Display | 1640 × 720 | Lower internal render resolutions may reduce GPU load |

Sources:
- https://www.mi.com/global/product/poco-c71/specs/
- https://www.mi.com/latin-es/product/poco-c71/specs/
- https://www.mi.com/es/support/faq/details/KA-818281/

## Important memory rule

Do not count Android memory extension as physical RAM. Storage-backed swap/extension has different latency and does not remove the need for a conservative process memory budget.

## Device facts that remain unknown

No values are assumed for:
- exact Vulkan API version, physical-device identity, driver version and extensions exposed by the shipping driver (the app collects these through native Vulkan enumeration);
- OpenGL ES renderer/vendor/version and extensions (the app now queries these through EGL and GLES3);
- graphics-driver build and known UE compatibility;
- actual available RAM after Android Go and system services;
- sustained thermal envelope under a 3D workload;
- page-size configuration and device-specific memory pressure behavior.

These are research gaps, not user tasks. The app now collects native Vulkan and EGL/OpenGL ES driver data when available; public firmware/kernel/driver documentation can fill remaining gaps.
