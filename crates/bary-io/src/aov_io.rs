//! Zero-dependency IEEE-754 Float32 OpenEXR (`.exr`) and NumPy (`.npy`) AOV writers.
//!
//! Designed for AI video relighting (ComfyUI / ControlNet), world-model training, neural rendering,
//! robotics depth/segmentation datasets, and VFX compositing (Blender / Nuke / DaVinci Resolve)
//! without requiring any C++ libraries or 8-bit quantization.

use std::path::Path;

/// One named float32 image plane for single- or multi-layer OpenEXR export.
#[derive(Debug, Clone, Copy)]
pub struct ExrChannel<'a> {
    pub name: &'a str,
    pub data: &'a [f32],
}

fn format_npy_shape(shape: &[usize]) -> String {
    match shape.len() {
        0 => "()".to_string(),
        1 => format!("({},)", shape[0]),
        _ => {
            let inner: Vec<String> = shape.iter().map(|d| d.to_string()).collect();
            format!("({})", inner.join(", "))
        }
    }
}

fn build_npy_header(descr: &str, shape: &[usize]) -> Result<Vec<u8>, String> {
    let shape_str = format_npy_shape(shape);
    let dict = format!("{{'descr': '{descr}', 'fortran_order': False, 'shape': {shape_str}, }}");
    // NumPy v1.0 preamble is 10 bytes: magic(6) + version(2) + header_len(2)
    let unpadded = 10 + dict.len() + 1; // +1 for trailing '\n'
    let padded = unpadded.div_ceil(64) * 64;
    let pad_spaces = padded - unpadded;
    let header_len = dict.len() + pad_spaces + 1;
    let header_len_u16 = u16::try_from(header_len)
        .map_err(|_| format!("NPY header too large: {header_len} bytes"))?;

    let mut out = Vec::with_capacity(padded);
    out.extend_from_slice(b"\x93NUMPY\x01\x00");
    out.extend_from_slice(&header_len_u16.to_le_bytes());
    out.extend_from_slice(dict.as_bytes());
    out.resize(out.len() + pad_spaces, b' ');
    out.push(b'\n');
    Ok(out)
}

/// Encode a contiguous C-order IEEE-754 little-endian float32 tensor in NumPy `.npy` v1.0 format.
pub fn encode_npy_f32(shape: &[usize], data: &[f32]) -> Result<Vec<u8>, String> {
    let expected: usize = shape
        .iter()
        .try_fold(1usize, |acc, &d| acc.checked_mul(d))
        .ok_or_else(|| "NPY shape element count overflow".to_string())?;
    if data.len() != expected {
        return Err(format!(
            "NPY f32 length mismatch: shape {:?} expects {expected} elements, got {}",
            shape,
            data.len()
        ));
    }
    let mut out = build_npy_header("<f4", shape)?;
    out.reserve(data.len() * 4);
    for &v in data {
        out.extend_from_slice(&v.to_le_bytes());
    }
    Ok(out)
}

/// Encode a contiguous C-order little-endian uint32 tensor in NumPy `.npy` v1.0 format.
pub fn encode_npy_u32(shape: &[usize], data: &[u32]) -> Result<Vec<u8>, String> {
    let expected: usize = shape
        .iter()
        .try_fold(1usize, |acc, &d| acc.checked_mul(d))
        .ok_or_else(|| "NPY shape element count overflow".to_string())?;
    if data.len() != expected {
        return Err(format!(
            "NPY u32 length mismatch: shape {:?} expects {expected} elements, got {}",
            shape,
            data.len()
        ));
    }
    let mut out = build_npy_header("<u4", shape)?;
    out.reserve(data.len() * 4);
    for &v in data {
        out.extend_from_slice(&v.to_le_bytes());
    }
    Ok(out)
}

/// Write a float32 NumPy `.npy` file to disk.
pub fn write_npy_f32(path: impl AsRef<Path>, shape: &[usize], data: &[f32]) -> Result<(), String> {
    let bytes = encode_npy_f32(shape, data)?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

/// Write a uint32 NumPy `.npy` file to disk.
pub fn write_npy_u32(path: impl AsRef<Path>, shape: &[usize], data: &[u32]) -> Result<(), String> {
    let bytes = encode_npy_u32(shape, data)?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

fn write_exr_attr(out: &mut Vec<u8>, name: &str, attr_type: &str, value: &[u8]) {
    out.extend_from_slice(name.as_bytes());
    out.push(0);
    out.extend_from_slice(attr_type.as_bytes());
    out.push(0);
    out.extend_from_slice(&(value.len() as i32).to_le_bytes());
    out.extend_from_slice(value);
}

/// Encode a standards-compliant OpenEXR 2.0 single-part scanline `FLOAT` (32-bit IEEE-754) image
/// with arbitrary single- or multi-layer channels (e.g. `R/G/B`, `normal.X/Y/Z`, `depth.Z`, `motion.X/Y`).
///
/// Channels are automatically sorted lexicographically by ASCII name per the OpenEXR specification.
pub fn encode_exr_f32(
    width: u32,
    height: u32,
    channels: &[ExrChannel<'_>],
) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err("EXR width and height must be non-zero".into());
    }
    if channels.is_empty() {
        return Err("EXR requires at least one channel".into());
    }
    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "EXR dimensions overflow".to_string())?;

    let mut sorted: Vec<ExrChannel<'_>> = channels.to_vec();
    for ch in &sorted {
        if ch.name.is_empty() || ch.name.len() > 255 || ch.name.as_bytes().contains(&0) {
            return Err(format!("invalid EXR channel name: {:?}", ch.name));
        }
        if ch.data.len() != pixel_count {
            return Err(format!(
                "EXR channel '{}' expects {} pixels ({}x{}), got {}",
                ch.name,
                pixel_count,
                width,
                height,
                ch.data.len()
            ));
        }
    }
    // OpenEXR spec mandates strict lexicographical ordering of channels in both header & scanline data
    crate::svg_blueprint::heapsort_by(&mut sorted, |a, b| a.name.as_bytes() > b.name.as_bytes());
    for pair in sorted.windows(2) {
        if pair[0].name == pair[1].name {
            return Err(format!("duplicate EXR channel name: '{}'", pair[0].name));
        }
    }

    let row_bytes_per_ch = (width as usize) * 4;
    let scanline_pixel_bytes = sorted.len() * row_bytes_per_ch;
    let scanline_chunk_bytes = 8 + scanline_pixel_bytes; // y(i32) + size(i32) + pixel rows

    let mut out = Vec::with_capacity(512 + (height as usize) * (8 + scanline_chunk_bytes));
    // 1. OpenEXR magic (20000630u32 LE) + version 2 (scanline single-part, short names)
    out.extend_from_slice(&[0x76, 0x2F, 0x31, 0x01]);
    out.extend_from_slice(&2u32.to_le_bytes());

    // 2. Mandatory OpenEXR Header Attributes
    let mut chlist = Vec::new();
    for ch in &sorted {
        chlist.extend_from_slice(ch.name.as_bytes());
        chlist.push(0);
        chlist.extend_from_slice(&2i32.to_le_bytes()); // pixel_type = 2 (FLOAT)
        chlist.push(0); // pLinear = 0
        chlist.extend_from_slice(&[0u8; 3]); // reserved
        chlist.extend_from_slice(&1i32.to_le_bytes()); // xSampling = 1
        chlist.extend_from_slice(&1i32.to_le_bytes()); // ySampling = 1
    }
    chlist.push(0); // chlist terminator
    write_exr_attr(&mut out, "channels", "chlist", &chlist);

    write_exr_attr(&mut out, "compression", "compression", &[0u8]); // NO_COMPRESSION

    let mut box2i = [0u8; 16];
    box2i[0..4].copy_from_slice(&0i32.to_le_bytes());
    box2i[4..8].copy_from_slice(&0i32.to_le_bytes());
    box2i[8..12].copy_from_slice(&((width - 1) as i32).to_le_bytes());
    box2i[12..16].copy_from_slice(&((height - 1) as i32).to_le_bytes());
    write_exr_attr(&mut out, "dataWindow", "box2i", &box2i);
    write_exr_attr(&mut out, "displayWindow", "box2i", &box2i);

    write_exr_attr(&mut out, "lineOrder", "lineOrder", &[0u8]); // INCREASING_Y
    write_exr_attr(&mut out, "pixelAspectRatio", "float", &1.0f32.to_le_bytes());

    let mut center = [0u8; 8];
    center[0..4].copy_from_slice(&0.0f32.to_le_bytes());
    center[4..8].copy_from_slice(&0.0f32.to_le_bytes());
    write_exr_attr(&mut out, "screenWindowCenter", "v2f", &center);
    write_exr_attr(&mut out, "screenWindowWidth", "float", &1.0f32.to_le_bytes());

    // Header terminator
    out.push(0);

    // 3. Scanline Offset Table (u64 LE per scanline)
    let first_chunk_offset = (out.len() + (height as usize) * 8) as u64;
    for y in 0..(height as usize) {
        let off = first_chunk_offset + (y * scanline_chunk_bytes) as u64;
        out.extend_from_slice(&off.to_le_bytes());
    }

    // 4. Scanline Data Chunks (row y, channels in sorted ASCII order, f32 LE)
    let w_usize = width as usize;
    let payload_size_i32 = scanline_pixel_bytes as i32;
    for y in 0..(height as usize) {
        out.extend_from_slice(&(y as i32).to_le_bytes());
        out.extend_from_slice(&payload_size_i32.to_le_bytes());
        let row_start = y * w_usize;
        let row_end = row_start + w_usize;
        for ch in &sorted {
            for &val in &ch.data[row_start..row_end] {
                let clean = if val.is_finite() { val } else { 0.0 };
                out.extend_from_slice(&clean.to_le_bytes());
            }
        }
    }

    Ok(out)
}

/// Write an OpenEXR 2.0 float32 `.exr` file to disk.
pub fn write_exr_f32(
    path: impl AsRef<Path>,
    width: u32,
    height: u32,
    channels: &[ExrChannel<'_>],
) -> Result<(), String> {
    let bytes = encode_exr_f32(width, height, channels)?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}
