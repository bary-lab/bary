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
type FnGetBufferData = unsafe extern "C" fn(OidnBuffer) -> *mut c_void;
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
    get_buffer_data: Option<FnGetBufferData>,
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

/// Resolution-keyed cached OIDN 2.x buffers and pre-committed neural filter pipelines.
/// Reused across consecutive frames to eliminate repeated Metal/MPSGraph compilation and
/// 44 MiB buffer reallocation overhead!
struct CachedOidnSession {
    width: usize,
    height: usize,
    buf_col: OidnBuffer,
    buf_alb: OidnBuffer,
    buf_nrm: OidnBuffer,
    buf_out: OidnBuffer,
    beauty_filter: OidnFilter,
    beauty_clean_aux: bool,
    alb_filter: Option<OidnFilter>,
    nrm_filter: Option<OidnFilter>,
    // Fallback host staging vectors (only populated if oidnGetBufferData returns NULL on discrete GPUs)
    col_rgb: Vec<f32>,
    alb_rgb: Vec<f32>,
    nrm_rgb: Vec<f32>,
    out_rgb: Vec<f32>,
}

struct OidnState {
    device: OidnDevice,
    session: Option<CachedOidnSession>,
}

/// Process-wide cached Intel OIDN 2.x neural denoiser handle (safe across threads via internal Mutex).
pub struct OidnDenoiser {
    vt: OidnVtable,
    state: Mutex<OidnState>,
    device_label: &'static str,
    lib_path: String,
}

// SAFETY: `OidnDevice` and cached buffers/filters are exclusively accessed while holding `self.state` Mutex.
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

    pub fn is_gpu(&self) -> bool {
        self.device_label != "oidn_cpu"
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
            // Collect system candidates and prefer any installation bundling the Apple Metal
            // GPU device plugin (`libOpenImageDenoise_device_metal*.dylib`, ~7.7x faster than CPU!).
            let sys_candidates = [
                PathBuf::from("/opt/homebrew/opt/open-image-denoise/lib/libOpenImageDenoise.dylib"),
                PathBuf::from("/opt/homebrew/lib/libOpenImageDenoise.dylib"),
                PathBuf::from("/usr/local/lib/libOpenImageDenoise.dylib"),
                PathBuf::from(
                    "/Applications/Blender.app/Contents/Resources/lib/libOpenImageDenoise.dylib",
                ),
            ];
            let has_metal_plugin = |lib_path: &Path| -> bool {
                let Some(dir) = lib_path.parent() else {
                    return false;
                };
                if dir.join("libOpenImageDenoise_device_metal.dylib").exists() {
                    return true;
                }
                std::fs::read_dir(dir).ok().is_some_and(|entries| {
                    entries.flatten().any(|e| {
                        e.file_name()
                            .to_string_lossy()
                            .starts_with("libOpenImageDenoise_device_metal.")
                    })
                })
            };
            for c in &sys_candidates {
                if c.exists() && has_metal_plugin(c) {
                    candidates.push(c.clone());
                }
            }
            for c in &sys_candidates {
                if c.exists() && !has_metal_plugin(c) {
                    candidates.push(c.clone());
                }
            }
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
                get_buffer_data: load_sym(handle, "oidnGetBufferData").ok(),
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
            state: Mutex::new(OidnState {
                device,
                session: None,
            }),
            device_label,
            lib_path: loaded_path,
        })
    }

    unsafe fn release_session(&self, s: CachedOidnSession) {
        unsafe {
            if let Some(f) = s.alb_filter {
                (self.vt.release_filter)(f);
            }
            if let Some(f) = s.nrm_filter {
                (self.vt.release_filter)(f);
            }
            (self.vt.release_filter)(s.beauty_filter);
            (self.vt.release_buffer)(s.buf_col);
            (self.vt.release_buffer)(s.buf_alb);
            (self.vt.release_buffer)(s.buf_nrm);
            (self.vt.release_buffer)(s.buf_out);
        }
    }

    unsafe fn create_session(
        &self,
        dev: OidnDevice,
        w: usize,
        h: usize,
        clean_aux: bool,
    ) -> Result<CachedOidnSession, String> {
        let byte_size = w * h * 3 * std::mem::size_of::<f32>();
        let pixel_stride = 3 * std::mem::size_of::<f32>();
        let row_stride = w * pixel_stride;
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

            let beauty_filter = (self.vt.new_filter)(dev, c"RT".as_ptr());
            if beauty_filter.is_null() {
                (self.vt.release_buffer)(buf_col);
                (self.vt.release_buffer)(buf_alb);
                (self.vt.release_buffer)(buf_nrm);
                (self.vt.release_buffer)(buf_out);
                return Err("oidnNewFilter(\"RT\") returned NULL".to_string());
            }

            (self.vt.set_filter_image)(beauty_filter, c"color".as_ptr(), buf_col, OIDN_FORMAT_FLOAT3, w, h, 0, pixel_stride, row_stride);
            (self.vt.set_filter_image)(beauty_filter, c"albedo".as_ptr(), buf_alb, OIDN_FORMAT_FLOAT3, w, h, 0, pixel_stride, row_stride);
            (self.vt.set_filter_image)(beauty_filter, c"normal".as_ptr(), buf_nrm, OIDN_FORMAT_FLOAT3, w, h, 0, pixel_stride, row_stride);
            (self.vt.set_filter_image)(beauty_filter, c"output".as_ptr(), buf_out, OIDN_FORMAT_FLOAT3, w, h, 0, pixel_stride, row_stride);
            (self.vt.set_filter_bool)(beauty_filter, c"hdr".as_ptr(), true);
            // Intel OIDN 2.x contract: `cleanAux` MUST only be true when `albedo`/`normal`
            // are noise-free or prefiltered by OIDN's aux prefilter passes; setting `cleanAux=true`
            // on un-prefiltered Monte Carlo aux injects glass/DoF/AA normal noise into beauty!
            (self.vt.set_filter_bool)(beauty_filter, c"cleanAux".as_ptr(), clean_aux);
            (self.vt.set_filter_int)(beauty_filter, c"quality".as_ptr(), OIDN_QUALITY_HIGH);
            (self.vt.commit_filter)(beauty_filter);

            Ok(CachedOidnSession {
                width: w,
                height: h,
                buf_col,
                buf_alb,
                buf_nrm,
                buf_out,
                beauty_filter,
                beauty_clean_aux: clean_aux,
                alb_filter: None,
                nrm_filter: None,
                col_rgb: Vec::new(),
                alb_rgb: Vec::new(),
                nrm_rgb: Vec::new(),
                out_rgb: Vec::new(),
            })
        }
    }

    #[inline]
    fn pack_sanitized_aovs(
        n: usize,
        color_hdr: &[[f32; 4]],
        albedo: &[[f32; 4]],
        normal: &[[f32; 4]],
        col_dst: &mut [f32],
        alb_dst: &mut [f32],
        nrm_dst: &mut [f32],
    ) {
        for i in 0..n {
            let c = color_hdr[i];
            let a = albedo[i];
            let nv = normal[i];
            let base = i * 3;
            col_dst[base] = if c[0].is_finite() { c[0].max(0.0) } else { 0.0 };
            col_dst[base + 1] = if c[1].is_finite() { c[1].max(0.0) } else { 0.0 };
            col_dst[base + 2] = if c[2].is_finite() { c[2].max(0.0) } else { 0.0 };

            alb_dst[base] = if a[0].is_finite() { a[0].clamp(0.0, 1.0) } else { 0.5 };
            alb_dst[base + 1] = if a[1].is_finite() { a[1].clamp(0.0, 1.0) } else { 0.5 };
            alb_dst[base + 2] = if a[2].is_finite() { a[2].clamp(0.0, 1.0) } else { 0.5 };

            let nx = if nv[0].is_finite() { nv[0] } else { 0.0 };
            let ny = if nv[1].is_finite() { nv[1] } else { 1.0 };
            let nz = if nv[2].is_finite() { nv[2] } else { 0.0 };
            let len = (nx * nx + ny * ny + nz * nz).sqrt();
            if len > 1e-5 {
                let inv = 1.0 / len;
                nrm_dst[base] = nx * inv;
                nrm_dst[base + 1] = ny * inv;
                nrm_dst[base + 2] = nz * inv;
            } else {
                nrm_dst[base] = 0.0;
                nrm_dst[base + 1] = 1.0;
                nrm_dst[base + 2] = 0.0;
            }
        }
    }

    /// Zero-copy slice-based OIDN 2.x neural denoising using cached buffers and pre-committed filters.
    /// Writes denoised `[r, g, b, 1.0]` pixels into `out_hdr` (reusing its allocation across frames).
    #[allow(clippy::too_many_arguments)]
    pub fn denoise_hdr_slices(
        &self,
        width: u32,
        height: u32,
        color_hdr: &[[f32; 4]],
        albedo: &[[f32; 4]],
        normal: &[[f32; 4]],
        out_hdr: &mut Vec<[f32; 4]>,
        prefilter_aux: bool,
    ) -> Result<&'static str, String> {
        let w = width as usize;
        let h = height as usize;
        let n = w.saturating_mul(h);
        if n == 0 || color_hdr.len() < n || albedo.len() < n || normal.len() < n {
            return Err("OIDN input buffer dimensions mismatch".to_string());
        }

        let floats_n = n * 3;
        let byte_size = floats_n * std::mem::size_of::<f32>();
        let mut guard = self.state.lock().map_err(|e| e.to_string())?;
        let dev = guard.device;

        // SAFETY: All OIDN handles live under `guard` and are released cleanly on resize.
        unsafe {
            let need_new = match &guard.session {
                Some(s) => s.width != w || s.height != h,
                None => true,
            };
            if need_new {
                if let Some(old) = guard.session.take() {
                    self.release_session(old);
                }
                guard.session = Some(self.create_session(dev, w, h, prefilter_aux)?);
            }
            let session = guard.session.as_mut().unwrap();
            if session.beauty_clean_aux != prefilter_aux {
                (self.vt.set_filter_bool)(
                    session.beauty_filter,
                    c"cleanAux".as_ptr(),
                    prefilter_aux,
                );
                (self.vt.commit_filter)(session.beauty_filter);
                session.beauty_clean_aux = prefilter_aux;
            }

            // Direct unified-memory fast path (Apple Silicon Metal / CPU): zero intermediate copies!
            let direct_ptrs = self.vt.get_buffer_data.and_then(|get_data| {
                let p_col = get_data(session.buf_col) as *mut f32;
                let p_alb = get_data(session.buf_alb) as *mut f32;
                let p_nrm = get_data(session.buf_nrm) as *mut f32;
                let p_out = get_data(session.buf_out) as *const f32;
                if !p_col.is_null() && !p_alb.is_null() && !p_nrm.is_null() && !p_out.is_null() {
                    Some((p_col, p_alb, p_nrm, p_out))
                } else {
                    None
                }
            });

            if let Some((p_col, p_alb, p_nrm, _)) = direct_ptrs {
                let col_s = std::slice::from_raw_parts_mut(p_col, floats_n);
                let alb_s = std::slice::from_raw_parts_mut(p_alb, floats_n);
                let nrm_s = std::slice::from_raw_parts_mut(p_nrm, floats_n);
                Self::pack_sanitized_aovs(n, color_hdr, albedo, normal, col_s, alb_s, nrm_s);
            } else {
                session.col_rgb.resize(floats_n, 0.0);
                session.alb_rgb.resize(floats_n, 0.0);
                session.nrm_rgb.resize(floats_n, 0.0);
                Self::pack_sanitized_aovs(
                    n,
                    color_hdr,
                    albedo,
                    normal,
                    &mut session.col_rgb,
                    &mut session.alb_rgb,
                    &mut session.nrm_rgb,
                );
                (self.vt.write_buffer)(session.buf_col, 0, byte_size, session.col_rgb.as_ptr().cast());
                (self.vt.write_buffer)(session.buf_alb, 0, byte_size, session.alb_rgb.as_ptr().cast());
                (self.vt.write_buffer)(session.buf_nrm, 0, byte_size, session.nrm_rgb.as_ptr().cast());
            }

            // Optional low-SPP aux prefilter (for < 24 SPP renders): lazily created & committed ONCE!
            if prefilter_aux {
                let pixel_stride = 3 * std::mem::size_of::<f32>();
                let row_stride = w * pixel_stride;
                if session.alb_filter.is_none() {
                    let f = (self.vt.new_filter)(dev, c"RT".as_ptr());
                    if !f.is_null() {
                        (self.vt.set_filter_image)(f, c"albedo".as_ptr(), session.buf_alb, OIDN_FORMAT_FLOAT3, w, h, 0, pixel_stride, row_stride);
                        (self.vt.set_filter_image)(f, c"output".as_ptr(), session.buf_alb, OIDN_FORMAT_FLOAT3, w, h, 0, pixel_stride, row_stride);
                        (self.vt.set_filter_int)(f, c"quality".as_ptr(), OIDN_QUALITY_BALANCED);
                        (self.vt.commit_filter)(f);
                        session.alb_filter = Some(f);
                    }
                }
                if let Some(f) = session.alb_filter {
                    (self.vt.execute_filter)(f);
                }
                if session.nrm_filter.is_none() {
                    let f = (self.vt.new_filter)(dev, c"RT".as_ptr());
                    if !f.is_null() {
                        (self.vt.set_filter_image)(f, c"normal".as_ptr(), session.buf_nrm, OIDN_FORMAT_FLOAT3, w, h, 0, pixel_stride, row_stride);
                        (self.vt.set_filter_image)(f, c"output".as_ptr(), session.buf_nrm, OIDN_FORMAT_FLOAT3, w, h, 0, pixel_stride, row_stride);
                        (self.vt.set_filter_int)(f, c"quality".as_ptr(), OIDN_QUALITY_BALANCED);
                        (self.vt.commit_filter)(f);
                        session.nrm_filter = Some(f);
                    }
                }
                if let Some(f) = session.nrm_filter {
                    (self.vt.execute_filter)(f);
                }
            }

            (self.vt.execute_filter)(session.beauty_filter);

            let mut msg_ptr: *const c_char = std::ptr::null();
            let err = (self.vt.get_device_error)(dev, &mut msg_ptr);
            if err != OIDN_ERROR_NONE {
                let msg = if !msg_ptr.is_null() {
                    CStr::from_ptr(msg_ptr).to_string_lossy().into_owned()
                } else {
                    format!("OIDN error {err}")
                };
                return Err(msg);
            }

            out_hdr.resize(n, [0.0; 4]);
            if let Some((_, _, _, p_out)) = direct_ptrs {
                let out_s = std::slice::from_raw_parts(p_out, floats_n);
                for (px, rgb) in out_hdr.iter_mut().take(n).zip(out_s.chunks_exact(3)) {
                    *px = [rgb[0].max(0.0), rgb[1].max(0.0), rgb[2].max(0.0), 1.0];
                }
            } else {
                session.out_rgb.resize(floats_n, 0.0);
                (self.vt.read_buffer)(session.buf_out, 0, byte_size, session.out_rgb.as_mut_ptr().cast());
                for (px, rgb) in out_hdr.iter_mut().take(n).zip(session.out_rgb.chunks_exact(3)) {
                    *px = [rgb[0].max(0.0), rgb[1].max(0.0), rgb[2].max(0.0), 1.0];
                }
            }
            Ok(self.device_label)
        }
    }

    /// Denoise linear HDR Beauty `[r, g, b, _]` in-place using auxiliary Albedo `[r, g, b, _]`
    /// and World Normal `[nx, ny, nz, _]` AOVs with Intel OIDN 2.x `RT` High-Quality neural filter.
    pub fn denoise_hdr_rgba4(
        &self,
        width: u32,
        height: u32,
        color_hdr: &mut [[f32; 4]],
        albedo: &[[f32; 4]],
        normal: &[[f32; 4]],
        prefilter_aux: bool,
    ) -> Result<&'static str, String> {
        let mut out_hdr = Vec::with_capacity(color_hdr.len());
        let label = self.denoise_hdr_slices(
            width,
            height,
            color_hdr,
            albedo,
            normal,
            &mut out_hdr,
            prefilter_aux,
        )?;
        let n = (width as usize).saturating_mul(height as usize).min(color_hdr.len());
        color_hdr[..n].copy_from_slice(&out_hdr[..n]);
        Ok(label)
    }
}
