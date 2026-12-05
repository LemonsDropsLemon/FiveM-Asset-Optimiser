# Squeeze-Textures
A local desktop app that shrinks the textures inside GTA V / FiveM ".ytd" files :]

Download
https://github.com/LemonsDropsLemon/FiveM-Asset-Optimiser/releases/tag/1.0.0v

Squeeze Textures reduces `.ytd` file sizes directly on your computer without uploading your files anywhere. It is the texture-only sibling of Squeeze.

## Features

- Shrinks ".ytd" textures locally on your device
- Drop single files or the first folder of a vehicle pack, every ".ytd" in every subfolder is found
- Set the max texture size, normal / spec map size, colour count and alpha handling yourself
- Exclusion tags: add as many as you like, and any texture whose name contains a tag gets its own size (for example "sign" for liveries inside of the YTD)
- A live "What will happen" summary of your settings
- Support for files up to 10 GB each (2 GB by default, change it under Advanced)
- CPU usage settings and live progress for every file
- Replace the originals in place, with an optional `.bak` backup

## How it works

1. Every mip level of each texture is decoded to plain RGBA.
2. The picture is reduced to a limited palette (median cut, like PNG-8).
3. It is encoded back to the same DXT format with Squeeze's own encoder.

The simplified blocks deflate far better inside the ".ytd". Optionally it also drops the biggest mip levels (1024 becomes 512, copied byte for byte) and turns DXT5 textures with unused alpha into DXT1.

Textures that would look too different (under about 30 dB PSNR), or that don't get smaller, are left alone. Gen9 / Enhanced (`RSC8`) files are left unchanged.

## Installation

1. Download the setup and run it

## Using it

1. Drop `.ytd` files or a vehicle pack folder onto the window
2. Choose your sizes, colour reduction and exclusion tags
3. Press **Compress files**
4. Press **Replace** to overwrite the originals, or save copies to a new folder

A file that changed after it was compressed is never overwritten.

## Privacy

All compression takes place locally on your device. Files are not uploaded to external servers like many browser sites

## Requirements
- Windows, macOS or Linux
- A CPU

---

**Squeeze Textures - Shrink your .ytd files locally.**

<img width="884" height="1287" alt="image" src="https://github.com/user-attachments/assets/49c8f746-1301-4b1d-afb4-7dd06339cdab" />

Download
https://github.com/LemonsDropsLemon/FiveM-Asset-Optimiser/releases/tag/1.0.0v
