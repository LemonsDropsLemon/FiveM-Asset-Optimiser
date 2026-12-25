# Squeeze Textures

Offline texture compressor for GTA V / FiveM `.ytd` files. Copyright (c) 2026 Lemon.

## Download: https://github.com/LemonsDropsLemon/FiveM-Asset-Optimiser/releases

<img width="1041" height="763" alt="image" src="https://github.com/user-attachments/assets/4083595c-f585-49f1-893d-4fb346c2028e" />


## Build

You need [Node.js](https://nodejs.org) and, once, [Rust](https://rustup.rs) (current stable).
On Windows, accept the Visual Studio C++ Build Tools when the Rust installer offers them.
No `npm install` is needed. The first build downloads the Rust libraries listed in `Cargo.lock`.

    npm run dev     run the app
    npm run dist    build dist\Squeeze Textures.exe
    npm test        run the engine and safety tests

`audio.ico` in this folder is the exe's icon.

## Use

Drop `.ytd` files or a vehicle pack folder on the window, pick sizes, press Compress.
New files are held in a private folder in the system temp directory. It is deleted when you close the app.
If the PC loses power or the app is killed, the leftovers are deleted the next time it starts.
Replace your originals, or copy the files out with **Open folder**, before closing.
Press **Replace originals** to overwrite the files you added, where they are. A backup is on by default
and goes to `Squeeze Textures\Backups`, outside your pack so FiveM never loads it. A file that changed after
it was compressed is left alone.

## Formats

DXT1, DXT3, DXT5, ATI1, ATI2, BC7, A8R8G8B8, X8R8G8B8, A8B8G8R8, A1R5G5B5, A8 and L8,
with one mip level or many. Gen9 / Enhanced (RSC8) files are not supported.

If a texture already holds a mip of the wanted size, the bigger ones are dropped with no
quality loss. Otherwise it is resized and re-encoded, which loses a little quality.
BC7 is re-encoded using BC7 mode 6, which is weaker on blocks with sharply different colours.

## Safety

- No networking code.
- The app creates files only in its temp folder and, for backups, in `Squeeze Textures` in your home folder.
  **Replace originals**, after you confirm, also overwrites the `.ytd` files you added, using a temporary file beside each one.
- This is enforced by the app's own code, not by an operating system sandbox.
- The exe is not code signed, so Windows SmartScreen may warn on first run.
