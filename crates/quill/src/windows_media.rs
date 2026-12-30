// Windows 11 media worker. Spawned in the same way as the Mac media adapter.
// Process loopback must never silently switch to recording the whole output.
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    mem::size_of,
    sync::{Arc, mpsc},
    thread::sleep,
    time::Duration,
};
use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Foundation::*,
        Graphics::Gdi::*,
        Media::Audio::*,
        Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
        System::{
            Com::{StructuredStorage::*, *},
            Threading::*,
            Variant::VT_BLOB,
        },
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, HSTRING, Interface, PWSTR, Ref, implement},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Default)]
struct Discord {
    window: HWND,
    pid: u32,
    area: i64,
}

fn discord() -> Result<Discord> {
    #[expect(unsafe_code)]
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: EnumWindows passes the exclusive Discord pointer below
        // synchronously. The process query receives the UTF-16 buffer capacity.
        unsafe {
            let best = &mut *(data.0 as *mut Discord);
            let mut rect = RECT::default();
            if !IsWindowVisible(hwnd).as_bool()
                || IsIconic(hwnd).as_bool()
                || GetClientRect(hwnd, &mut rect).is_err()
            {
                return true.into();
            }
            let area = i64::from(rect.right) * i64::from(rect.bottom);
            if area <= best.area {
                return true.into();
            }
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                let mut buffer = [0u16; 1024];
                let mut length = buffer.len() as u32;
                let ok = QueryFullProcessImageNameW(
                    handle,
                    PROCESS_NAME_WIN32,
                    PWSTR(buffer.as_mut_ptr()),
                    &mut length,
                )
                .is_ok();
                let _ = CloseHandle(handle);
                if ok {
                    let path = String::from_utf16_lossy(&buffer[..length as usize]).to_lowercase();
                    if matches!(
                        path.rsplit('\\').next(),
                        Some("discord.exe" | "discordptb.exe" | "discordcanary.exe")
                    ) {
                        *best = Discord {
                            window: hwnd,
                            pid,
                            area,
                        };
                    }
                }
            }
            true.into()
        }
    }
    let mut best = Discord::default();
    #[expect(unsafe_code)]
    // SAFETY: best lives through synchronous enumeration and only visit
    // accesses it until EnumWindows returns.
    unsafe {
        EnumWindows(Some(visit), LPARAM(std::ptr::from_mut(&mut best) as isize))?;
    }
    if best.pid == 0 {
        return Err(crate::i18n::tr("Open and restore the Discord desktop window.").into());
    }
    Ok(best)
}

fn frames(source: &Discord, width: usize, height: usize) -> Result<()> {
    let mut output = io::stdout().lock();
    let mut frame = vec![0; width * height * 3];
    loop {
        #[expect(unsafe_code)]
        // SAFETY: The dimension bounds keep the 32-bit bitmap size in range.
        // Flush and deselect before reading, then release the DIB after copying.
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(source.window, Some(&mut pid));
            if pid != source.pid {
                return Err(crate::i18n::tr("Discord closed.").into());
            }
            let mut rect = RECT::default();
            GetClientRect(source.window, &mut rect)?;
            let (w, h) = (rect.right, rect.bottom);
            if w <= 0 || h <= 0 || w > 8192 || h > 8192 || IsIconic(source.window).as_bool() {
                sleep(Duration::from_millis(250));
                continue;
            }
            let mut info = BITMAPINFO::default();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            let previous = SelectObject(dc, bitmap.into());
            let printed = PrintWindow(source.window, dc, PRINT_WINDOW_FLAGS(3)).as_bool();
            let _ = GdiFlush();
            SelectObject(dc, previous);
            let _ = DeleteDC(dc);
            if printed && !bits.is_null() {
                let src = std::slice::from_raw_parts(bits.cast::<u8>(), (w * h * 4) as usize);
                let scale = (width as f32 / w as f32).min(height as f32 / h as f32);
                let sw = ((w as f32 * scale) as usize).clamp(1, width);
                let sh = ((h as f32 * scale) as usize).clamp(1, height);
                frame.fill(0);
                for y in 0..sh {
                    for x in 0..sw {
                        let i = 4 * ((y * h as usize / sh) * w as usize + x * w as usize / sw);
                        let j = 3 * ((y + (height - sh) / 2) * width + x + (width - sw) / 2);
                        frame[j..j + 3].copy_from_slice(&[src[i + 2], src[i + 1], src[i]]);
                    }
                }
            }
            let _ = DeleteObject(bitmap.into());
            if !printed || bits.is_null() {
                return Err(crate::i18n::tr("Discord window capture failed.").into());
            }
        }
        output.write_all(&frame)?;
        sleep(Duration::from_millis(200));
    }
}

#[expect(
    unsafe_code,
    reason = "windows-rs generates the COM callback vtable and ABI methods"
)]
fn activation_handler(
    done: mpsc::Sender<()>,
    settings: Arc<AUDIOCLIENT_ACTIVATION_PARAMS>,
) -> IActivateAudioInterfaceCompletionHandler {
    #[implement(IActivateAudioInterfaceCompletionHandler)]
    struct Activation {
        done: mpsc::Sender<()>,
        // The API can complete after the worker stops waiting.
        _settings: Arc<AUDIOCLIENT_ACTIVATION_PARAMS>,
    }

    impl IActivateAudioInterfaceCompletionHandler_Impl for Activation_Impl {
        fn ActivateCompleted(
            &self,
            _: Ref<'_, IActivateAudioInterfaceAsyncOperation>,
        ) -> windows::core::Result<()> {
            let _ = self.done.send(());
            Ok(())
        }
    }

    Activation {
        done,
        _settings: settings,
    }
    .into()
}

fn loopback(pid: u32) -> Result<IAudioClient> {
    let settings = Arc::new(AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    });
    let settings_ptr = Arc::as_ptr(&settings).cast_mut();
    let (send, recv) = mpsc::channel();
    let handler = activation_handler(send, settings);
    #[expect(unsafe_code)]
    // SAFETY: The VT_BLOB describes the process-loopback variant with
    // its exact size. The completion handler owns the settings across timeouts.
    unsafe {
        let mut params = PROPVARIANT::default();
        let fields = &mut *params.Anonymous.Anonymous;
        fields.vt = VT_BLOB;
        fields.Anonymous.blob = BLOB {
            cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
            pBlobData: settings_ptr.cast(),
        };
        let operation = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&params),
            &handler,
        )?;
        recv.recv_timeout(Duration::from_secs(10))?;
        let mut status = windows::core::HRESULT::default();
        let mut object = None;
        operation.GetActivateResult(&mut status, &mut object)?;
        status.ok()?;
        Ok(object
            .ok_or_else(|| crate::i18n::tr("Cannot capture Discord audio."))?
            .cast()?)
    }
}

fn devices(
    enumerator: &IMMDeviceEnumerator,
    flow: EDataFlow,
    formats: &mut BTreeMap<String, serde_json::Value>,
) -> Result<BTreeMap<String, String>> {
    let mut devices = BTreeMap::new();
    #[expect(unsafe_code)]
    // SAFETY: Enumerate valid endpoint indexes and copy the returned strings
    // before freeing COM allocations and clearing the owned property variant.
    unsafe {
        let list = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        for index in 0..list.GetCount()? {
            let device = list.Item(index)?;
            let id = device.GetId()?;
            let key = id.to_string();
            CoTaskMemFree(Some(id.0.cast()));
            let key = key?;
            let store = device.OpenPropertyStore(STGM_READ)?;
            let mut value = store.GetValue(&PKEY_Device_FriendlyName)?;
            let label = PropVariantToStringAlloc(&value);
            PropVariantClear(&mut value)?;
            let label = label?;
            let name = label.to_string();
            CoTaskMemFree(Some(label.0.cast()));
            // SAFETY: copy the format fields while the COM allocation lives.
            // Query only, without initialising or starting a capture client.
            if flow == eCapture
                && let Ok(client) = device.Activate::<IAudioClient>(CLSCTX_ALL, None)
                && let Ok(native) = client.GetMixFormat()
                && !native.is_null()
            {
                let (channels, rate) = ((*native).nChannels, (*native).nSamplesPerSec);
                CoTaskMemFree(Some(native.cast()));
                formats.insert(
                    key.clone(),
                    serde_json::json!({"channels":channels,"rate":rate}),
                );
            }
            devices.insert(key, name?);
        }
    }
    Ok(devices)
}

fn audio(action: &str, target: &str) -> Result<()> {
    #[expect(unsafe_code)]
    // SAFETY: run initializes COM. Use mono PCM or the verified six-channel float endpoint format.
    // Access only the granted frame count between GetBuffer and ReleaseBuffer.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        if action == "devices" {
            let mut formats = BTreeMap::new();
            let inputs = devices(&enumerator, eCapture, &mut formats)?;
            let outputs = devices(&enumerator, eRender, &mut formats)?;
            let result = serde_json::json!({"inputs":inputs,"outputs":outputs,"formats":formats});
            return Ok(serde_json::to_writer(io::stdout().lock(), &result)?);
        }
        let playback = action == "play";
        let mut flags =
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        let client: IAudioClient = if action == "discord" {
            flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
            loopback(discord()?.pid)?
        } else {
            let device = if target.is_empty() {
                enumerator
                    .GetDefaultAudioEndpoint(if playback { eRender } else { eCapture }, eConsole)?
            } else {
                enumerator.GetDevice(&HSTRING::from(target))?
            };
            device.Activate(CLSCTX_ALL, None)?
        };
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: 16000,
            nAvgBytesPerSec: 32000,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let array = action == "array";
        if array {
            let native = client.GetMixFormat()?;
            // WASAPI returns a COM-allocated WAVEFORMATEX with optional extension.
            let fmt = *native;
            let float = fmt.wFormatTag == 3
                || (fmt.wFormatTag == 0xfffe && fmt.cbSize >= 22 && {
                    let sub = (*native.cast::<WAVEFORMATEXTENSIBLE>()).SubFormat;
                    sub == windows::core::GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71)
                });
            let valid = float
                && fmt.nChannels == 6
                && fmt.nSamplesPerSec == 16000
                && fmt.wBitsPerSample == 32
                && fmt.nBlockAlign == 24;
            let result = valid.then(|| {
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, native, None)
            });
            CoTaskMemFree(Some(native.cast()));
            result.ok_or_else(|| crate::i18n::tr("Select the six-channel 16 kHz USB array."))??;
        } else {
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1_000_000, 0, &format, None)?;
        }
        let tick = Duration::from_millis(5);
        if playback {
            let sink: IAudioRenderClient = client.GetService()?;
            let capacity = client.GetBufferSize()?;
            let mut input = io::stdin().lock();
            let mut pcm = [0u8; 640];
            client.Start()?;
            loop {
                let mut n = 0;
                while n < pcm.len() {
                    let read = input.read(&mut pcm[n..])?;
                    if read == 0 {
                        break;
                    }
                    n += read;
                }
                if n < 2 {
                    break;
                }
                let mut sent = 0;
                while sent < n / 2 {
                    let count = (capacity - client.GetCurrentPadding()?).min((n / 2 - sent) as u32);
                    if count == 0 {
                        sleep(tick);
                        continue;
                    }
                    let ptr = sink.GetBuffer(count)?;
                    std::ptr::copy_nonoverlapping(
                        pcm.as_ptr().add(sent * 2),
                        ptr,
                        count as usize * 2,
                    );
                    sink.ReleaseBuffer(count, 0)?;
                    sent += count as usize;
                }
            }
            while client.GetCurrentPadding()? != 0 {
                sleep(tick);
            }
            client.Stop()?;
            return Ok(());
        }
        let stream: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        let mut output = io::stdout().lock();
        let mut bytes = Vec::new();
        loop {
            if stream.GetNextPacketSize()? == 0 {
                sleep(tick);
                continue;
            }
            let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
            stream.GetBuffer(&mut data, &mut count, &mut flags, None, None)?;
            bytes.clear();
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                bytes.resize(count as usize * if array { 24 } else { 4 }, 0);
            } else if array {
                bytes.extend_from_slice(std::slice::from_raw_parts(data, count as usize * 24));
            } else {
                for sample in std::slice::from_raw_parts(data.cast::<i16>(), count as usize) {
                    bytes.extend_from_slice(&(*sample as f32 / 32768.).to_le_bytes());
                }
            }
            stream.ReleaseBuffer(count)?;
            output.write_all(&bytes)?;
            output.flush()?;
        }
    }
}

pub fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(2).collect();
    let action = args.first().map(String::as_str).unwrap_or("");
    #[expect(unsafe_code)]
    // SAFETY: This is the entry point of the dedicated media child process.
    // Initialize its main thread before any COM calls.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    match action {
        "check" => {
            discord()?;
            Ok(())
        }
        "frames" => frames(&discord()?, 1440, 900),
        "devices" | "mic" | "array" | "discord" | "play" => {
            audio(action, args.get(1).map(String::as_str).unwrap_or(""))
        }
        _ => Err(crate::i18n::tr("Unknown media operation.").into()),
    }
}
