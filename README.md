# Squeeze Textures

A local desktop app that shrinks the textures inside GTA V / FiveM `.ytd` files.

**Download:** https://github.com/LemonsDropsLemon/FiveM-Asset-Optimiser/releases/tag/1.1.2v

Squeeze Textures reduces `.ytd` file sizes directly on your computer. Your files are never uploaded anywhere. It is the texture-only sibling of Squeeze.

## Features

- Shrinks `.ytd` textures locally on your device
- Drop single files, or the first folder of a vehicle pack. Every `.ytd` in every subfolder is found
- **Resizes any texture, with or without mip maps.** A 1024x1024 texture with a single mip can now be turned into 512x512
- **Max texture size:** a hard limit that also catches anything above the higest texture target 4096
- **Per-size rules:** choose a target for each of 4096, 2048, 1024, 512, 256 and 128 textures
- **Custom size:** target an exact resolution of your choice
- **Normal / spec maps (`_n`, `_s`):** give them their own size
- **Exclusion tags:** add as many as you like. Any texture whose name contains a tag gets its own size (for example `sign` for liveries inside a YTD)
- **Unused alpha removal:** converts DXT5 textures to DXT1 when the alpha is fully or nearly opaque
- A live "What will happen" summary of your settings
- CPU usage setting and live progress for every file
- Files up to 10 GB each (2 GB by default, change it under Advanced)
- Replace the originals in place, with an optional `.bak` backup
- A compact window that starts at a sensible size, with a scrolling settings panel

## How resizing works

1. **Mip levels are dropped first.** If a texture has spare mip levels, the biggest ones are removed (1024 becomes 512). This copies the remaining data byte for byte, so it is lossless.
2. **Textures with no spare mips are resampled.** The picture is decoded, averaged down 2x2 per step, and encoded back to the same format. This adds a small amount of compression loss, so it is not lossless.
3. **Alpha removal (optional).** DXT5 textures with unused alpha become DXT1, and the conversion is only applied when it leaves the picture unchanged.

Resampling works for DXT1, DXT3, DXT5, ATI1, ATI2 and the uncompressed formats (A8R8G8B8, X8R8G8B8, A8B8G8R8, A1R5G5B5, A8, L8).

## Limitations

- **BC7** textures with a single mip cannot be resized (no encoder yet). They are kept as they are.
- Block-compressed textures must stay a multiple of 4 pixels in each direction. Sizes that cannot be halved cleanly are left alone.
- Gen9 / Enhanced files are left unchanged, unsupported so far.
- Textures that would not get smaller are left alone.

## Installation

1. Download the setup from the release page
2. Run it

## Using it

1. Drop `.ytd` files or a vehicle pack folder onto the window
2. Choose your sizes, exclusion tags and alpha handling
3. Press **Compress files**
4. Press **Replace** to overwrite the originals (optionally keeping a `.bak` backup), or save copies to a new folder

A file that changed after it was compressed is never overwritten. Backups are stored in a separate folder next to the one you added, so FiveM never loads them.

## Privacy

All compression happens locally on your device. Nothing is uploaded to an external server.

## Requirements

- Windows, macOS or Linux
- A CPU :)

## Support
Im always open for help, join my discord!
https://discord.gg/SB3AUSYJYN

---
<img width="748" height="1087" alt="image" src="https://github.com/user-attachments/assets/ad1be1d6-3690-4ef6-a8cd-71343c2f4aa8" />

# Recommended settings
<img width="702" height="919" alt="image" src="https://github.com/user-attachments/assets/3cbc1753-331f-4fa1-8268-5e5e8c2fe77d" />

**Download:** https://github.com/LemonsDropsLemon/FiveM-Asset-Optimiser/releases/tag/1.1.2v

**Squeeze Textures - Shrink your .ytd files locally.**
