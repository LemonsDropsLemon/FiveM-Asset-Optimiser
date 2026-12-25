use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use squeeze_textures::engine::{
    self, Alpha, Options,
    pixels::{self, Format},
};
use squeeze_textures::{jobs, vault::Vault};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};

const ALL: [Format; 12] = [
    Format::Dxt1,
    Format::Dxt3,
    Format::Dxt5,
    Format::Ati1,
    Format::Ati2,
    Format::Bc7,
    Format::A8R8G8B8,
    Format::X8R8G8B8,
    Format::A8B8G8R8,
    Format::A1R5G5B5,
    Format::A8,
    Format::L8,
];

fn gradient(w: usize, h: usize) -> Vec<[u8; 4]> {
    (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            [(x * 255 / w) as u8, (y * 255 / h) as u8, ((x + y) * 127 / (w + h)) as u8, 255]
        })
        .collect()
}

/// (name, format, width, height, mip levels)
fn ytd(textures: &[(&str, Format, usize, usize, usize)]) -> Vec<u8> {
    let mut sys = vec![0u8; 8192];
    let mut gfx = Vec::new();
    let put = |d: &mut Vec<u8>, o: usize, v: &[u8]| d[o..o + v.len()].copy_from_slice(v);
    let ptr = |v: u64| v.to_le_bytes();
    put(&mut sys, 0x08, &ptr(0x5000_0040));
    put(&mut sys, 0x49, &[1]);
    put(&mut sys, 0x30, &ptr(0x5000_0060));
    put(&mut sys, 0x38, &(textures.len() as u16).to_le_bytes());
    for (i, &(name, f, w, h, levels)) in textures.iter().enumerate() {
        let at = 0x200 + i * 0x90;
        let off = gfx.len();
        let mut level = gradient(w, h);
        let (mut lw, mut lh) = (w, h);
        for _ in 0..levels {
            gfx.extend(pixels::encode(&level, f, lw, lh));
            level = pixels::resize(&level, lw, lh, lw / 2, lh / 2, false);
            (lw, lh) = (lw / 2, lh / 2);
        }
        let len = gfx.len() - off;
        gfx.resize(gfx.len().div_ceil(16) * 16, 0);
        put(&mut sys, 0x60 + i * 8, &ptr(0x5000_0000 + at as u64));
        put(&mut sys, at + 0x28, &ptr(0x5000_1000 + i as u64 * 32));
        put(&mut sys, 0x1000 + i * 32, name.as_bytes());
        put(&mut sys, at + 0x40, &((len.div_ceil(4096) as u32) << 12).to_le_bytes());
        for (o, v) in [(0x50, w), (0x52, h), (0x54, 1), (0x56, f.level_bytes(w, h) / h)] {
            put(&mut sys, at + o, &(v as u16).to_le_bytes());
        }
        put(&mut sys, at + 0x58, &f.code().to_le_bytes());
        sys[at + 0x5D] = levels as u8;
        put(&mut sys, at + 0x70, &ptr(0x6000_0000 + off as u64));
    }
    let shift = (0..16).find(|s| (0x200usize << s) * 256 >= gfx.len()).unwrap();
    gfx.resize((0x200usize << shift) * 256, 0);
    let mut head = b"RSC7".to_vec();
    for v in [13u32, 1 << 17, (1 << 4) | shift as u32] {
        head.extend(v.to_le_bytes());
    }
    let mut e = DeflateEncoder::new(head, Compression::fast());
    e.write_all(&sys).unwrap();
    e.write_all(&gfx).unwrap();
    e.finish().unwrap()
}

/// (format code, width, height, levels, top mip bytes) for each texture.
fn read(file: &[u8]) -> Vec<(u32, usize, usize, usize, Vec<u8>)> {
    let mut d = Vec::new();
    DeflateDecoder::new(&file[16..]).read_to_end(&mut d).unwrap();
    let u16_at = |o: usize| u16::from_le_bytes([d[o], d[o + 1]]) as usize;
    let u32_at = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
    (0..u16_at(0x38))
        .map(|i| {
            let at = (u32_at(0x60 + i * 8) - 0x5000_0000) as usize;
            let (w, h, stride) = (u16_at(at + 0x50), u16_at(at + 0x52), u16_at(at + 0x56));
            let off = 8192 + (u32_at(at + 0x70) - 0x6000_0000) as usize;
            (u32_at(at + 0x58), w, h, d[at + 0x5D] as usize, d[off..off + stride * h].to_vec())
        })
        .collect()
}

fn max(n: u32) -> Options {
    Options {
        max: Some(n),
        ..Options::default()
    }
}

fn error(rgba: &[[u8; 4]], other: &[[u8; 4]], channels: usize) -> f64 {
    let total: f64 = rgba
        .iter()
        .zip(other)
        .map(|(a, b)| (0..channels).map(|c| (a[c] as f64 - b[c] as f64).powi(2)).sum::<f64>())
        .sum();
    (total / (rgba.len() * channels) as f64).sqrt()
}

#[test]
fn every_format_shrinks_from_a_single_mip_and_looks_right() {
    for f in ALL {
        let out = engine::shrink(&ytd(&[("body", f, 256, 256, 1)]), &max(64), &|_| {}).unwrap_or_else(|e| panic!("{f:?}: {e}"));
        let (code, w, h, levels, data) = read(&out.bytes).remove(0);
        assert_eq!((code, w, h, levels), (f.code(), 64, 64, 1), "{f:?}");
        let got = pixels::decode(&data, f, 64, 64);
        let want = pixels::resize(&gradient(256, 256), 256, 256, 64, 64, false);
        let channels = match f {
            Format::A8 | Format::L8 | Format::Ati1 => 1,
            Format::Ati2 => 2,
            _ => 3,
        };
        let e = error(&want, &got, channels);
        assert!(e < 8.0, "{f:?} error {e}");
    }
}

#[test]
fn existing_mip_is_reused_byte_for_byte() {
    let file = ytd(&[("body", Format::Dxt5, 256, 256, 5)]);
    let second = pixels::encode(&pixels::resize(&gradient(256, 256), 256, 256, 128, 128, false), Format::Dxt5, 128, 128);
    let out = engine::shrink(&file, &max(128), &|_| {}).unwrap();
    let t = read(&out.bytes).remove(0);
    assert_eq!((t.1, t.2, t.3), (128, 128, 4));
    assert_eq!(t.4, second);
}

#[test]
fn rules_custom_tags_normals_and_odd_shapes() {
    let file = ytd(&[
        ("a_sign", Format::Dxt1, 512, 512, 1),
        ("paint_n", Format::Ati2, 512, 512, 1),
        ("ruled", Format::Bc7, 256, 256, 1),
        ("odd", Format::A8R8G8B8, 384, 384, 1),
        ("wide", Format::Dxt1, 512, 128, 3),
    ]);
    let mut o = Options {
        tags: vec!["sign".into()],
        custom: Some((384, 256)),
        ..Options::default()
    };
    o.rules[4] = Some(64); // 256 textures
    o.rules[3] = Some(256); // 512 textures
    let out = engine::shrink(&file, &o, &|_| {}).unwrap();
    let dims: Vec<_> = read(&out.bytes).iter().map(|t| (t.1, t.2)).collect();
    // Tagged and normal maps stay because their own setting is "Unchanged".
    assert_eq!(dims, [(512, 512), (512, 512), (64, 64), (256, 256), (256, 64)]);
}

#[test]
fn opaque_dxt5_becomes_dxt1() {
    let o = Options {
        alpha: Alpha::Exact,
        ..Options::default()
    };
    let out = engine::shrink(&ytd(&[("body", Format::Dxt5, 128, 128, 1)]), &o, &|_| {}).unwrap();
    assert_eq!(read(&out.bytes)[0].0, Format::Dxt1.code());
}

#[test]
fn damaged_files_are_rejected_without_panicking() {
    let good = ytd(&[("body", Format::Dxt1, 128, 128, 1)]);
    for n in (0..good.len()).step_by(7) {
        let _ = engine::shrink(&good[..n], &max(64), &|_| {});
        let mut bad = good.clone();
        bad[n] ^= 0xFF;
        let _ = engine::shrink(&bad, &max(64), &|_| {});
    }
    // Damage inside the decompressed records, where offsets and sizes live.
    let mut plain = Vec::new();
    DeflateDecoder::new(&good[16..]).read_to_end(&mut plain).unwrap();
    for at in (0..0x300).chain(0x1000..0x1010) {
        for value in [0, 1, 0x7F, 0xFF] {
            let mut d = plain.clone();
            d[at] = value;
            let mut e = DeflateEncoder::new(good[..16].to_vec(), Compression::fast());
            e.write_all(&d).unwrap();
            let _ = engine::shrink(&e.finish().unwrap(), &max(64), &|_| {});
        }
    }
}

fn scratch(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("squeeze-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn vault_never_writes_outside_or_over_anything() {
    let dir = scratch("vault");
    let v = Vault::at(dir.join("Squeeze Textures"), &dir).unwrap();
    for bad in ["../x.ytd", "/etc/x.ytd", "a/../../x.ytd", ""] {
        assert!(v.write_new("", Path::new(bad), b"x").is_err(), "{bad}");
    }
    assert!(v.write_new("..", Path::new("x.ytd"), b"x").is_err());
    let first = v.write_new("", Path::new("pack/x.ytd"), b"1").unwrap();
    let second = v.write_new("", Path::new("pack/x.ytd"), b"2").unwrap();
    assert_ne!(first, second);
    assert_eq!(second.file_name(), first.file_name());
    assert_eq!(std::fs::read(first).unwrap(), b"1");
    #[cfg(unix)]
    {
        std::fs::create_dir(dir.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(dir.join("elsewhere"), v.output().join("link")).unwrap();
        assert!(v.write_new("", Path::new("link/x.ytd"), b"x").is_err());
        assert!(!dir.join("elsewhere/x.ytd").exists());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn replace_overwrites_backs_up_and_refuses_changed_files() {
    let dir = scratch("replace");
    std::fs::create_dir_all(dir.join("pack")).unwrap();
    let original = ytd(&[("body", Format::Dxt1, 256, 256, 1)]);
    for name in ["a.ytd", "b.ytd"] {
        std::fs::write(dir.join("pack").join(name), &original).unwrap();
    }
    let v = Vault::at(dir.join("Squeeze Textures"), &dir).unwrap();
    let (found, _) = jobs::collect(&[dir.join("pack")], 1 << 30);
    let (tx, rx) = std::sync::mpsc::channel();
    jobs::start(found.iter().cloned().enumerate().map(|(i, f)| (i as u64, f)).collect(), max(64), v.clone(), 1, tx, || {});
    let mut done: Vec<_> = rx
        .iter()
        .filter_map(|e| match e {
            jobs::Event::Done(id, r) => Some((id, found[id as usize].clone(), r.unwrap())),
            _ => None,
        })
        .collect();
    done.sort_by_key(|d| d.0);
    // b.ytd is edited after compression, so it must be left alone.
    std::fs::write(dir.join("pack/b.ytd"), b"edited by someone else").unwrap();
    let smaller = std::fs::read(&done[0].2.output).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    jobs::replace(done, v.clone(), true, tx, || {});
    let results: Vec<bool> = rx.iter().map(|r| r.1.is_ok()).collect();
    assert_eq!(results, [true, false]);
    assert_eq!(std::fs::read(dir.join("pack/a.ytd")).unwrap(), smaller);
    assert_eq!(std::fs::read(dir.join("pack/b.ytd")).unwrap(), b"edited by someone else");
    assert_eq!(std::fs::read(v.backups().join("backup-1/pack/a.ytd.bak")).unwrap(), original);
    assert_eq!(std::fs::read_dir(dir.join("pack")).unwrap().count(), 2);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn temporary_files_are_removed_on_close_and_after_a_crash() {
    let dir = scratch("session");
    let home = dir.join("Squeeze Textures");
    let first = Vault::at(home.clone(), &dir).unwrap();
    let kept = first.write_new("", Path::new("a.ytd"), b"x").unwrap();
    // A second copy of the app must not delete the first one's files.
    let second = Vault::at(home.clone(), &dir).unwrap();
    assert!(kept.exists());
    let output = second.output();
    drop(second);
    assert!(!output.exists());
    first.clean_up();
    assert!(!kept.exists());
    assert!(first.write_new("", Path::new("b.ytd"), b"x").is_err(), "nothing may be written after clean up");
    assert!(!home.exists());
    // What a power cut leaves behind: a session folder whose lock nobody holds.
    let stale = dir.join("squeeze-textures-session-1-1");
    std::fs::create_dir_all(stale.join("Output")).unwrap();
    std::fs::write(stale.join("session.lock"), b"").unwrap();
    let _next = Vault::at(home, &dir).unwrap();
    assert!(!stale.exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn folder_run_keeps_structure_and_leaves_originals_alone() {
    let dir = scratch("jobs");
    let stream = dir.join("pack/stream");
    std::fs::create_dir_all(&stream).unwrap();
    let original = ytd(&[("body", Format::Dxt1, 256, 256, 1)]);
    std::fs::write(stream.join("car.ytd"), &original).unwrap();
    std::fs::write(stream.join("broken.ytd"), b"nope").unwrap();
    std::fs::write(stream.join("car.yft"), b"model").unwrap();
    let (found, skipped) = jobs::collect(&[dir.join("pack")], 1 << 30);
    assert_eq!((found.len(), skipped), (2, 1));
    let v = Vault::at(dir.join("Squeeze Textures"), &dir).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    jobs::start(found.into_iter().enumerate().map(|(i, f)| (i as u64, f)).collect(), max(64), v.clone(), 4, tx, || {});
    let results: Vec<bool> = rx
        .iter()
        .filter_map(|e| match e {
            jobs::Event::Done(_, r) => Some(r.is_ok()),
            _ => None,
        })
        .collect();
    assert_eq!(results.iter().filter(|&&ok| ok).count(), 1);
    assert!(v.output().join("pack/stream/car.ytd").exists());
    assert_eq!(std::fs::read(stream.join("car.ytd")).unwrap(), original);
    std::fs::remove_dir_all(dir).unwrap();
}
