# Squeeze Textures

A small offline desktop app that shrinks the textures inside GTA V / FiveM `.ytd` files. Written in Rust.
It is the texture-only sibling of Squeeze.

**Download:** https://github.com/LemonsDropsLemon/FiveM-Asset-Optimiser/releases

<img width="1041" height="763" alt="image" src="https://github.com/user-attachments/assets/f386bf08-014d-485e-bb5a-452322cb7c84" />


## Features

- Drop single files or the first folder of a vehicle pack. Every `.ytd` in every subfolder is found
- Resizes textures **with or without mip maps**
- All size controls are on the main screen: max size, per-size rules, custom size, normal / spec maps and alpha
- Name exclusions, so textures such as liveries or signs get their own size
- A readable summary of your settings before you press Compress
- Progress for every file, and a bar showing how small each one became
- **Replace originals** in place, with a backup on by default
- CPU usage and largest file settings under the cog

## Using it

1. Drop `.ytd` files or a pack folder onto the window, or use **Add files** / **Add folder**.
2. Choose your sizes. Check the summary tags underneath.
3. Press **Compress**.
4. Press **Replace originals**, or use **Open folder** to copy the new files out yourself.

**Do step 4 before closing.** Compressed files are temporary and are deleted when the app closes.

## Size settings

| Setting | What it does |
| --- | --- |
| Max size | Nothing covered by this stays larger than the size you pick |
| 4096 to 128 textures | Gives textures of exactly that size (longest side) a new size |
| Custom size | The same, for any size you type, such as 1536 |
| Normal / spec | The size for normal and specular maps (`_n`, `_s`, `_nrm`, `_spec` and similar) |
| Exclusions | The size for any texture whose name contains one of your words |
| Unused alpha | Turns DXT3 / DXT5 into DXT1 when the alpha is fully, or nearly, opaque |

**Which setting wins:** exclusions come first, then normal / spec, then the size rules and max size.
So excluded textures and normal / spec maps **ignore Max size**. Left at *Unchanged*, they are not resized.

## How resizing works

1. **Mip maps first.** If the texture already holds a mip of the wanted size, the bigger ones are removed.
   The rest is copied byte for byte, so nothing is lost.
2. **Otherwise it is resized** and saved in the same format. This loses a little quality.
3. **Alpha removal** is optional, and only applied if every colour pixel stays the same.
   *Nearly opaque* does discard the faint transparency.

Each new file is read back and checked before it is saved. A file that would not get smaller is left alone.

**Formats:** DXT1, DXT3, DXT5, ATI1, ATI2, BC7, A8R8G8B8, X8R8G8B8, A8B8G8R8, A1R5G5B5, A8 and L8.

## Your files

- **Compressed files** sit in a private temporary folder. It is deleted on close. After a crash or power cut,
  leftovers are cleared the next time the app starts.
- **Originals** change only when you press **Replace originals** and confirm. A file edited since it was
  compressed is skipped.
- **Backups** go to `Squeeze Textures\Backups\backup-1`, `backup-2` and so on in your home folder, outside your pack
  so FiveM never loads them. To restore one, copy it back and remove `.bak` from the end.

## Privacy and security

- Works fully offline. There is no networking code, and nothing is uploaded.
- Damaged files are rejected.
- The limits on where the app writes are enforced by its own code, not by an operating system sandbox.

## Limitations

- Gen9 / Enhanced (`RSC8`) files are not supported.
- BC7 is re-encoded with BC7 mode 6, which can lose detail where colours change sharply.
- Block-compressed textures (DXT, ATI, BC7) need dimensions that are multiples of 4.
- Files are limited to 2 GB each by default (512 MB or 10 GB under the cog).

## Installation

Download `Squeeze Textures.exe` from the releases page and run it. There is no installer.
The exe is not code signed, so Windows SmartScreen may warn you the first time.

## Building from source

You need [Node.js](https://nodejs.org) and, once, [Rust](https://rustup.rs) (1.92 or newer).
On Windows, accept the Visual Studio C++ Build Tools when the Rust installer offers them.
No `npm install` is needed. The first build downloads the Rust libraries.

    npm run dev     run the app
    npm run dist    build dist\Squeeze Textures.exe
    npm test        run the tests

`audio.ico` in the project folder is the exe's icon.

## Support

I'm always open to help, join my Discord: https://discord.gg/SB3AUSYJYN

## Licence

MIT. Copyright (c) 2026 Lemon. The bundled Open Sans font has its own licence in `assets/`.
