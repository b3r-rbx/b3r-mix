//! b3r Mix's own virtual cables.
//!
//! Windows only accepts sound drivers that Microsoft has signed. Steam brings one, a
//! "Steam Streaming Microphone": whatever plays into it comes out as a mic. Windows
//! can run several copies of a driver, so b3r Mix makes its own copies under its own
//! name.
//!
//! Installing the driver also adds a device for Steam itself. It does nothing until
//! Steam streams a game, but Windows can make it the default mic, so it goes away again
//! unless Steam had put it there already.
//!
//! The driver passes bytes on without looking at them, so both ends of a cable need
//! the same format, and it starts out 30 dB too loud.

use super::volumes::take;
use crate::cables::{is_poor_default, Cable, CableError, Ends};
use crate::model::DeviceRef;
use std::mem::ManuallyDrop;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::core::{interface, w, IUnknown, IUnknown_Vtbl, Result, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_DeviceDesc;
use windows::Win32::Devices::Properties::DEVPKEY_Device_FirstInstallDate;
use windows::Win32::Foundation::{CloseHandle, E_UNEXPECTED, PROPERTYKEY};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0_0};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READWRITE};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows_sys::Win32::Foundation::{ERROR_CANCELLED, ERROR_NO_MORE_ITEMS};

const DRIVER_FILE: &str = r"Steam\drivers\Windows10\x64\SteamStreamingMicrophone.inf";
const HARDWARE_ID: &str = r"ROOT\SteamStreamingMicrophone";
/// The kind of device in Device Manager: "Sound, video and game controllers".
const MEDIA: GUID = GUID::from_u128(0x4d36e96c_e325_11ce_bfc1_08002be10318);
/// How Device Manager shows them.
const MAKER: &str = "b3r Mix";
const APPEAR: Duration = Duration::from_secs(20);
/// The device that the driver adds for Steam.
const FOR_STEAM: &str = "STEAMSTREAMINGMICROPHONE";
const FOR_STEAM_APPEARS: Duration = Duration::from_secs(5);
/// Windows can change the default devices for a while after new ones appear.
const CALM: Duration = Duration::from_secs(2);
const CALM_AT_LAST: Duration = Duration::from_secs(10);
/// Devices from one installation are this close together.
const TOGETHER: Duration = Duration::from_secs(120);

/// Windows adds a number, as in `ROOT\B3RMIXSTREAM\0000`. Nobody sees these. The voice
/// cable keeps its first one, so that apps keep it when b3r Mix is updated.
fn device_name(cable: Cable) -> &'static str {
    match cable {
        Cable::Stream => "B3RMIXSTREAM",
        Cable::Voice => "B3RMIXDISCORD",
        Cable::Replay => "B3RMIXREPLAY",
    }
}

impl From<windows::core::Error> for CableError {
    fn from(error: windows::core::Error) -> Self {
        CableError::Windows(error.code().0)
    }
}

pub fn describe(code: i32) -> String {
    HRESULT(code).message()
}

/// The driver on this PC, if Steam is installed.
pub fn driver_file() -> Option<PathBuf> {
    let folder = std::env::var_os("CommonProgramFiles(x86)")?;
    Some(PathBuf::from(folder).join(DRIVER_FILE)).filter(|file| file.exists())
}

/// Also brings the others up to date, if they are from an older version.
pub fn create(wanted: &[Cable]) -> std::result::Result<(), CableError> {
    let _ = wasapi::initialize_mta();
    let driver = driver_file().ok_or(CableError::NoSteam)?;
    unsafe {
        let mut defaults = Defaults::remember()?;
        defaults.0.retain(|default| default.is_wanted());
        let steam_has_it = exists(FOR_STEAM);
        let ends = |cable| endpoints(cable).ok().flatten();
        let missing: Vec<Cable> = wanted.iter().copied().filter(|cable| ends(*cable).is_none()).collect();
        for cable in &missing {
            if !exists(device_name(*cable)) {
                add_device(*cable)?;
            }
        }
        // The first time, Windows doesn't have the driver yet.
        if !missing.iter().all(|cable| use_known_driver(*cable).is_ok()) {
            install_driver(&driver.to_string_lossy())?;
            let start = Instant::now();
            while !steam_has_it && !exists(FOR_STEAM) && start.elapsed() < FOR_STEAM_APPEARS {
                std::thread::sleep(Duration::from_millis(250));
            }
        }
        if !steam_has_it || came_with_the_cables() {
            // The cables work without this, too.
            let _ = remove_devices(FOR_STEAM);
        }

        let prepare_all = || {
            let each = Cable::ALL.map(|cable| match ends(cable) {
                Some(ends) => prepare(&ends, cable).map_err(CableError::from),
                None if wanted.contains(&cable) => Err(CableError::NotShown),
                None => Ok(()),
            });
            each.into_iter().collect::<std::result::Result<(), _>>()
        };
        // Windows needs a while to turn them into sound devices, and in between it can take
        // one away again for a moment.
        let start = Instant::now();
        let mut result = prepare_all();
        while result.is_err() && start.elapsed() < APPEAR {
            // A new device can become the default all by itself.
            defaults.restore();
            std::thread::sleep(Duration::from_millis(250));
            result = prepare_all();
        }
        let start = Instant::now();
        let mut changed = start;
        while changed.elapsed() < CALM && start.elapsed() < CALM_AT_LAST {
            if defaults.restore() {
                changed = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        result
    }
}

pub fn remove() -> std::result::Result<(), CableError> {
    unsafe {
        if came_with_the_cables() {
            remove_devices(FOR_STEAM)?;
        }
        for cable in Cable::ALL {
            remove_devices(device_name(cable))?;
        }
    }
    Ok(())
}

/// Puts the default devices back to `before`. Where that was a device nobody can use,
/// it becomes `mic` or `headphones`.
pub fn give_defaults_back(before: Defaults, mic: Option<DeviceRef>, headphones: Option<DeviceRef>) {
    // Runs on its own thread, because the caller's may belong to a window.
    let done = std::thread::spawn(move || unsafe {
        let _ = wasapi::initialize_mta();
        let wanted = before.0.into_iter().filter_map(|default| {
            if default.is_wanted() && default.is_here() {
                return Some(default);
            }
            let own = if default.flow == eCapture { &mic } else { &headphones };
            own.clone().map(|DeviceRef { id, name }| DefaultDevice { id, name, ..default })
        });
        Defaults(wanted.collect()).restore();
    });
    let _ = done.join();
}

/// Someone can have another device for calls, and that stays if it's one that works.
pub fn use_by_default(device: DeviceRef, playback: bool) -> std::result::Result<(), i32> {
    let change = move || unsafe {
        let _ = wasapi::initialize_mta();
        let all = enumerator()?;
        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
        let flow = if playback { eRender } else { eCapture };
        let id = wide(&device.id);
        for role in ROLES {
            let for_calls = role == eCommunications;
            if !for_calls || !DefaultDevice::read(&all, flow, role).is_ok_and(|now| now.is_wanted()) {
                policy.set_default_endpoint(PCWSTR(id.as_ptr()), role).ok()?;
            }
        }
        Result::Ok(())
    };
    // Runs on its own thread, because the caller's may belong to a window.
    let done = std::thread::spawn(move || change().map_err(|e| e.code().0));
    done.join().unwrap_or(Err(E_UNEXPECTED.0))
}

pub fn defaults() -> Defaults {
    std::thread::spawn(|| {
        let _ = wasapi::initialize_mta();
        unsafe { Defaults::remember() }.unwrap_or_default()
    })
    .join()
    .unwrap_or_default()
}

pub fn find(cable: Cable) -> Option<Ends> {
    // Runs on its own thread, because the caller's may belong to a window.
    std::thread::spawn(move || {
        let _ = wasapi::initialize_mta();
        let [playback, recording] = unsafe { endpoints(cable) }.ok()??;
        let reference = |device: &IMMDevice| {
            let device = wasapi::Device::from_immdevice(device.clone()).ok()?;
            Some(DeviceRef { id: device.get_id().ok()?, name: device.get_friendlyname().ok()? })
        };
        Some(Ends { playback: reference(&playback)?, recording: reference(&recording)? })
    })
    .join()
    .ok()?
}

pub fn run_as_administrator(arguments: &str) -> std::result::Result<i32, CableError> {
    let program = std::env::current_exe().map_err(|_| CableError::NotShown)?;
    let (program, arguments) = (wide(&program.to_string_lossy()), wide(arguments));
    let mut call = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(program.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        ..Default::default()
    };
    unsafe {
        match ShellExecuteExW(&mut call) {
            Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED) => return Err(CableError::Refused),
            result => result?,
        }
        let mut code = 0;
        WaitForSingleObject(call.hProcess, INFINITE);
        let done = GetExitCodeProcess(call.hProcess, &mut code);
        CloseHandle(call.hProcess)?;
        done?;
        Ok(code as i32)
    }
}

struct DeviceSet(HDEVINFO);

impl Drop for DeviceSet {
    fn drop(&mut self) {
        let _ = unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn bytes(text: &[u16]) -> Vec<u8> {
    text.iter().flat_map(|c| c.to_le_bytes()).collect()
}

fn blank() -> SP_DEVINFO_DATA {
    SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() }
}

/// Every device with this name. There should be one at most.
unsafe fn devices(name: &str) -> Result<(DeviceSet, Vec<SP_DEVINFO_DATA>)> {
    let place = wide(&format!(r"ROOT\{name}"));
    let set = SetupDiGetClassDevsW(None, PCWSTR(place.as_ptr()), None, DIGCF_ALLCLASSES)?;
    let set = DeviceSet(set);
    let mut found = Vec::new();
    let mut device = blank();
    while SetupDiEnumDeviceInfo(set.0, found.len() as u32, &mut device).is_ok() {
        found.push(device);
        device = blank();
    }
    Ok((set, found))
}

fn exists(name: &str) -> bool {
    unsafe { devices(name) }.is_ok_and(|(_, found)| !found.is_empty())
}

/// When a device was first installed.
unsafe fn installed(name: &str) -> Option<Duration> {
    let (set, found) = devices(name).ok()?;
    let mut time = [0; 8];
    let mut kind = Default::default();
    let key = &DEVPKEY_Device_FirstInstallDate;
    SetupDiGetDevicePropertyW(set.0, found.first()?, key, &mut kind, Some(&mut time), None, 0).ok()?;
    Some(Duration::from_nanos(u64::from_le_bytes(time).saturating_mul(100)))
}

/// Whether the device for Steam is only there because of b3r Mix.
unsafe fn came_with_the_cables() -> bool {
    let cables = Cable::ALL.iter().filter_map(|cable| installed(device_name(*cable))).min();
    installed(FOR_STEAM).zip(cables).is_some_and(|(steam, cables)| steam.abs_diff(cables) < TOGETHER)
}

unsafe fn add_device(cable: Cable) -> Result<()> {
    let set = DeviceSet(SetupDiCreateDeviceInfoList(Some(&MEDIA), None)?);
    let mut device = blank();
    let (name, maker) = (wide(device_name(cable)), wide(MAKER));
    SetupDiCreateDeviceInfoW(
        set.0,
        PCWSTR(name.as_ptr()),
        &MEDIA,
        PCWSTR(maker.as_ptr()),
        None,
        DICD_GENERATE_ID,
        Some(&mut device),
    )?;
    // A list of texts, which one more zero ends.
    let mut hardware = wide(HARDWARE_ID);
    hardware.push(0);
    SetupDiSetDeviceRegistryPropertyW(set.0, &mut device, SPDRP_HARDWAREID, Some(&bytes(&hardware)))?;
    SetupDiSetDeviceRegistryPropertyW(set.0, &mut device, SPDRP_FRIENDLYNAME, Some(&bytes(&maker)))?;
    SetupDiCallClassInstaller(DIF_REGISTERDEVICE, set.0, Some(&device))
}

/// Gives a device the driver that the other cables run on already, and leaves those alone.
unsafe fn use_known_driver(cable: Cable) -> Result<()> {
    let (set, found) = devices(device_name(cable))?;
    let mut restart = Default::default();
    found.iter().try_for_each(|device| {
        DiInstallDevice(None, set.0, device, None, Default::default(), Some(&mut restart))
    })
}

/// Installs it for every device that needs it. Any that has it already becomes a new device
/// for Windows, and the apps that use it lose sight of it.
unsafe fn install_driver(file: &str) -> Result<()> {
    let (file, hardware) = (wide(file), wide(HARDWARE_ID));
    // Otherwise Windows would open a window about it and wait.
    let mut restart = Default::default();
    let done = UpdateDriverForPlugAndPlayDevicesW(
        None,
        PCWSTR(hardware.as_ptr()),
        PCWSTR(file.as_ptr()),
        Default::default(),
        Some(&mut restart),
    );
    match done {
        // Every device already has this driver.
        Err(e) if e.code() == HRESULT::from_win32(ERROR_NO_MORE_ITEMS) => Ok(()),
        done => done,
    }
}

unsafe fn remove_devices(name: &str) -> Result<()> {
    let (set, found) = devices(name)?;
    for device in &found {
        SetupDiCallClassInstaller(DIF_REMOVE, set.0, Some(device))?;
    }
    Ok(())
}

unsafe fn enumerator() -> Result<IMMDeviceEnumerator> {
    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
}

/// The playback and the recording end, once both are there.
unsafe fn endpoints(cable: Cable) -> Result<Option<[IMMDevice; 2]>> {
    // Part of the path of a device, as in `{2}.\\?\root#b3rmixstream#0000#{...}\wave`.
    let path = format!("root#{}#", device_name(cable).to_lowercase());
    let all = enumerator()?;
    let find = |flow| -> Result<Option<IMMDevice>> {
        let devices = all.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        for index in 0..devices.GetCount()? {
            let device = devices.Item(index)?;
            let connected = || -> Result<String> {
                let topology: IDeviceTopology = device.Activate(CLSCTX_ALL, None)?;
                Ok(take(topology.GetConnector(0)?.GetDeviceIdConnectedTo()?))
            };
            if connected().is_ok_and(|to| to.to_lowercase().contains(&path)) {
                return Ok(Some(device));
            }
        }
        Ok(None)
    };
    Ok(find(eRender)?.zip(find(eCapture)?).map(|(playback, recording)| [playback, recording]))
}

/// Windows shows a device as "Microphone (Driver)". Some apps show only one of the two
/// parts, so both get the name of the cable.
unsafe fn rename(end: &IMMDevice, name: &str) -> Result<()> {
    let mut text = wide(name);
    let mut value = PROPVARIANT::default();
    // Borrows the text, so the usual cleanup must not free it.
    let mut inside = ManuallyDrop::new(PROPVARIANT_0_0 { vt: VT_LPWSTR, ..Default::default() });
    inside.Anonymous.pwszVal = PWSTR(text.as_mut_ptr());
    value.Anonymous.Anonymous = inside;
    let value = ManuallyDrop::new(value);
    let store = end.OpenPropertyStore(STGM_READWRITE)?;
    store.SetValue(&PKEY_Device_DeviceDesc, &*value)?;
    store.SetValue(&DRIVER_NAME, &*value)?;
    store.Commit()
}

/// The part in brackets. Microsoft doesn't document it. Windows fills it in from the
/// name of the driver's device when it starts.
const DRIVER_NAME: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0xb3f8fa53_0004_438e_9003_51a46e139bfc), pid: 6 };

/// Only changes what isn't right yet, because that cuts off the apps that use the cable.
unsafe fn prepare(ends: &[IMMDevice; 2], cable: Cable) -> Result<()> {
    let name = |end: &IMMDevice| wasapi::Device::from_immdevice(end.clone())?.get_friendlyname();
    if !ends.iter().all(|end| name(end).is_ok_and(|name| cable.is_clear(&name))) {
        let (set, found) = devices(device_name(cable))?;
        for mut device in found {
            let name = bytes(&wide(cable.name()));
            SetupDiSetDeviceRegistryPropertyW(set.0, &mut device, SPDRP_FRIENDLYNAME, Some(&name))?;
        }
        ends.iter().try_for_each(|end| rename(end, cable.name()))?;
    }
    ends.iter().try_for_each(|end| prepare_end(end))
}

unsafe fn prepare_end(end: &IMMDevice) -> Result<()> {
    let (device, mix) = (format(16, false), format(32, true));
    let now = wasapi::Device::from_immdevice(end.clone()).and_then(|end| end.get_device_format());
    if !now.is_ok_and(|now| now == device.into()) {
        let id = end.GetId()?;
        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
        let set = policy.set_device_format(PCWSTR(id.0), &device.Format, &mix.Format).ok();
        CoTaskMemFree(Some(id.0 as _));
        set?;
    }
    let volume: IAudioEndpointVolume = end.Activate(CLSCTX_ALL, None)?;
    volume.SetMasterVolumeLevel(0.0, std::ptr::null())?;
    volume.SetMute(false, std::ptr::null())
}

/// Stereo at 48 kHz.
fn format(bits: u16, float: bool) -> WAVEFORMATEXTENSIBLE {
    use windows::Win32::Media::KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE};
    use windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
    let frame = 2 * bits / 8;
    WAVEFORMATEXTENSIBLE {
        Format: WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
            nChannels: 2,
            nSamplesPerSec: crate::SAMPLE_RATE,
            nAvgBytesPerSec: crate::SAMPLE_RATE * frame as u32,
            nBlockAlign: frame,
            wBitsPerSample: bits,
            cbSize: (size_of::<WAVEFORMATEXTENSIBLE>() - size_of::<WAVEFORMATEX>()) as u16,
        },
        Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: bits },
        dwChannelMask: 3, // front left and front right
        SubFormat: if float { KSDATAFORMAT_SUBTYPE_IEEE_FLOAT } else { KSDATAFORMAT_SUBTYPE_PCM },
    }
}

const FLOWS: [EDataFlow; 2] = [eRender, eCapture];
const ROLES: [ERole; 3] = [eConsole, eMultimedia, eCommunications];

/// A device Windows uses when an app doesn't ask for one.
#[derive(Clone)]
struct DefaultDevice {
    flow: EDataFlow,
    role: ERole,
    id: String,
    name: String,
}

impl DefaultDevice {
    unsafe fn read(all: &IMMDeviceEnumerator, flow: EDataFlow, role: ERole) -> Result<Self> {
        let device = all.GetDefaultAudioEndpoint(flow, role)?;
        let id = take(device.GetId()?);
        let name = wasapi::Device::from_immdevice(device).and_then(|d| d.get_friendlyname());
        Ok(Self { flow, role, id, name: name.unwrap_or_default() })
    }

    fn is_wanted(&self) -> bool {
        !is_poor_default(&self.name, self.flow == eRender)
    }

    unsafe fn is_here(&self) -> bool {
        let state = enumerator().and_then(|all| all.GetDevice(PCWSTR(wide(&self.id).as_ptr()))?.GetState());
        state.is_ok_and(|state| state == DEVICE_STATE_ACTIVE)
    }
}

/// All of them, for each kind of use.
#[derive(Clone, Default)]
pub struct Defaults(Vec<DefaultDevice>);

impl Defaults {
    unsafe fn remember() -> Result<Self> {
        let all = enumerator()?;
        let each = FLOWS.iter().flat_map(|flow| ROLES.iter().map(move |role| (*flow, *role)));
        Ok(Self(each.filter_map(|(flow, role)| DefaultDevice::read(&all, flow, role).ok()).collect()))
    }

    /// Returns whether any had changed.
    unsafe fn restore(&self) -> bool {
        let Ok(all) = enumerator() else { return false };
        let Ok(policy) = CoCreateInstance::<_, IPolicyConfig>(&POLICY_CONFIG, None, CLSCTX_ALL) else {
            return false;
        };
        let mut changed = false;
        for DefaultDevice { flow, role, id, .. } in &self.0 {
            if !DefaultDevice::read(&all, *flow, *role).is_ok_and(|now| now.id == *id) {
                changed = true;
                // Fails if the device was unplugged, and then Windows has to choose.
                let _ = policy.set_default_endpoint(PCWSTR(wide(id).as_ptr()), *role);
            }
        }
        changed
    }
}

/// What the Windows sound settings use themselves. Microsoft doesn't document it, but
/// it has stayed the same since Windows 7 and many audio tools rely on it.
const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn get_mix_format(&self) -> HRESULT;
    fn get_device_format(&self) -> HRESULT;
    fn reset_device_format(&self) -> HRESULT;
    fn set_device_format(
        &self,
        device: PCWSTR,
        format: *const WAVEFORMATEX,
        mix: *const WAVEFORMATEX,
    ) -> HRESULT;
    fn get_processing_period(&self) -> HRESULT;
    fn set_processing_period(&self) -> HRESULT;
    fn get_share_mode(&self) -> HRESULT;
    fn set_share_mode(&self) -> HRESULT;
    fn get_property_value(&self) -> HRESULT;
    fn set_property_value(&self) -> HRESULT;
    fn set_default_endpoint(&self, device: PCWSTR, role: ERole) -> HRESULT;
    fn set_endpoint_visibility(&self) -> HRESULT;
}
