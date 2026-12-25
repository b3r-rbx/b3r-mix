//! The volume Windows has for each app, the same one as in its volume mixer.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows::core::{implement, Interface, Ref, Result, PWSTR};
use windows::Win32::Foundation::S_OK;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};

/// Copies a text that Windows made and gives the memory back.
pub(super) unsafe fn take(text: PWSTR) -> String {
    let copy = text.to_string().unwrap_or_default();
    CoTaskMemFree(Some(text.0 as _));
    copy
}

/// One app's sound on one device, with a volume of its own.
#[derive(Clone)]
pub struct Session {
    pub pid: u32,
    /// The name of the device.
    pub device: String,
    /// The same every time this app plays on this device. Windows remembers the
    /// volume under it, even when the app is closed.
    pub app: String,
    /// Different every time.
    pub id: String,
    volume: ISimpleAudioVolume,
    meter: IAudioMeterInformation,
}

// SAFETY: every thread that uses sessions went through `prepare_audio_thread`, so they are
// all in the one apartment of Windows whose threads may use each other's objects.
unsafe impl Send for Session {}

impl Session {
    pub fn volume(&self) -> Option<f32> {
        unsafe { self.volume.GetMasterVolume().ok() }
    }

    /// Also works for a while after the app has closed.
    pub fn set_volume(&self, volume: f32) -> bool {
        unsafe { self.volume.SetMasterVolume(volume, std::ptr::null()).is_ok() }
    }

    /// Whether it was switched off in the volume mixer of Windows.
    pub fn is_muted(&self) -> bool {
        unsafe { self.volume.GetMute().is_ok_and(|muted| muted.as_bool()) }
    }

    /// Does what the button in the volume mixer does.
    pub fn mute(&self, on: bool) -> bool {
        unsafe { self.volume.SetMute(on, std::ptr::null()).is_ok() }
    }

    /// What the meter in Windows' volume mixer shows.
    pub fn peak(&self) -> f32 {
        unsafe { self.meter.GetPeakValue().unwrap_or(0.0) }
    }
}

#[implement(IAudioSessionNotification)]
struct NewSession(Arc<AtomicBool>);

impl IAudioSessionNotification_Impl for NewSession_Impl {
    fn OnSessionCreated(&self, _: Ref<'_, IAudioSessionControl>) -> Result<()> {
        self.0.store(true, Ordering::Relaxed);
        Ok(())
    }
}

struct Device {
    name: String,
    manager: IAudioSessionManager2,
    notification: IAudioSessionNotification,
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = unsafe { self.manager.UnregisterSessionNotification(&self.notification) };
    }
}

/// Keeps an eye on the apps that play sound, on every device.
pub struct Sessions {
    all: IMMDeviceEnumerator,
    devices: HashMap<String, Device>,
    news: Arc<AtomicBool>,
}

impl Sessions {
    /// `news` is set as soon as an app opens a new sound.
    pub fn new(news: Arc<AtomicBool>) -> std::result::Result<Self, String> {
        let all = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) };
        Ok(Self { all: all.map_err(|e| e.message())?, devices: HashMap::new(), news })
    }

    pub fn list(&mut self) -> Vec<Session> {
        let _ = unsafe { self.find_devices() };
        let mut found = Vec::new();
        for device in self.devices.values() {
            // A device that was just unplugged has nothing to say.
            let _ = unsafe { device.sessions(&mut found) };
        }
        found
    }

    unsafe fn find_devices(&mut self) -> Result<()> {
        let active = self.all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut here = Vec::new();
        for index in 0..active.GetCount()? {
            let device = active.Item(index)?;
            let id = take(device.GetId()?);
            if !self.devices.contains_key(&id) {
                if let Ok(device) = Device::open(&device, &self.news) {
                    self.devices.insert(id.clone(), device);
                }
            }
            here.push(id);
        }
        self.devices.retain(|id, _| here.contains(id));
        Ok(())
    }
}

impl Device {
    unsafe fn open(device: &IMMDevice, news: &Arc<AtomicBool>) -> Result<Self> {
        let name = wasapi::Device::from_immdevice(device.clone()).and_then(|d| d.get_friendlyname());
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let notification: IAudioSessionNotification = NewSession(news.clone()).into();
        manager.RegisterSessionNotification(&notification)?;
        Ok(Self { name: name.unwrap_or_default(), manager, notification })
    }

    unsafe fn sessions(&self, found: &mut Vec<Session>) -> Result<()> {
        let sessions = self.manager.GetSessionEnumerator()?;
        for index in 0..sessions.GetCount()? {
            let Ok(session) = sessions.GetSession(index).and_then(|s| s.cast::<IAudioSessionControl2>())
            else {
                continue;
            };
            if session.IsSystemSoundsSession() == S_OK || session.GetState()? == AudioSessionStateExpired {
                continue;
            }
            found.push(Session {
                pid: session.GetProcessId()?,
                device: self.name.clone(),
                app: take(session.GetSessionIdentifier()?),
                id: take(session.GetSessionInstanceIdentifier()?),
                volume: session.cast()?,
                meter: session.cast()?,
            });
        }
        Ok(())
    }
}
