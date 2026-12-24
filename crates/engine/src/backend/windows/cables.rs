//! b3r Mix's own virtual cables.
//!
//! Windows only accepts sound drivers that Microsoft has signed. Steam brings one, a
//! "Steam Streaming Microphone": whatever plays into it comes out as a mic. Windows
//! can run several copies of a driver, so b3r Mix makes its own copies under its own
//! name. The one Steam uses stays as it is.
//!
//! The driver passes bytes on without looking at them, so both ends of a cable need
//! the same format, and it starts out 30 dB too loud.

use super::volumes::take;
use crate::cables::{Cable, CableError, Ends};
use crate::model::DeviceRef;
use std::mem::ManuallyDrop;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::core::{interface, w, IUnknown, IUnknown_Vtbl, Result, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_DeviceDesc;
use windows::Win32::Foundation::CloseHandle;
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

/// Windows adds a number, as in `ROOT\B3RMIXSTREAM\0000`.
fn device_name(cable: Cable) -> &'static str {
    match cable {
        Cable::Stream => "B3RMIXSTREAM",
        Cable::Discord => "B3RMIXDISCORD",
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

pub fn create() -> std::result::Result<(), CableError> {
    let _ = wasapi::initialize_mta();
    let driver = driver_file().ok_or(CableError::NoSteam)?;
    unsafe {
        let defaults = Defaults::remember()?;
        for cable in Cable::ALL {
            if !exists(cable) {
                add_device(cable)?;
            }
        }
        install_driver(&driver.to_string_lossy())?;

        // Windows needs a moment to turn them into sound devices.
        let start = Instant::now();
        let found = loop {
            let found = Cable::ALL.map(|cable| endpoints(cable).ok().flatten());
            if found.iter().all(Option::is_some) || start.elapsed() > APPEAR {
                break found;
            }
            std::thread::sleep(Duration::from_millis(250));
        };
        // A new device can become the default all by itself.
        let restored = defaults.restore();
        for (cable, ends) in Cable::ALL.iter().zip(&found) {
            for end in ends.as_ref().ok_or(CableError::NotShown)? {
                prepare(end, *cable)?;
            }
        }
        Ok(restored?)
    }
}

pub fn remove() -> std::result::Result<(), CableError> {
    for cable in Cable::ALL {
        unsafe { remove_device(cable) }?;
    }
    Ok(())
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

/// Every copy of a cable's device. There should be one at most.
unsafe fn devices(cable: Cable) -> Result<(DeviceSet, Vec<SP_DEVINFO_DATA>)> {
    let place = wide(&format!(r"ROOT\{}", device_name(cable)));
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

fn exists(cable: Cable) -> bool {
    unsafe { devices(cable) }.is_ok_and(|(_, found)| !found.is_empty())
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

unsafe fn install_driver(file: &str) -> Result<()> {
    let (file, hardware) = (wide(file), wide(HARDWARE_ID));
    let done = UpdateDriverForPlugAndPlayDevicesW(
        None,
        PCWSTR(hardware.as_ptr()),
        PCWSTR(file.as_ptr()),
        Default::default(),
        None,
    );
    match done {
        // Every device already has this driver.
        Err(e) if e.code() == HRESULT::from_win32(ERROR_NO_MORE_ITEMS) => Ok(()),
        done => done,
    }
}

unsafe fn remove_device(cable: Cable) -> Result<()> {
    let (set, found) = devices(cable)?;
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

/// The part of a device's name that Windows also lets people change themselves.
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
    store.Commit()
}

unsafe fn prepare(end: &IMMDevice, cable: Cable) -> Result<()> {
    rename(end, cable.name())?;

    let id = end.GetId()?;
    let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
    let (device, mix) = (format(16, false), format(32, true));
    let set = policy.set_device_format(PCWSTR(id.0), &device.Format, &mix.Format).ok();
    CoTaskMemFree(Some(id.0 as _));
    set?;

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

/// Which devices Windows uses when an app doesn't ask for one.
struct Defaults(Vec<(EDataFlow, ERole, String)>);

impl Defaults {
    unsafe fn read(all: &IMMDeviceEnumerator, flow: EDataFlow, role: ERole) -> Option<String> {
        Some(take(all.GetDefaultAudioEndpoint(flow, role).ok()?.GetId().ok()?))
    }

    unsafe fn remember() -> Result<Self> {
        let all = enumerator()?;
        let each = FLOWS.iter().flat_map(|flow| ROLES.iter().map(move |role| (*flow, *role)));
        Ok(Self(each.filter_map(|(flow, role)| Some((flow, role, Self::read(&all, flow, role)?))).collect()))
    }

    unsafe fn restore(&self) -> Result<()> {
        let all = enumerator()?;
        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
        for (flow, role, id) in &self.0 {
            if Self::read(&all, *flow, *role).as_ref() != Some(id) {
                policy.set_default_endpoint(PCWSTR(wide(id).as_ptr()), *role).ok()?;
            }
        }
        Ok(())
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
