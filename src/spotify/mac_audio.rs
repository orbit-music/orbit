//! What the Mac knows about speakers and microphones.

use std::{
    ptr::{NonNull, null},
    sync::mpsc,
};

use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_core_audio::{
    AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectID,
    AudioObjectPropertyAddress, AudioObjectSetPropertyData, kAudioDevicePropertyLatency,
    kAudioDevicePropertyMute, kAudioDevicePropertyNominalSampleRate, kAudioDevicePropertyStreams,
    kAudioDevicePropertyTransportType, kAudioDeviceTransportTypeBuiltIn,
    kAudioHardwarePropertyDevices, kAudioObjectPropertyName, kAudioObjectPropertyScopeGlobal,
    kAudioObjectPropertyScopeInput, kAudioObjectPropertyScopeOutput, kAudioObjectSystemObject,
    kAudioStreamPropertyLatency,
};
use objc2_core_foundation::{CFRetained, CFString};
use objc2_foundation::{NSBundle, ns_string};

/// The volume that the person changes with the keyboard, for all channels at once. Its other name,
/// `kAudioHardwareServiceDeviceProperty_VirtualMainVolume`, is part of a library that is not needed.
const VOLUME: u32 = u32::from_be_bytes(*b"vmvc");

/// Something that plays sound.
pub struct Output {
    id: AudioObjectID,
    pub name: String,
    /// How long sound takes to come out, in milliseconds.
    pub delay: f32,
    pub is_muted: bool,
    /// Whether it is part of the Mac.
    pub is_built_in: bool,
    /// From 0 to 1. Some cannot be changed, such as most monitors.
    pub volume: Option<f32>,
}

impl Output {
    /// Changes the volume of the speaker itself, and makes sure that it is heard.
    pub fn set_volume(&self, volume: f32) -> bool {
        if self.is_muted && volume > 0. {
            set(self.id, kAudioDevicePropertyMute, 0_u32);
        }
        set(self.id, VOLUME, volume.clamp(0., 1.))
    }
}

pub fn outputs() -> Vec<Output> {
    let scope = kAudioObjectPropertyScopeOutput;
    let outputs = with_streams(scope).into_iter();
    outputs
        .filter_map(|(device, stream)| {
            let own = number(device, kAudioDevicePropertyLatency, scope);
            let more = number(
                stream,
                kAudioStreamPropertyLatency,
                kAudioObjectPropertyScopeGlobal,
            );
            let rate = get(
                device,
                kAudioDevicePropertyNominalSampleRate,
                kAudioObjectPropertyScopeGlobal,
                44_100_f64,
            )?;
            let delay = f64::from(own + more) / rate * 1000.;
            let volume = get(device, VOLUME, scope, 0_f32);
            let is_muted =
                number(device, kAudioDevicePropertyMute, scope) == 1 || volume == Some(0.);
            Some(Output {
                id: device,
                name: name(device)?,
                delay: delay as f32,
                is_muted,
                is_built_in: is_built_in(device),
                volume,
            })
        })
        .collect()
}

/// The names of the microphones that are part of the Mac. Using the one of Bluetooth headphones
/// would make them sound like a phone call.
pub fn own_microphones() -> Vec<String> {
    let inputs = with_streams(kAudioObjectPropertyScopeInput).into_iter();
    let own = inputs.filter(|(device, _)| is_built_in(*device));
    own.filter_map(|(device, _)| name(device)).collect()
}

fn is_built_in(device: AudioObjectID) -> bool {
    let transport = kAudioDevicePropertyTransportType;
    number(device, transport, kAudioObjectPropertyScopeGlobal) == kAudioDeviceTransportTypeBuiltIn
}

/// Whether the microphone may be used. The first time, this waits for the person's answer.
pub fn may_listen() -> bool {
    // SAFETY: It always exists.
    let Some(sound) = (unsafe { AVMediaTypeAudio }) else {
        return false;
    };
    // SAFETY: It can be called from any thread.
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(sound) };
    if status != AVAuthorizationStatus::NotDetermined {
        return status == AVAuthorizationStatus::Authorized;
    }
    // Outside of the app, such as with `cargo run`, the Mac asks for the terminal by itself. Asking
    // for it without a reason would end the program.
    let reason = ns_string!("NSMicrophoneUsageDescription");
    if NSBundle::mainBundle()
        .objectForInfoDictionaryKey(reason)
        .is_none()
    {
        return true;
    }
    let (answer, answered) = mpsc::channel();
    let answer = RcBlock::new(move |is_allowed: Bool| {
        let _ = answer.send(is_allowed.as_bool());
    });
    // SAFETY: The block can be called from any thread, and the reason was checked for above.
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(sound, &answer) };
    answered.recv().unwrap_or(false)
}

/// The devices that have streams in this direction, with the first one of each.
fn with_streams(scope: u32) -> Vec<(AudioObjectID, AudioObjectID)> {
    let devices = list(
        kAudioObjectSystemObject as AudioObjectID,
        kAudioHardwarePropertyDevices,
        kAudioObjectPropertyScopeGlobal,
    );
    let streams = |device| list(device, kAudioDevicePropertyStreams, scope);
    let devices = devices.into_iter();
    devices
        .filter_map(|device| Some((device, *streams(device).first()?)))
        .collect()
}

fn address(selector: u32, scope: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: scope,
        mElement: 0,
    }
}

fn number(object: AudioObjectID, selector: u32, scope: u32) -> u32 {
    get(object, selector, scope, 0).unwrap_or(0)
}

/// The type has to be the one of this property.
fn get<T>(object: AudioObjectID, selector: u32, scope: u32, mut value: T) -> Option<T> {
    let address = address(selector, scope);
    let mut size = size_of::<T>() as u32;
    // SAFETY: At most `size` bytes are written, which is how large the value is.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            0,
            null(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    (status == 0).then_some(value)
}

/// Changes a property of a device that plays sound. The type has to be the one of this property.
fn set<T>(device: AudioObjectID, selector: u32, value: T) -> bool {
    let address = address(selector, kAudioObjectPropertyScopeOutput);
    // SAFETY: Exactly the value is read.
    let status = unsafe {
        AudioObjectSetPropertyData(
            device,
            NonNull::from(&address),
            0,
            null(),
            size_of::<T>() as u32,
            NonNull::from(&value).cast(),
        )
    };
    status == 0
}

fn list(object: AudioObjectID, selector: u32, scope: u32) -> Vec<AudioObjectID> {
    let address = address(selector, scope);
    let mut size = 0;
    // SAFETY: Only the size is written.
    let status = unsafe {
        AudioObjectGetPropertyDataSize(
            object,
            NonNull::from(&address),
            0,
            null(),
            NonNull::from(&mut size),
        )
    };
    if status != 0 || size == 0 {
        return Vec::new();
    }
    let mut ids = vec![0; size as usize / size_of::<AudioObjectID>()];
    // SAFETY: At most `size` bytes are written, which is what the list has room for.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            0,
            null(),
            NonNull::from(&mut size),
            NonNull::from(ids.as_mut_slice()).cast(),
        )
    };
    ids.truncate(size as usize / size_of::<AudioObjectID>());
    if status == 0 { ids } else { Vec::new() }
}

fn name(object: AudioObjectID) -> Option<String> {
    let scope = kAudioObjectPropertyScopeGlobal;
    let name = get(
        object,
        kAudioObjectPropertyName,
        scope,
        None::<NonNull<CFString>>,
    )??;
    // SAFETY: The name is a string that now belongs to us.
    let name = unsafe { CFRetained::from_raw(name) };
    Some(name.to_string())
}
