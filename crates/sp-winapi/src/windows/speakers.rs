//! How the output Windows sends sound to stands: whether there is one, and whether it is muted or
//! turned all the way down. Only read, by the Core Audio interfaces: nothing is opened to play,
//! and nothing is changed.

use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::HRESULT;

/// `HRESULT_FROM_WIN32(ERROR_NOT_FOUND)`: no output of the kind asked for.
const NOT_FOUND: HRESULT = HRESULT(0x8007_0490_u32 as i32);

/// Whether the output is muted, and its level from 0 to 1; `None` with no output. Off the
/// window's thread.
pub fn speakers() -> Result<Option<(bool, f32)>, String> {
    let _com = super::recycle::Com::here()?;
    let said = |error: windows::core::Error| error.message();
    // SAFETY: COM is set up on this thread (`_com`, alive to the end of this function, after
    // every interface below is let go of), and the class and interface ids are the system's own.
    let devices: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(said)?;
    // SAFETY: a call on the live interface above, with the enumerations it takes.
    let device = match unsafe { devices.GetDefaultAudioEndpoint(eRender, eConsole) } {
        Ok(device) => device,
        Err(error) if error.code() == NOT_FOUND => return Ok(None),
        Err(error) => return Err(said(error)),
    };
    // SAFETY: a call on the live device, asking for the interface named by the type.
    let volume: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(said)?;
    // SAFETY: two reads of the live interface, which take nothing.
    let (muted, level) = unsafe { (volume.GetMute(), volume.GetMasterVolumeLevelScalar()) };
    Ok(Some((muted.map_err(said)?.as_bool(), level.map_err(said)?)))
}
