//! Pure-Rust Zero-Dependency C-ABI Dynamic Loader for Intel OpenImageDenoise 2.x (Apache-2.0).
//!
//! Powers **`bary-pro`** (`< 100 MiB` self-contained cinema tier): runs OIDN 2.x (`OIDN_DEVICE_TYPE_DEFAULT`,
//! selecting Apple Metal GPU when `libOpenImageDenoise_device_metal` is present or multi-core AMX/NEON CPU
//! automatically) directly on Bary's unbiased Linear HDR Beauty + Demodulated Albedo + World Normal AOVs!

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const OIDN_DEVICE_TYPE_DEFAULT: c_int = 0;
const OIDN_FORMAT_FLOAT3: c_int = 3;
const OIDN_QUALITY_BALANCED: c_int = 5;
const OIDN_QUALITY_HIGH: c_int = 6;
const OIDN_ERROR_NONE: c_int = 0;

type OidnDevice = *mut c_void;
type OidnBuffer = *mut c_void;
type OidnFilter = *mut c_void;

type FnNewDevice = unsafe extern "C" fn(c_int) -> OidnDevice;
type FnCommitDevice = unsafe extern "C" fn(OidnDevice);
type FnReleaseDevice = unsafe extern "C" fn(OidnDevice);
type FnGetDeviceError = unsafe extern "C" fn(OidnDevice, *mut *const c_char) -> c_int;
type FnGetDeviceInt = unsafe extern "C" fn(OidnDevice, *const c_char) -> c_int;

type FnNewBuffer = unsafe extern "C" fn(OidnDevice, usize) -> OidnBuffer;
type FnWriteBuffer = unsafe extern "C" fn(OidnBuffer, usize, usize, *const c_void);
type FnReadBuffer = unsafe extern "C" fn(OidnBuffer, usize, usize, *mut c_void);
type FnReleaseBuffer = unsafe extern "C" fn(OidnBuffer);

type FnNewFilter = unsafe extern "C" fn(OidnDevice, *const c_char) -> OidnFilter;
type FnSetFilterImage = unsafe extern "C" fn(
    OidnFilter,
    *const c_char,
    OidnBuffer,
    c_int,
    usize,
    usize,
    usize,
    usize,
    usize,
);
type FnSetFilterBool = unsafe extern "C" fn(OidnFilter, *const c_char, bool);
type FnSetFilterInt = unsafe extern "C" fn(OidnFilter, *const c_char, c_int);
type FnCommitFilter = unsafe extern "C" fn(OidnFilter);
type FnExecuteFilter = unsafe extern "C" fn(OidnFilter);
type FnReleaseFilter = unsafe extern "C" fn(OidnFilter);

#[cfg(unix)]
unsafe extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

#[cfg(unix)]
const RTLD_NOW: c_int = 0x2;
#[cfg(unix)]
const RTLD_LOCAL: c_int = 0x4;

struct OidnVtable {
    new_device: FnNewDevice,
    commit_device: FnCommitDevice,
    #[allow(dead_code)]
    release_device: FnReleaseDevice,
    get_device_error: FnGetDeviceError,
    get_device_int: FnGetDeviceInt,
    new_buffer: FnNewBuffer,
    write_buffer: FnWriteBuffer,
    read_buffer: FnReadBuffer,
    release_buffer: FnReleaseBuffer,
    new_filter: FnNewFilter,
    set_filter_image: FnSetFilterImage,
    set_filter_bool: FnSetFilterBool,
    set_filter_int: FnSetFilterInt,
    commit_filter: FnCommitFilter,
    execute_filter: FnExecuteFilter,
    release_filter: FnReleaseFilter,
}

/// Process-wide cached Intel OIDN 2.x neural denoiser handle (safe across threads via internal Mutex).
pub struct OidnDenoiser {
    vt: OidnVtable,
    device: Mutex<OidnDevice>,
    device_label: &'static str,
    lib_path: String,
}

// SAFETY: `OidnDevice` is exclusively accessed while holding `self.device` Mutex.
unsafe impl Send for OidnDenoiser {}
unsafe impl Sync for OidnDenoiser {}

static GLOBAL_OIDN: OnceLock<Result<OidnDenoiser, String>> = OnceLock::new();

impl OidnDenoiser {
    /// Lazily load OIDN 2.x from `$BARY_OIDN_LIB`, `<exe_dir>/lib/`, Homebrew, or system library paths.
    pub fn global() -> Result<&'static Self, String> {
        GLOBAL_OIDN
            .get_or_init(Self::load_system)
            .as_ref()
            .map_err(Clone::clone)
    }

    pub fn is_available() -> bool {
        Self::global().is_ok()
    }

    pub fn device_label(&self) -> &'static str {
        self.device_label
    }

    pub fn lib_path(&self) -> &str {
        &self.lib_path
    }

    #[cfg(not(unix))]
    fn load_system() -> Result<Self, String> {
        Err("OIDN dynamic loader is currently supported on macOS/Linux".to_string())
    }

    #[cfg(unix)]
    fn load_system() -> Result<Self, String> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(env_p) = std::env::var("BARY_OIDN_LIB")
            && !env_p.trim().is_empty()
        {
            candidates.push(PathBuf::from(env_p));
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            #[cfg(target_os = "macos")]
            {
                candidates.push(dir.join("lib").join("libOpenImageDenoise.dylib"));
                candidates.push(dir.join("libOpenImageDenoise.dylib"));
                candidates.push(dir.join("../lib/libOpenImageDenoise.dylib"));
            }
            #[cfg(not(target_os = "macos"))]
            {
                candidates.push(dir.join("lib").join("libOpenImageDenoise.so.2"));
                candidates.push(dir.join("lib").join("libOpenImageDenoise.so"));
                candidates.push(dir.join("libOpenImageDenoise.so.2"));
            }
        }
        #[cfg(target_os = "macos")]
        {
            candidates.push(PathBuf::from(
                "/opt/homebrew/opt/open-image-denoise/lib/libOpenImageDenoise.dylib",
            ));
            candidates.push(PathBuf::from(
                "/opt/homebrew/lib/libOpenImageDenoise.dylib",
            ));
            candidates.push(PathBuf::from("/usr/local/lib/libOpenImageDenoise.dylib"));
            candidates.push(PathBuf::from("libOpenImageDenoise.dylib"));
        }
        #[cfg(not(target_os = "macos"))]
        {
            candidates.push(PathBuf::from("libOpenImageDenoise.so.2"));
            candidates.push(PathBuf::from("libOpenImageDenoise.so"));
            candidates.push(PathBuf::from("/usr/lib/libOpenImageDenoise.so.2"));
            candidates.push(PathBuf::from("/usr/local/lib/libOpenImageDenoise.so.2"));
        }

        let mut handle: *mut c_void = std::ptr::null_mut();
        let mut loaded_path = String::new();
        for cand in &candidates {
            if cand.is_absolute() && !Path::new(cand).exists() {
                continue;
            }
            let Ok(cstr) = CString::new(cand.to_string_lossy().as_bytes()) else {
                continue;
            };
            // SAFETY: `cstr` is a valid NUL-terminated path passed to POSIX `dlopen`.
            let h = unsafe { dlopen(cstr.as_ptr(), RTLD_NOW | RTLD_LOCAL) };
            if !h.is_null() {
                handle = h;
                loaded_path = cand.to_string_lossy().into_owned();
                break;
            }
        }
        if handle.is_null() {
            return Err(
                "libOpenImageDenoise not found (set BARY_OIDN_LIB or install open-image-denoise)"
                    .to_string(),
            );
        }

        unsafe fn load_sym<T>(handle: *mut c_void, name: &str) -> Result<T, String> {
            let cstr = CString::new(name).map_err(|e| e.to_string())?;
            let ptr = unsafe { dlsym(handle, cstr.as_ptr()) };
            if ptr.is_null() {
                return Err(format!("missing OIDN symbol '{name}'"));
            }
            Ok(unsafe { std::mem::transmute_copy(&ptr) })
        }

        // SAFETY: All symbols match OpenImageDenoise 2.x `oidn.h` C ABI signatures verbatim.
        let vt = unsafe {
            OidnVtable {
                new_device: load_sym(handle, "oidnNewDevice")?,
                commit_device: load_sym(handle, "oidnCommitDevice")?,
                release_device: load_sym(handle, "oidnReleaseDevice")?,
                get_device_error: load_sym(handle, "oidnGetDeviceError")?,
                get_device_int: load_sym(handle, "oidnGetDeviceInt")?,
                new_buffer: load_sym(handle, "oidnNewBuffer")?,
                write_buffer: load_sym(handle, "oidnWriteBuffer")?,
                read_buffer: load_sym(handle, "oidnReadBuffer")?,
                release_buffer: load_sym(handle, "oidnReleaseBuffer")?,
                new_filter: load_sym(handle, "oidnNewFilter")?,
                set_filter_image: load_sym(handle, "oidnSetFilterImage")?,
                set_filter_bool: load_sym(handle, "oidnSetFilterBool")?,
                set_filter_int: load_sym(handle, "oidnSetFilterInt")?,
                commit_filter: load_sym(handle, "oidnCommitFilter")?,
                execute_filter: load_sym(handle, "oidnExecuteFilter")?,
                release_filter: load_sym(handle, "oidnReleaseFilter")?,
            }
        };

        // SAFETY: Calls OIDN C API with valid enum and checks error immediately.
        let (device, device_label) = unsafe {
            let dev = (vt.new_device)(OIDN_DEVICE_TYPE_DEFAULT);
            if dev.is_null() {
                return Err("oidnNewDevice(DEFAULT) returned NULL".to_string());
            }
            (vt.commit_device)(dev);
            let mut msg_ptr: *const c_char = std::ptr::null();
            let err = (vt.get_device_error)(dev, &mut msg_ptr);
            if err != OIDN_ERROR_NONE {
                let msg = if !msg_ptr.is_null() {
                    CStr::from_ptr(msg_ptr).to_string_lossy().into_owned()
                } else {
                    format!("error code {err}")
                };
                (vt.release_device)(dev);
                return Err(format!("oidnCommitDevice failed: {msg}"));
            }
            let dtype = (vt.get_device_int)(dev, c"type".as_ptr());
            let label = match dtype {
                5 => "oidn_metal_gpu",
                3 => "oidn_cuda_gpu",
                4 => "oidn_hip_gpu",
                2 => "oidn_sycl_gpu",
                _ => "oidn_cpu",
            };
            (dev, label)
        };

        Ok(Self {
            vt,
            device: Mutex::new(device),
            device_label,
            lib_path: loaded_path,
        })
    }

    /// Denoise linear HDR Beauty `[r, g, b, _]` in-place using auxiliary Albedo `[r, g, b, _]`
    /// and World Normal `[nx, ny, nz, _]` AOVs with Intel OIDN 2.x `RT` High-Quality neural filter.
    ///
    /// When `prefilter_aux` is `true` (recommended for low SPP < 24), Albedo & Normal are prefiltered
    /// in-place before the main `cleanAux = true` beauty pass. At higher SPP (>= 24), Bary's GPU
    /// path tracer already accumulates crisp multi-sample anti-aliased Albedo & Normal AOVs so
    /// direct `cleanAux = true` preserves razor-sharp edges without redundant prefilter latency.
    pub fn denoise_hdr_rgba4(
        &self,
        width: u32,
        height: u32,
        color_hdr: &mut [[f32; 4]],
        albedo: &[[f32; 4]],
        normal: &[[f32; 4]],
        prefilter_aux: bool,
    ) -> Result<&'static str, String> {
        let w = width as usize;
        let h = height as usize;
        let n = w.saturating_mul(h);
        if n == 0 || color_hdr.len() < n || albedo.len() < n || normal.len() < n {
            return Err("OIDN input buffer dimensions mismatch".to_string());
        }

        // Pack tightly into contiguous RGB float3 buffers (sanitized against NaN/Inf!)
        let mut col_rgb = vec![0.0f32; n * 3];
        let mut alb_rgb = vec![0.0f32; n * 3];
        let mut nrm_rgb = vec![0.0f32; n * 3];
        for i in 0..n {
            let c = color_hdr[i];
            let a = albedo[i];
            let nv = normal[i];
            let base = i * 3;
            col_rgb[base] = if c[0].is_finite() { c[0].max(0.0) } else { 0.0 };
            col_rgb[base + 1] = if c[1].is_finite() { c[1].max(0.0) } else { 0.0 };
            col_rgb[base + 2] = if c[2].is_finite() { c[2].max(0.0) } else { 0.0 };

            alb_rgb[base] = if a[0].is_finite() { a[0].clamp(0.0, 1.0) } else { 0.5 };
            alb_rgb[base + 1] = if a[1].is_finite() { a[1].clamp(0.0, 1.0) } else { 0.5 };
            alb_rgb[base + 2] = if a[2].is_finite() { a[2].clamp(0.0, 1.0) } else { 0.5 };

            let nx = if nv[0].is_finite() { nv[0] } else { 0.0 };
            let ny = if nv[1].is_finite() { nv[1] } else { 1.0 };
            let nz = if nv[2].is_finite() { nv[2] } else { 0.0 };
            let len = (nx * nx + ny * ny + nz * nz).sqrt();
            if len > 1e-5 {
                nrm_rgb[base] = nx / len;
                nrm_rgb[base + 1] = ny / len;
                nrm_rgb[base + 2] = nz / len;
            } else {
                nrm_rgb[base] = 0.0;
                nrm_rgb[base + 1] = 1.0;
                nrm_rgb[base + 2] = 0.0;
            }
        }

        let byte_size = n * 3 * std::mem::size_of::<f32>();
        let dev_guard = self.device.lock().map_err(|e| e.to_string())?;
        let dev = *dev_guard;

        // SAFETY: All buffers, strides, and lifetimes are strictly scoped and released before return.
        unsafe {
            let buf_col = (self.vt.new_buffer)(dev, byte_size);
            let buf_alb = (self.vt.new_buffer)(dev, byte_size);
            let buf_nrm = (self.vt.new_buffer)(dev, byte_size);
            let buf_out = (self.vt.new_buffer)(dev, byte_size);
            if buf_col.is_null() || buf_alb.is_null() || buf_nrm.is_null() || buf_out.is_null() {
                if !buf_col.is_null() { (self.vt.release_buffer)(buf_col); }
                if !buf_alb.is_null() { (self.vt.release_buffer)(buf_alb); }
                if !buf_nrm.is_null() { (self.vt.release_buffer)(buf_nrm); }
                if !buf_out.is_null() { (self.vt.release_buffer)(buf_out); }
                return Err("oidnNewBuffer allocation failed".to_string());
            }

            (self.vt.write_buffer)(buf_col, 0, byte_size, col_rgb.as_ptr().cast());
            (self.vt.write_buffer)(buf_alb, 0, byte_size, alb_rgb.as_ptr().cast());
            (self.vt.write_buffer)(buf_nrm, 0, byte_size, nrm_rgb.as_ptr().cast());

            let filter = (self.vt.new_filter)(dev, c"RT".as_ptr());
            if filter.is_null() {
                (self.vt.release_buffer)(buf_col);
                (self.vt.release_buffer)(buf_alb);
                (self.vt.release_buffer)(buf_nrm);
                (self.vt.release_buffer)(buf_out);
                return Err("oidnNewFilter(\"RT\") returned NULL".to_string());
            }

            let pixel_stride = 3 * std::mem::size_of::<f32>();
            let row_stride = w * pixel_stride;

            // Optional low-SPP aux prefilter (for < 24 SPP renders); at >= 24 SPP Bary's multi-sample
            // `sum_alb` + `sum_nrm` AOVs are already anti-aliased & noise-free for direct `cleanAux = true`!
            if prefilter_aux {
                let alb_filter = (self.vt.new_filter)(dev, c"RT".as_ptr());
                if !alb_filter.is_null() {
                    (self.vt.set_filter_image)(alb_filter, c"albedo".as_ptr(), buf_alb, OIDN_FORMAT_FLOAT3, w, h, 0, pixel_stride, row_stride);
                    (self.vt.set_filter_image)(alb_filter, c"output".as_ptr(), buf_alb, OIDN_FORMAT_FLOAT3, w, h, 0, pixel_stride, row_stride);
                    (self.vt.set_filter_int)(alb_filter, c"quality".as_ptr(), OIDN_QUALITY_BALANCED);
                    (self.vt.commit_filter)(alb_filter);
                    (self.vt.execute_filter)(alb_filter);
                    (self.vt.release_filter)(alb_filter);
                }
                let nrm_filter = (self.vt.new_filter)(dev, c"RT".as_ptr());
                if !nrm_filter.is_null() {
                    (self.vt.set_filter_image)(nrm_filter, c"normal".as_ptr(), buf_nrm, OIDN_FORMAT_FLOAT3, w, h, 0, pixel_stride, row_stride);
                    (self.vt.set_filter_image)(nrm_filter, c"output".as_ptr(), buf_nrm, OIDN_FORMAT_FLOAT3, w, h, 0, pixel_stride, row_stride);
                    (self.vt.set_filter_int)(nrm_filter, c"quality".as_ptr(), OIDN_QUALITY_BALANCED);
                    (self.vt.commit_filter)(nrm_filter);
                    (self.vt.execute_filter)(nrm_filter);
                    (self.vt.release_filter)(nrm_filter);
                }
            }

            (self.vt.set_filter_image)(filter, c"color".as_ptr(), buf_col, OIDN_FORMAT_FLOAT3, w, h, 0, pixel_stride, row_stride);
            (self.vt.set_filter_image)(filter, c"albedo".as_ptr(), buf_alb, OIDN_FORMAT_FLOAT3, w, h, 0, pixel_stride, row_stride);
            (self.vt.set_filter_image)(filter, c"normal".as_ptr(), buf_nrm, OIDN_FORMAT_FLOAT3, w, h, 0, pixel_stride, row_stride);
            (self.vt.set_filter_image)(filter, c"output".as_ptr(), buf_out, OIDN_FORMAT_FLOAT3, w, h, 0, pixel_stride, row_stride);
            (self.vt.set_filter_bool)(filter, c"hdr".as_ptr(), true);
            (self.vt.set_filter_bool)(filter, c"cleanAux".as_ptr(), true);
            (self.vt.set_filter_int)(filter, c"quality".as_ptr(), OIDN_QUALITY_HIGH);

            (self.vt.commit_filter)(filter);
            (self.vt.execute_filter)(filter);

            let mut msg_ptr: *const c_char = std::ptr::null();
            let err = (self.vt.get_device_error)(dev, &mut msg_ptr);
            let mut result = Ok(self.device_label);
            if err != OIDN_ERROR_NONE {
                let msg = if !msg_ptr.is_null() {
                    CStr::from_ptr(msg_ptr).to_string_lossy().into_owned()
                } else {
                    format!("OIDN error {err}")
                };
                result = Err(msg);
            } else {
                let mut out_rgb = vec![0.0f32; n * 3];
                (self.vt.read_buffer)(buf_out, 0, byte_size, out_rgb.as_mut_ptr().cast());
                for (px, rgb) in color_hdr.iter_mut().take(n).zip(out_rgb.chunks_exact(3)) {
                    *px = [rgb[0].max(0.0), rgb[1].max(0.0), rgb[2].max(0.0), 1.0];
                }
            }

            (self.vt.release_filter)(filter);
            (self.vt.release_buffer)(buf_col);
            (self.vt.release_buffer)(buf_alb);
            (self.vt.release_buffer)(buf_nrm);
            (self.vt.release_buffer)(buf_out);
            result
        }
    }
}
