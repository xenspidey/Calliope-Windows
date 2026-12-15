//! Windows-only pieces of Jarvis mode: text to speech (WinRT) and
//! "is the default output a Bluetooth headset?" (Core Audio).

/// Synthesizes `text` with the Windows speech engine; returns a WAV file in memory.
/// `voice_hint`: part of a voice's display name ("David", "Guy"); empty = system default.
#[cfg(windows)]
pub fn synthesize_wav(text: &str, voice_hint: &str, rate: f64) -> windows::core::Result<Vec<u8>> {
    use windows::core::HSTRING;
    use windows::Media::SpeechSynthesis::SpeechSynthesizer;
    use windows::Storage::Streams::DataReader;

    let synth = SpeechSynthesizer::new()?;
    let hint = voice_hint.trim().to_lowercase();
    if !hint.is_empty() {
        if let Ok(voices) = SpeechSynthesizer::AllVoices() {
            for v in voices {
                let name = v
                    .DisplayName()
                    .map(|n| n.to_string_lossy())
                    .unwrap_or_default();
                if name.to_lowercase().contains(&hint) {
                    synth.SetVoice(&v)?;
                    break;
                }
            }
        }
    }
    if let Ok(opts) = synth.Options() {
        let _ = opts.SetSpeakingRate(rate.clamp(0.5, 3.0));
    }
    let stream = synth
        .SynthesizeTextToStreamAsync(&HSTRING::from(text))?
        .get()?;
    let size = stream.Size()? as u32;
    let input = stream.GetInputStreamAt(0)?;
    let reader = DataReader::CreateDataReader(&input)?;
    reader.LoadAsync(size)?.get()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf)?;
    Ok(buf)
}

/// Display names of the installed Windows voices.
#[cfg(windows)]
pub fn voice_names() -> Vec<String> {
    use windows::Media::SpeechSynthesis::SpeechSynthesizer;
    SpeechSynthesizer::AllVoices()
        .map(|vs| {
            vs.into_iter()
                .filter_map(|v| v.DisplayName().ok())
                .map(|n| n.to_string_lossy())
                .collect()
        })
        .unwrap_or_default()
}

/// Default playback device: (friendly name, enumerator such as "BTHENUM"/"BTHHFENUM"/"USB"/"HDAUDIO").
#[cfg(windows)]
pub fn default_output_device() -> Option<(String, String)> {
    use windows::Win32::Devices::Properties::{
        DEVPKEY_Device_EnumeratorName, DEVPKEY_Device_FriendlyName,
    };
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
    };

    unsafe {
        // Fine if COM is already initialised on this thread (S_FALSE / RPC_E_CHANGED_MODE).
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let read = |key: &windows::Win32::Foundation::DEVPROPKEY| -> String {
            let pk = PROPERTYKEY {
                fmtid: key.fmtid,
                pid: key.pid,
            };
            store
                .GetValue(&pk)
                .map(|v| v.to_string())
                .unwrap_or_default()
        };
        let name = read(&DEVPKEY_Device_FriendlyName);
        let enumerator_name = read(&DEVPKEY_Device_EnumeratorName);
        Some((name, enumerator_name))
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
/// True when the default output looks like a Bluetooth headset or earbuds.
pub fn is_bluetooth_output(name: &str, enumerator: &str) -> bool {
    let e = enumerator.to_ascii_uppercase();
    if e.starts_with("BTH") {
        return true;
    }
    let n = name.to_lowercase();
    ["bluetooth", "hands-free", "airpods", "buds", "headset"]
        .iter()
        .any(|k| n.contains(k))
}
