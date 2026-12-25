<div align="center">

<img src="assets/banner.svg" alt="Squeeze Textures" width="100%">

<img src="assets/typing.svg" alt="Shrink your .ytd files offline" width="640">

<a href="https://github.com/LemonsDropsLemon/FiveM-Asset-Optimiser/releases"><img alt="Release 1.0.0" src="https://img.shields.io/badge/release-1.0.0-CD592F?style=for-the-badge&labelColor=2A2120"></a>
<img alt="Windows 10 and 11" src="https://img.shields.io/badge/windows-10%20%7C%2011-A8431F?style=for-the-badge&labelColor=2A2120">
<img alt="Built with Rust" src="https://img.shields.io/badge/built%20with-Rust-E06A3D?style=for-the-badge&labelColor=2A2120&logo=rust&logoColor=white">
<a href="https://github.com/LemonsDropsLemon/FiveM-Asset-Optimiser/commit/6e54be96f32bac01570f2d11f49f0b3ffc3165e4"><img alt="PolyForm Noncommercial License" src="https://img.shields.io/badge/licence-PolyForm%20Noncommercial-F28F67?style=for-the-badge&labelColor=2A2120"></a>

### [⬇ Download Squeeze Textures](https://github.com/LemonsDropsLemon/FiveM-Asset-Optimiser/releases)

<img width="1041" alt="The Squeeze Textures window" src="https://github.com/user-attachments/assets/4083595c-f585-49f1-893d-4fb346c2028e">

</div>

## What it does

| | |
| --- | --- |
| **Whole packs** | Drop files or a vehicle pack folder. Every `.ytd` in every subfolder is found |
| **Your sizes** | Max size, per-size rules, custom size, normal / spec maps and name exclusions |
| **Every format** | DXT1, DXT3, DXT5, ATI1, ATI2, BC7 and uncompressed, with one mip level or many |
| **Replace in place** | Overwrite the originals in one click, with a backup on by default |
| **Offline** | No networking code |

## Quick start

1. Drop `.ytd` files or a vehicle pack folder on the window.
2. Pick your sizes.
3. Press **Compress**.
4. Press **Replace originals**, or copy the new files out with **Open folder**.

> [!IMPORTANT]
> Compressed files are temporary. Do step 4 **before closing the app**.

## Your files

- **Compressed files** are held in a private folder in the system temp directory, deleted when you close the app.
  If the PC loses power or the app is killed, the leftovers are deleted the next time it starts.
- **Backups** go to `Squeeze Textures\Backups` in your home folder, outside your pack so FiveM never loads them.
- **Changed files** are left alone: an original edited after it was compressed is not replaced.

<details>
<summary><b>How resizing works</b></summary>

<br>

If a texture already holds a mip of the wanted size, the bigger ones are dropped with no quality loss.
Otherwise it is resized and re-encoded, which loses a little quality.

BC7 is re-encoded using BC7 mode 6, which is weaker on blocks with sharply different colours.

**Formats:** DXT1, DXT3, DXT5, ATI1, ATI2, BC7, A8R8G8B8, X8R8G8B8, A8B8G8R8, A1R5G5B5, A8 and L8.
Gen9 / Enhanced (RSC8) files are not supported.

</details>

<details>
<summary><b>🛡️ Safety</b></summary>

<br>

- No networking code.
- The app creates files only in its temp folder and, for backups, in `Squeeze Textures` in your home folder.
  **Replace originals**, after you confirm, also overwrites the `.ytd` files you added, using a temporary file beside each one.
- This is enforced by the app's own code, not by an operating system sandbox.
- The exe is not code signed, so Windows SmartScreen may warn on first run.

</details>

<details>
<summary><b>🛠️ Build from source</b></summary>

<br>

You need [Node.js](https://nodejs.org) and, once, [Rust](https://rustup.rs) (current stable).
On Windows, accept the Visual Studio C++ Build Tools when the Rust installer offers them.
No `npm install` is needed. The first build downloads the Rust libraries listed in `Cargo.lock`.

```sh
npm run dev     # run the app
npm run dist    # build dist\Squeeze Textures.exe
npm test        # run the engine and safety tests
```

`audio.ico` in the project folder is the exe's icon.

</details>

<div align="center">
<sub>Copyright © 2026 Lemon. Licensed under the <a href="LICENSE">PolyForm Noncommercial License 1.0.0</a>.</sub>
</div>
