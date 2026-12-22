//! The few Media Foundation functions the capture devices need, looked up the first time one is
//! asked for instead of linked with the program. Windows' "N" editions come without Media
//! Foundation until the Media Feature Pack is added, and a program linked with a library that
//! isn't there never starts: Windows shows an error of its own naming `MFPlat.DLL`, before any
//! of the program has run. This way the app starts without them, and only cameras and capture
//! cards say what is missing ([`missing`]).
//!
//! The functions keep the names, and nearly the shapes, of the `windows` crate's own, which must
//! not be called anywhere: one call to those links the library again
//! (`scripts/windows-package.sh` checks the finished program for it).

// The functions' names are Windows' own.
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Foundation::{E_POINTER, ERROR_MOD_NOT_FOUND, HMODULE};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, IMFMediaSource, IMFMediaType, IMFSourceReader,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{Error, HRESULT, Interface, PCSTR, PCWSTR, Result, s, w};

type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type CreateAttributes = unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT;
type CreateMediaType = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
type GetSystemTime = unsafe extern "system" fn() -> i64;
type EnumDeviceSources = unsafe extern "system" fn(*mut c_void, *mut *mut *mut c_void, *mut u32) -> HRESULT;
type CreateSourceReader = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
/// A function as Windows hands it over, before its real shape is given back to it.
type Found = unsafe extern "system" fn() -> isize;

struct Functions {
    startup: Startup,
    create_attributes: CreateAttributes,
    create_media_type: CreateMediaType,
    system_time: GetSystemTime,
    enum_device_sources: EnumDeviceSources,
    create_source_reader: CreateSourceReader,
}

/// The functions, looked up once; or the name of the first library that isn't there (or lacks
/// one of them).
fn functions() -> std::result::Result<&'static Functions, &'static str> {
    static LOADED: OnceLock<std::result::Result<Functions, &'static str>> = OnceLock::new();
    LOADED.get_or_init(load).as_ref().map_err(|missing| *missing)
}

/// The Media Foundation library this Windows lacks, if it lacks one.
pub(super) fn missing() -> Option<&'static str> {
    functions().err()
}

fn load() -> std::result::Result<Functions, &'static str> {
    let platform = library(w!("mfplat.dll")).ok_or("mfplat.dll")?;
    let sources = library(w!("mf.dll")).ok_or("mf.dll")?;
    let readers = library(w!("mfreadwrite.dll")).ok_or("mfreadwrite.dll")?;
    let of_platform = |name| function(platform, name).ok_or("mfplat.dll");
    let startup = of_platform(s!("MFStartup"))?;
    let create_attributes = of_platform(s!("MFCreateAttributes"))?;
    let create_media_type = of_platform(s!("MFCreateMediaType"))?;
    let system_time = of_platform(s!("MFGetSystemTime"))?;
    let enum_device_sources = function(sources, s!("MFEnumDeviceSources")).ok_or("mf.dll")?;
    let create_source_reader = function(readers, s!("MFCreateSourceReaderFromMediaSource")).ok_or("mfreadwrite.dll")?;
    // SAFETY: each is the function of that name in the library that documents it, given the shape
    // Windows' own headers give it (the same as the `windows` crate declares); all are pointers
    // to functions, of one size. The libraries are never let go, so they stay good.
    unsafe {
        Ok(Functions {
            startup: std::mem::transmute::<Found, Startup>(startup),
            create_attributes: std::mem::transmute::<Found, CreateAttributes>(create_attributes),
            create_media_type: std::mem::transmute::<Found, CreateMediaType>(create_media_type),
            system_time: std::mem::transmute::<Found, GetSystemTime>(system_time),
            enum_device_sources: std::mem::transmute::<Found, EnumDeviceSources>(enum_device_sources),
            create_source_reader: std::mem::transmute::<Found, CreateSourceReader>(create_source_reader),
        })
    }
}

/// One of Windows' own libraries, from its System32 folder only; `None` when it isn't there.
/// Never let go again.
fn library(name: PCWSTR) -> Option<HMODULE> {
    // SAFETY: `name` is a constant that ends in a NUL; no file handle is passed, as the call asks.
    unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.ok()
}

fn function(library: HMODULE, name: PCSTR) -> Option<Found> {
    // SAFETY: the library was loaded by `library` and is never let go; `name` is a constant that
    // ends in a NUL.
    unsafe { GetProcAddress(library, name) }
}

/// The functions, or the error a missing library gives.
fn loaded() -> Result<&'static Functions> {
    functions().map_err(|_| Error::from(ERROR_MOD_NOT_FOUND))
}

/// # Safety
/// As Media Foundation's own.
pub(super) unsafe fn MFStartup(version: u32, flags: u32) -> Result<()> {
    let functions = loaded()?;
    // SAFETY: plain numbers.
    unsafe { (functions.startup)(version, flags) }.ok()
}

/// # Safety
/// `attributes` must be good for writing one interface to.
pub(super) unsafe fn MFCreateAttributes(attributes: *mut Option<IMFAttributes>, count: u32) -> Result<()> {
    let functions = loaded()?;
    // SAFETY: an `Option` of an interface is one pointer, null for `None`, which is what the
    // function writes; the caller vouches for the place.
    unsafe { (functions.create_attributes)(attributes.cast::<*mut c_void>(), count) }.ok()
}

/// # Safety
/// Called with Media Foundation started.
pub(super) unsafe fn MFCreateMediaType() -> Result<IMFMediaType> {
    let functions = loaded()?;
    let mut made: *mut c_void = std::ptr::null_mut();
    // SAFETY: the out pointer is to a local, and an interface handed over is the caller's own.
    unsafe {
        (functions.create_media_type)(&mut made).ok()?;
        owned(made)
    }
}

/// Media Foundation's clock, in units of 100 ns; 0 where Media Foundation isn't there (nothing
/// is ever read then).
///
/// # Safety
/// As Media Foundation's own.
pub(super) unsafe fn MFGetSystemTime() -> i64 {
    // SAFETY: takes nothing and gives a number.
    functions().map_or(0, |functions| unsafe { (functions.system_time)() })
}

/// # Safety
/// `list` and `count` must be good for writing to; on success the array and each interface in it
/// are the caller's to let go.
pub(super) unsafe fn MFEnumDeviceSources(
    attributes: &IMFAttributes,
    list: *mut *mut Option<IMFActivate>,
    count: *mut u32,
) -> Result<()> {
    let functions = loaded()?;
    // SAFETY: `attributes` is a live interface; an array of `Option`s of an interface is an array
    // of pointers, as the function makes; the caller vouches for the places.
    unsafe { (functions.enum_device_sources)(attributes.as_raw(), list.cast::<*mut *mut c_void>(), count) }.ok()
}

/// # Safety
/// Called with Media Foundation started and COM set up on this thread.
pub(super) unsafe fn MFCreateSourceReaderFromMediaSource(
    source: &IMFMediaSource,
    attributes: &IMFAttributes,
) -> Result<IMFSourceReader> {
    let functions = loaded()?;
    let mut made: *mut c_void = std::ptr::null_mut();
    // SAFETY: both are live interfaces, the out pointer is to a local, and an interface handed
    // over is the caller's own.
    unsafe {
        (functions.create_source_reader)(source.as_raw(), attributes.as_raw(), &mut made).ok()?;
        owned(made)
    }
}

/// The interface a function handed over, or an error where it handed over none.
///
/// # Safety
/// `made` must be null or an interface of the kind `T`, which this takes over.
unsafe fn owned<T: Interface>(made: *mut c_void) -> Result<T> {
    if made.is_null() {
        return Err(Error::from(E_POINTER));
    }
    // SAFETY: not null, and the caller vouches for the rest.
    Ok(unsafe { T::from_raw(made) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A library this Windows doesn't have is only missing (as Media Foundation is on an "N"
    /// edition); one it has gives its functions, and no function it lacks.
    #[test]
    fn a_library_that_is_not_there_is_missing_and_nothing_else_happens() {
        assert!(library(w!("softpresenter-no-such-library.dll")).is_none());
        let kernel = library(w!("kernel32.dll")).expect("every Windows has it");
        assert!(function(kernel, s!("GetTickCount64")).is_some());
        assert!(function(kernel, s!("SoftPresenterNoSuchFunction")).is_none());
    }

    /// Where Media Foundation is there, all of its functions are found (their names are spelled
    /// as Windows spells them), and it starts and gives an interface.
    #[test]
    fn every_function_is_found_where_media_foundation_is_there() {
        if library(w!("mfplat.dll")).is_none() {
            assert_eq!(missing(), Some("mfplat.dll"));
            return;
        }
        assert_eq!(missing(), None);
        // SAFETY: Media Foundation is started before the media type is made.
        let made = unsafe {
            MFStartup(windows::Win32::Media::MediaFoundation::MF_VERSION, 0).expect("it starts");
            MFCreateMediaType()
        };
        assert!(made.is_ok());
    }
}
