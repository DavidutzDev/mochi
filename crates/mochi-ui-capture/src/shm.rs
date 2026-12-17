//! The shared memory buffer the compositor copies into: an anonymous memfd,
//! mapped once and kept while the layout stays the same, so a stream reuses
//! one buffer for every frame.

use std::fs::File;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};

use memmap2::MmapMut;
use wayland_client::QueueHandle;
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_shm::WlShm;
use wayland_client::protocol::wl_shm_pool::WlShmPool;

use crate::convert::Layout;
use crate::session::State;

#[derive(Debug)]
pub(crate) struct ShmBuffer {
    pub layout: Layout,
    pub buffer: WlBuffer,
    pool: WlShmPool,
    map: MmapMut,
    _file: File,
}

impl ShmBuffer {
    pub fn new(shm: &WlShm, layout: Layout, handle: &QueueHandle<State>) -> Result<Self, String> {
        let size = layout.bytes();
        let pool_size =
            i32::try_from(size).map_err(|_| format!("a {size} byte buffer is too big"))?;
        let file = memfd()?;
        file.set_len(size as u64)
            .map_err(|error| format!("cannot size the buffer: {error}"))?;
        // SAFETY: the memfd is ours alone: nobody else has the descriptor
        // until the compositor gets it through the pool, and the compositor
        // only writes into it between `copy` and `ready`, while this side
        // doesn't read it.
        let map = unsafe { MmapMut::map_mut(&file) }
            .map_err(|error| format!("cannot map the buffer: {error}"))?;
        let pool = shm.create_pool(file.as_fd(), pool_size, handle, ());
        let buffer = pool.create_buffer(
            0,
            layout.width as i32,
            layout.height as i32,
            layout.stride as i32,
            layout.format,
            handle,
            (),
        );
        Ok(Self {
            layout,
            buffer,
            pool,
            map,
            _file: file,
        })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.map
    }
}

impl Drop for ShmBuffer {
    fn drop(&mut self) {
        self.buffer.destroy();
        self.pool.destroy();
    }
}

fn memfd() -> Result<File, String> {
    // SAFETY: the name is a valid C string and the flags are plain bits.
    let fd = unsafe { libc::memfd_create(c"mochi-capture".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(format!(
            "cannot make a shared memory file: {}",
            std::io::Error::last_os_error()
        ));
    }
    // SAFETY: memfd_create just returned this descriptor and nothing else
    // owns it.
    Ok(File::from(unsafe { OwnedFd::from_raw_fd(fd) }))
}
