//! Which GPU drivers the shell lets the Vulkan loader and libglvnd open.
//!
//! The Vulkan loader opens every driver it has a manifest for when wgpu
//! creates its instance, whether or not the driver has a device. On NixOS that
//! is 14 drivers; Mesa's lavapipe and radv each link the 184 MB libLLVM. The
//! shell draws on the GPU the kernel drives, so it asks the loader for that
//! GPU's drivers only, through `VK_LOADER_DRIVERS_SELECT`.
//!
//! NVIDIA's Vulkan driver presents to Wayland through EGL, and libglvnd's EGL
//! then opens every EGL vendor, Mesa's too, which loads libgallium and
//! libLLVM. When every GPU is NVIDIA's, `__EGL_VENDOR_LIBRARY_FILENAMES` names
//! NVIDIA's vendor file only.
//!
//! The lock face is left alone: mochi-lock names lavapipe in `VK_DRIVER_FILES`.
//! So is a machine where a GPU's driver isn't in [`ICDS`], like a VM's virtual
//! GPU: there the loader opens everything, lavapipe included, as before. When
//! the chosen drivers can't draw after all, the renderer falls back to GL
//! (`vendor/gpui_renderer_wgpu`, `create_context`).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The loader's variables that already say which Vulkan drivers to open.
/// When one is set, its choice stands.
const VULKAN_CHOICES: [&str; 4] = [
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "VK_LOADER_DRIVERS_SELECT",
    "VK_LOADER_DRIVERS_DISABLE",
];

/// libglvnd's variables that already say which EGL vendors to open.
const EGL_CHOICES: [&str; 2] = [
    "__EGL_VENDOR_LIBRARY_FILENAMES",
    "__EGL_VENDOR_LIBRARY_DIRS",
];

/// Where libglvnd looks for EGL vendor files: NixOS's driver directory, then
/// the usual places on other distributions.
const EGL_VENDOR_DIRS: [&str; 3] = [
    "/run/opengl-driver/share/glvnd/egl_vendor.d",
    "/etc/glvnd/egl_vendor.d",
    "/usr/share/glvnd/egl_vendor.d",
];

/// Kernel DRM drivers of GPUs with a hardware Vulkan driver, and the file
/// names of that driver's manifests, as the loader's globs.
const ICDS: [(&str, &[&str]); 11] = [
    ("nvidia", &["nvidia_icd*"]),
    ("amdgpu", &["radeon_icd*", "amd_icd*"]),
    ("i915", &["intel_icd*", "intel_hasvk_icd*"]),
    ("xe", &["intel_icd*"]),
    ("nouveau", &["nouveau_icd*"]),
    ("msm", &["freedreno_icd*"]),
    ("v3d", &["broadcom_icd*"]),
    ("panfrost", &["panfrost_icd*"]),
    ("panthor", &["panfrost_icd*"]),
    ("asahi", &["asahi_icd*"]),
    ("powervr", &["powervr_mesa_icd*"]),
];

/// Kernel drivers that only scan out, with no GPU behind them. They neither
/// need a Vulkan driver nor stop the others from being chosen.
const DISPLAY_ONLY: [&str; 6] = [
    "simpledrm",
    "simple-framebuffer",
    "vc4",
    "evdi",
    "udl",
    "gud",
];

/// Sets `VK_LOADER_DRIVERS_SELECT`, and `__EGL_VENDOR_LIBRARY_FILENAMES` on
/// NVIDIA, for the shell, unless this is the lock face or the environment
/// already chooses. Returns what it set, as lines for the log.
///
/// # Safety
///
/// Changes the environment: call it before any other thread exists.
pub(crate) unsafe fn limit(lock_face: bool) -> Vec<String> {
    let mut set = Vec::new();
    if lock_face
        || VULKAN_CHOICES
            .iter()
            .any(|name| std::env::var_os(name).is_some())
    {
        return set;
    }
    let gpus = kernel_drivers(Path::new("/sys/class/drm"));
    let Some(select) = select(&gpus) else {
        return set;
    };
    // SAFETY: the caller guarantees no other thread exists yet.
    unsafe { std::env::set_var("VK_LOADER_DRIVERS_SELECT", &select) };
    set.push(format!(
        "Vulkan drivers for this GPU only: VK_LOADER_DRIVERS_SELECT={select}"
    ));

    let only_nvidia = gpus
        .iter()
        .filter(|gpu| !DISPLAY_ONLY.contains(&gpu.as_str()))
        .all(|gpu| gpu == "nvidia");
    if only_nvidia
        && !EGL_CHOICES
            .iter()
            .any(|name| std::env::var_os(name).is_some())
    {
        let dirs: Vec<PathBuf> = EGL_VENDOR_DIRS.iter().map(PathBuf::from).collect();
        if let Some(vendor) = egl_vendor(&dirs, "nvidia") {
            // SAFETY: as above.
            unsafe { std::env::set_var("__EGL_VENDOR_LIBRARY_FILENAMES", &vendor) };
            set.push(format!(
                "EGL from NVIDIA only: __EGL_VENDOR_LIBRARY_FILENAMES={}",
                vendor.display()
            ));
        }
    }
    set
}

/// The value for `VK_LOADER_DRIVERS_SELECT` given the GPUs' kernel drivers:
/// their Vulkan drivers' manifests. `None` when there is no GPU with a known
/// driver, or a GPU with an unknown one, which then may need any driver,
/// lavapipe included.
fn select<S: AsRef<str>>(kernel_drivers: &[S]) -> Option<String> {
    let mut globs: Vec<&str> = Vec::new();
    for driver in kernel_drivers {
        let driver = driver.as_ref();
        if DISPLAY_ONLY.contains(&driver) {
            continue;
        }
        let (_, icds) = ICDS.iter().find(|(name, _)| *name == driver)?;
        for icd in *icds {
            if !globs.contains(icd) {
                globs.push(icd);
            }
        }
    }
    (!globs.is_empty()).then(|| globs.join(","))
}

/// The first EGL vendor file in `dirs` whose name contains `vendor`, the way
/// libglvnd searches them (first directory first, then by name).
fn egl_vendor(dirs: &[PathBuf], vendor: &str) -> Option<PathBuf> {
    dirs.iter().find_map(|dir| {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension() == Some(OsStr::new("json"))
                    && path
                        .file_name()
                        .is_some_and(|name| name.to_string_lossy().contains(vendor))
                    && path.is_file()
            })
            .collect();
        files.sort();
        files.into_iter().next()
    })
}

/// The kernel drivers of the DRM devices under `drm` (`/sys/class/drm`):
/// `card0`, `renderD128`, not the connectors like `card0-DP-1`.
fn kernel_drivers(drm: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(drm) else {
        return Vec::new();
    };
    let mut drivers: Vec<String> = entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            (name.starts_with("card") || name.starts_with("renderD")) && !name.contains('-')
        })
        .filter_map(|entry| {
            let driver = std::fs::read_link(entry.path().join("device/driver")).ok()?;
            driver
                .file_name()
                .and_then(OsStr::to_str)
                .map(str::to_owned)
        })
        .collect();
    drivers.sort();
    drivers.dedup();
    drivers
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mochi-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn one_nvidia_card_opens_only_nvidia() {
        assert_eq!(select(&["nvidia"]).as_deref(), Some("nvidia_icd*"));
    }

    #[test]
    fn a_hybrid_laptop_opens_both_gpus_drivers() {
        assert_eq!(
            select(&["i915", "nvidia"]).as_deref(),
            Some("intel_icd*,intel_hasvk_icd*,nvidia_icd*")
        );
        assert_eq!(
            select(&["amdgpu", "simpledrm"]).as_deref(),
            Some("radeon_icd*,amd_icd*")
        );
    }

    #[test]
    fn an_unknown_or_virtual_gpu_leaves_every_driver_open() {
        // A VM: lavapipe may be the only driver that draws.
        assert_eq!(select(&["virtio_gpu"]), None);
        assert_eq!(select(&["nvidia", "vmwgfx"]), None);
        // No GPU at all, or only a boot framebuffer.
        assert_eq!(select::<&str>(&[]), None);
        assert_eq!(select(&["simpledrm"]), None);
    }

    #[test]
    fn reads_drivers_of_devices_not_connectors() {
        let dir = scratch("drm");
        for (entry, driver) in [
            ("card1", "nvidia"),
            ("renderD128", "nvidia"),
            ("card1-DP-1", "connector"),
            ("card0", "i915"),
        ] {
            let device = dir.join(entry).join("device");
            std::fs::create_dir_all(&device).unwrap();
            let target = format!("../../../bus/pci/drivers/{driver}");
            std::os::unix::fs::symlink(target, device.join("driver")).unwrap();
        }
        std::fs::create_dir_all(dir.join("version")).unwrap();
        assert_eq!(kernel_drivers(&dir), ["i915", "nvidia"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_the_vendor_file_in_the_first_directory_that_has_one() {
        let dir = scratch("egl");
        let (first, second) = (dir.join("a"), dir.join("b"));
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        std::fs::write(first.join("50_mesa.json"), "{}").unwrap();
        std::fs::write(second.join("10_nvidia.json"), "{}").unwrap();
        std::fs::write(second.join("20_nvidia.json"), "{}").unwrap();
        let dirs = [dir.join("missing"), first.clone(), second.clone()];
        assert_eq!(
            egl_vendor(&dirs, "nvidia"),
            Some(second.join("10_nvidia.json"))
        );
        assert_eq!(egl_vendor(&dirs, "mesa"), Some(first.join("50_mesa.json")));
        assert_eq!(egl_vendor(&dirs, "amd"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
