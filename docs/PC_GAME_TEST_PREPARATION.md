# SurrounDead PC-to-Android Test Preparation

This project does not distribute SurrounDead game files. Use only a copy installed through a legitimate Steam account.

## 1. Prepare the original Windows game

1. On a Windows PC, install SurrounDead from its official Steam library.
2. In Steam, open **Library → SurrounDead → Manage → Browse local files**.
3. Copy the complete `SurrounDead` game folder. Do not copy only the executable.
4. Keep the complete folder structure, including the executable, `Content`, `Content/Paks`, and all accompanying files.
5. Do not rename game files or remove DLLs, pak files, or subfolders.

Steam's listed PC minimum is Windows 10 64-bit, an i5-class CPU, 8 GB RAM, a 2 GB graphics card, DirectX 12, and 3 GB free storage. These are PC requirements, not Android requirements.

## 2. Move the folder to the Android device

When the Android compatibility launcher test build is released:

1. Transfer the complete game folder to the phone using USB, local network, or another trusted file-transfer method.
2. Keep it in a normal user-accessible folder, for example `Download/SurrounDead/`.
3. Ensure there is enough free storage for the game folder, the compatibility container, shader caches, and logs. The phone's 3 GB physical RAM is a much bigger limitation than storage.
4. Use the launcher's game-folder import flow and select the folder containing the actual game executable. Do not import just the .exe by itself.

Never send Steam credentials, account tokens, or private account files.

## 3. First test sequence

The first test is a compatibility check, not a performance benchmark:

1. Confirm that the launcher detects the executable and the game data.
2. Confirm that the Wine prefix and required runtime components are installed.
3. Start with the conservative **Fluido** profile and the experimental DirectX 11 + DXVK path.
4. Capture the launch log and any crash/error message.
5. If the game reaches its main menu, record whether sound, input, textures, and saving work before changing graphics settings.
6. Only then compare the **Equilibrado** profile. Leave **Calidad** for later; it may exceed the device's resources.

## 4. Important limitations

- The original game is a Windows x64 Unreal Engine title. This Android project is a compatibility-layer experiment, not an official Android port.
- SurrounDead lists 8 GB RAM as its minimum PC requirement. A POCO C71 with 3 GB physical RAM is substantially below that baseline; crashes, very low performance, or failure to launch are realistic possibilities.
- A successful APK build does not prove that the game launches. A successful launch does not prove stable gameplay.
- Do not treat a driver/API detection result as proof that the full game is compatible.
- Never overwrite the original PC copy or game saves while experimenting. Keep an untouched backup.

## 5. What counts as a useful test result

Record the launcher version, game build, selected driver, render API, graphics profile, whether the main menu appears, approximate time to launch, visible rendering issues, sound/input status, and the final log. Mark each result as **not tested**, **launch failed**, **menu reached**, or **gameplay reached**.
