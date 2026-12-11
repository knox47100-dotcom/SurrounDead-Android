# Rights-holder cooperation request — SurrounDead Android

**Purpose:** request a lawful, developer-supported path to evaluate a native Android port of the original SurrounDead.

This is a request for technical cooperation, not a claim that an Android port exists. Do not send game files, Steam credentials, extracted assets, or private build materials with the initial request.

## Why this request is necessary

The publicly available Windows installation is a packaged x64 build. It is not the Unreal Engine project and does not provide the game's source, Android platform files, plugin source, middleware SDKs, or distribution permissions.

Epic's Unreal Engine packaging workflow builds an Android APK from an Unreal project configured for Android. It requires the project and Android toolchain; it is not a conversion of a Windows shipping executable. See [Epic's Android packaging guide](https://dev.epicgames.com/documentation/en-us/unreal-engine/packaging-android-projects-in-unreal-engine).

Public SurrounDead announcements identify the move to Unreal Engine 5.6, but do not establish that an Android target or mobile-ready project exists. See [the game's Steam announcements](https://steamcommunity.com/app/1645820/announcements/).

## Information / authorization requested

Ask the developer or rights holder whether they can provide one of the following, in order of preference:

1. An official Android build or a planned Android release.
2. A developer-authorized UE 5.6 Android project/build handoff for a private feasibility test.
3. A limited written permission to create and test a private Android port, with an agreed process for receiving required source, plugins, middleware and assets.
4. If none of the above is possible, confirmation that no Android port cooperation is available.

If a technical handoff is possible, clarify:
- UE version and exact game branch/build;
- whether the project is configured for Android ARM64 and which renderer path is supported;
- complete list of plugins, middleware, native libraries and platform services;
- source availability and build instructions for any non-Epic dependencies;
- mobile-specific restrictions, licensed content and third-party redistribution limits;
- permission scope: private testing only or public distribution, and who may sign/release the APK;
- whether the developer can provide a minimal Android development build for initial hardware validation.

## Ready-to-send email

**To:** playsurroundeadgame@gmail.com  
**Subject:** Request for an authorized Android port feasibility path for SurrounDead

Hello SurrounDead team,

I am interested in playing the original SurrounDead on Android and am researching whether a proper native Android port is technically possible.

I do not want to redistribute the Windows game or publish any of its files without permission. I understand that the Windows installation is a packaged build and is not enough by itself to produce a native Android APK.

Could you please let me know whether:

- an official Android version is planned or already being considered;
- you would consider providing an authorized Unreal Engine 5.6 Android project/build path for a private feasibility test; or
- there is another developer-approved way to evaluate an Android ARM64 build?

The initial target device is a POCO C71 (ARM64, Unisoc T7250, Mali-G57, 3 GB physical RAM, Android 15). I understand this is a low-memory device and that compatibility/performance are not guaranteed. A first test would only establish whether an authorized Android development build can launch; further optimization would require your approval and technical guidance.

If cooperation is possible, I would also need to understand the required plugins, middleware, Android renderer support, and what source/assets may or may not be used or distributed.

Thank you for your time and for making SurrounDead.

Best regards,
A SurrounDead player

## Project gate

Until the rights holder responds with a usable and authorized path:
- do not claim that a native port is underway beyond feasibility preparation;
- do not convert, repackage, extract or redistribute proprietary game content;
- do not bundle game files in an APK;
- continue only with original UI/shell work, device profiling, public technical research and build-pipeline preparation;
- keep the PanPlay/Windows compatibility APK separate and clearly labelled as a different experiment.
