//! Kernel writes must open only blocks that actually receive bytes.

use super::*;
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_WRITE, MEMORY_BASIC_INFORMATION, MEMORY_MAPPED_VIEW_ADDRESS,
    MapViewOfFile, PAGE_READONLY, PAGE_READWRITE, UnmapViewOfFile, VirtualQuery,
};

struct View(MEMORY_MAPPED_VIEW_ADDRESS);

impl View {
    fn new() -> Self {
        // SAFETY: an anonymous section of two blocks, with no supplied name or security attributes.
        let section = unsafe {
            CreateFileMappingW(INVALID_HANDLE_VALUE, std::ptr::null(), PAGE_READWRITE, 0,
                (2 * BLOCK) as u32, std::ptr::null())
        };
        assert!(!section.is_null(), "creating the test section");
        // SAFETY: the live section has the requested two blocks. The view retains it after CloseHandle.
        let view = unsafe { MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, 2 * BLOCK) };
        // SAFETY: the section handle is ours and is no longer needed.
        unsafe { CloseHandle(section) };
        assert!(!view.Value.is_null(), "mapping the test section");
        let view = Self(view);
        assert_eq!(view.at() % BLOCK, 0);
        guard_view(view.at(), view.at() + 2 * BLOCK);
        assert_eq!(view.protection(0), PAGE_READONLY);
        assert_eq!(view.protection(1), PAGE_READONLY);
        view
    }

    fn at(&self) -> usize {
        self.0.Value as usize
    }

    fn protection(&self, block: usize) -> u32 {
        assert!(block < 2);
        // SAFETY: plain output data, filled by VirtualQuery below.
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: the address belongs to our live view and info is an output buffer of the right size.
        assert_ne!(unsafe {
            VirtualQuery((self.at() + block * BLOCK) as *const _, &mut info, size_of_val(&info))
        }, 0);
        info.Protect
    }
}

impl Drop for View {
    fn drop(&mut self) {
        title_memory_remapped(self.at(), 2 * BLOCK);
        // SAFETY: our view is no longer used and its guard bookkeeping has been removed.
        unsafe { UnmapViewOfFile(self.0) };
    }
}

#[test]
fn empty_kernel_writes_preserve_aligned_and_unaligned_guards() {
    for offset in [0, 17] {
        let view = View::new();
        let write = writing(view.at() + offset, 0);
        assert_eq!(view.protection(0), PAGE_READONLY, "zero bytes opened block zero");
        drop(write);
        assert_eq!(view.protection(1), PAGE_READONLY);
        let g = guards();
        for block in view.at() / BLOCK..view.at() / BLOCK + 2 {
            assert!(g.protected.contains(&block));
            assert!(g.clean.contains(&block));
        }
    }
}

#[test]
fn a_nonempty_kernel_write_opens_its_block_and_leaves_the_next_guarded() {
    let view = View::new();
    let at = view.at() + 17;
    kernel_write_begins(at, 1);
    assert_eq!(view.protection(0), PAGE_READWRITE);
    assert_eq!(view.protection(1), PAGE_READONLY);
    // SAFETY: the runtime opened this byte of our view for the write above.
    unsafe { (at as *mut u8).write(42) };
    kernel_wrote(at, 1);
    assert_eq!(guard_view(view.at(), view.at() + 2 * BLOCK), [view.at() / PAGE]);
    assert_eq!(view.protection(0), PAGE_READONLY);
}

#[test]
fn a_kernel_write_ending_at_a_block_boundary_does_not_open_the_next_block() {
    let view = View::new();
    kernel_write_begins(view.at() + BLOCK - 1, 1);
    kernel_wrote(view.at() + BLOCK - 1, 1);
    assert_eq!(view.protection(0), PAGE_READWRITE);
    assert_eq!(view.protection(1), PAGE_READONLY);
    let g = guards();
    assert!(!g.protected.contains(&(view.at() / BLOCK)));
    assert!(g.protected.contains(&(view.at() / BLOCK + 1)));
    assert!(g.clean.contains(&(view.at() / BLOCK + 1)));
}
