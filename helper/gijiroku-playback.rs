//! Windows playback helper: WASAPI loopback to 16 kHz mono i16le on stdout.
//! PCM is never written to disk. Stdin EOF stops capture.

#[cfg(not(windows))]
fn main() {
    eprintln!("gijiroku-playback is the Windows WASAPI helper");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() {
    if let Err(error) = windows_capture::run() {
        eprintln!("error {error}");
        std::process::exit(2);
    }
}

#[cfg(windows)]
mod windows_capture {
    use std::{
        io::{self, Read, Write},
        mem::{size_of, ManuallyDrop},
        sync::{
            atomic::{AtomicBool, Ordering},
            mpsc, Arc, Mutex,
        },
        thread,
        time::{Duration, Instant},
    };
    use windows::{
        core::{implement, Interface, HRESULT, PROPVARIANT},
        Win32::{
            Foundation::{E_NOINTERFACE, E_POINTER, S_FALSE, S_OK},
            Media::{
                Audio::{
                    ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation,
                    IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl,
                    IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
                    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                    AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                    AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
                    AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
                    PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
                    WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVE_FORMAT_PCM, eConsole, eRender,
                },
                KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE},
                Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT},
            },
            System::{
                Com::{
                    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
                    COINIT_MULTITHREADED, IAgileObject, IAgileObject_Impl,
                },
                Variant::VT_BLOB,
            },
        },
    };

    const OUT_RATE: u32 = 16_000;
    const STOP: AtomicBool = AtomicBool::new(false);

    #[derive(Clone, Copy)]
    enum SampleFmt {
        I16,
        I24,
        I32,
        F32,
    }

    #[derive(Clone, Copy)]
    struct CaptureFormat {
        rate: u32,
        channels: u16,
        sample: SampleFmt,
        block_align: usize,
    }

    struct Resampler {
        pending: Vec<f32>,
        phase: f64,
        step: f64,
    }

    impl Resampler {
        fn new(src_hz: u32) -> Self {
            Self {
                pending: Vec::new(),
                phase: 0.0,
                step: src_hz as f64 / OUT_RATE as f64,
            }
        }

        fn push(&mut self, mono: &[f32], out: &mut Vec<u8>) {
            self.pending.extend_from_slice(mono);
            while (self.phase as usize) + 1 < self.pending.len() {
                let i = self.phase as usize;
                let frac = (self.phase - i as f64) as f32;
                let sample = self.pending[i] * (1.0 - frac) + self.pending[i + 1] * frac;
                let pcm = (sample.clamp(-1.0, 1.0) * 32767.0) as i16;
                out.extend_from_slice(&pcm.to_le_bytes());
                self.phase += self.step;
            }
            let drop = self.phase as usize;
            if drop > 0 {
                let drop = drop.min(self.pending.len());
                self.pending.drain(..drop);
                self.phase -= drop as f64;
            }
        }
    }

    #[implement(IActivateAudioInterfaceCompletionHandler, IAgileObject)]
    struct ActivationHandler {
        tx: Mutex<Option<mpsc::Sender<windows::core::Result<IAudioClient>>>>,
    }

    impl IAgileObject_Impl for ActivationHandler_Impl {}

    impl IActivateAudioInterfaceCompletionHandler_Impl for ActivationHandler_Impl {
        fn ActivateCompleted(
            &self,
            operation: Option<&IActivateAudioInterfaceAsyncOperation>,
        ) -> windows::core::Result<()> {
            let result = (|| {
                let operation = operation.ok_or_else(|| windows::core::Error::from(E_POINTER))?;
                let mut hr = HRESULT(0);
                let mut iface = None;
                unsafe { operation.GetActivateResult(&mut hr, &mut iface)? };
                hr.ok()?;
                let unk = iface.ok_or_else(|| windows::core::Error::from(E_NOINTERFACE))?;
                unk.cast::<IAudioClient>()
            })();
            if let Some(tx) = self.tx.lock().unwrap().take() {
                let _ = tx.send(result);
            }
            Ok(())
        }
    }

    struct ComGuard {
        uninit: bool,
    }

    impl ComGuard {
        fn init() -> windows::core::Result<Self> {
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if hr == S_OK || hr == S_FALSE {
                Ok(Self { uninit: true })
            } else if hr.0 as u32 == 0x8001_0106 {
                // RPC_E_CHANGED_MODE: COM already initialized on this thread.
                Ok(Self { uninit: false })
            } else {
                Err(windows::core::Error::from(hr))
            }
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.uninit {
                unsafe { CoUninitialize() };
            }
        }
    }

    fn pcm_mono_format() -> WAVEFORMATEX {
        WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: OUT_RATE,
            nAvgBytesPerSec: OUT_RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        }
    }

    fn parse_format(wfx: *const WAVEFORMATEX) -> Result<CaptureFormat, String> {
        let format = unsafe { std::ptr::read_unaligned(wfx) };
        let tag = format.wFormatTag as u32;
        let channels = format.nChannels;
        let rate = format.nSamplesPerSec;
        let bits = format.wBitsPerSample;
        let block_align = format.nBlockAlign as usize;
        let sample = if tag == WAVE_FORMAT_IEEE_FLOAT as u32 && bits == 32 {
            SampleFmt::F32
        } else if tag == WAVE_FORMAT_PCM as u32 && bits == 16 {
            SampleFmt::I16
        } else if tag == WAVE_FORMAT_PCM as u32 && bits == 24 {
            SampleFmt::I24
        } else if tag == WAVE_FORMAT_PCM as u32 && bits == 32 {
            SampleFmt::I32
        } else if tag == WAVE_FORMAT_EXTENSIBLE as u32 && format.cbSize >= 22 {
            let ext = unsafe { std::ptr::read_unaligned(wfx as *const WAVEFORMATEXTENSIBLE) };
            let sub = ext.SubFormat;
            if sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT && bits == 32 {
                SampleFmt::F32
            } else if sub == KSDATAFORMAT_SUBTYPE_PCM && bits == 16 {
                SampleFmt::I16
            } else if sub == KSDATAFORMAT_SUBTYPE_PCM && bits == 24 {
                SampleFmt::I24
            } else if sub == KSDATAFORMAT_SUBTYPE_PCM && bits == 32 {
                SampleFmt::I32
            } else {
                return Err(format!("unsupported extensible format bits={bits}"));
            }
        } else {
            return Err(format!("unsupported format tag={tag} bits={bits}"));
        };
        if channels == 0 || rate == 0 || block_align == 0 {
            return Err("invalid capture format".into());
        }
        Ok(CaptureFormat {
            rate,
            channels,
            sample,
            block_align,
        })
    }

    fn activate_process_loopback() -> Result<IAudioClient, String> {
        let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: std::process::id(),
                    ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
                },
            },
        };
        // PROPVARIANT's Drop calls PropVariantClear, which would CoTaskMemFree the stack blob.
        let raw = windows::core::imp::PROPVARIANT {
            Anonymous: windows::core::imp::PROPVARIANT_0 {
                Anonymous: windows::core::imp::PROPVARIANT_0_0 {
                    vt: VT_BLOB.0,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: windows::core::imp::PROPVARIANT_0_0_0 {
                        blob: windows::core::imp::BLOB {
                            cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                            pBlobData: (&mut params as *mut AUDIOCLIENT_ACTIVATION_PARAMS).cast(),
                        },
                    },
                },
            },
        };
        let prop = ManuallyDrop::new(unsafe { std::mem::transmute::<_, PROPVARIANT>(raw) });
        let (tx, rx) = mpsc::channel();
        let handler: IActivateAudioInterfaceCompletionHandler = ActivationHandler {
            tx: Mutex::new(Some(tx)),
        }
        .into();
        let _operation = unsafe {
            ActivateAudioInterfaceAsync(
                VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
                &IAudioClient::IID,
                Some(&*prop as *const PROPVARIANT),
                &handler,
            )
        }
        .map_err(|e| format!("ActivateAudioInterfaceAsync {e}"))?;
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|_| "process loopback activation timed out".to_string())?
            .map_err(|e| format!("process loopback activation {e}"))
    }

    fn initialize_client(client: &IAudioClient) -> Result<CaptureFormat, String> {
        let requested = pcm_mono_format();
        let flags = AUDCLNT_STREAMFLAGS_LOOPBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if unsafe { client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1_000_000, 0, &requested, None) }.is_ok() {
            return Ok(CaptureFormat {
                rate: OUT_RATE,
                channels: 1,
                sample: SampleFmt::I16,
                block_align: 2,
            });
        }
        let mix = unsafe { client.GetMixFormat() }.map_err(|e| format!("GetMixFormat {e}"))?;
        let parsed = parse_format(mix);
        let initialized = parsed.and_then(|format| {
            unsafe {
                client.Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_LOOPBACK,
                    1_000_000,
                    0,
                    mix,
                    None,
                )
            }
            .map_err(|e| format!("Initialize mix format {e}"))?;
            Ok(format)
        });
        unsafe { CoTaskMemFree(Some(mix as *const _)) };
        initialized
    }

    fn open_process_loopback() -> Result<(IAudioClient, CaptureFormat, &'static str), String> {
        let client = activate_process_loopback()?;
        let format = initialize_client(&client)?;
        Ok((client, format, "WASAPI process loopback"))
    }

    fn open_endpoint_loopback() -> Result<(IAudioClient, CaptureFormat, &'static str), String> {
        let enumerator: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|e| format!("MMDeviceEnumerator {e}"))?;
        let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
            .map_err(|e| format!("default render device {e}"))?;
        let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
            .map_err(|e| format!("Activate IAudioClient {e}"))?;
        let format = initialize_client(&client)?;
        Ok((client, format, "WASAPI endpoint loopback"))
    }

    fn decode_frames(format: CaptureFormat, data: &[u8], silent: bool, mono: &mut Vec<f32>) {
        let frames = data.len() / format.block_align;
        mono.clear();
        mono.reserve(frames);
        if silent {
            mono.resize(frames, 0.0);
            return;
        }
        let channels = format.channels as usize;
        for frame in 0..frames {
            let mut sum = 0.0f32;
            for channel in 0..channels {
                let offset = frame * format.block_align + channel * sample_bytes(format);
                sum += read_sample(format.sample, &data[offset..]);
            }
            mono.push(sum / channels as f32);
        }
    }

    fn sample_bytes(format: CaptureFormat) -> usize {
        match format.sample {
            SampleFmt::I16 => 2,
            SampleFmt::I24 => 3,
            SampleFmt::I32 | SampleFmt::F32 => 4,
        }
    }

    fn read_sample(sample: SampleFmt, bytes: &[u8]) -> f32 {
        match sample {
            SampleFmt::I16 => i16::from_le_bytes([bytes[0], bytes[1]]) as f32 / 32768.0,
            SampleFmt::I24 => {
                let value = i32::from_le_bytes([bytes[0], bytes[1], bytes[2], if bytes[2] & 0x80 != 0 { 0xff } else { 0 }]);
                value as f32 / 8_388_608.0
            }
            SampleFmt::I32 => i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32 / 2_147_483_648.0,
            SampleFmt::F32 => f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        }
    }

    fn write_pcm(stdout: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
        stdout.write_all(bytes)?;
        stdout.flush()
    }

    pub fn run() -> Result<(), String> {
        let _com = ComGuard::init().map_err(|e| format!("CoInitializeEx {e}"))?;
        let (client, format, source) = open_process_loopback().or_else(|process_error| {
            eprintln!("process loopback unavailable: {process_error}");
            open_endpoint_loopback()
        })?;
        let capture: IAudioCaptureClient =
            unsafe { client.GetService() }.map_err(|e| format!("IAudioCaptureClient {e}"))?;
        unsafe { client.Start() }.map_err(|e| format!("Start {e}"))?;
        eprintln!("capturing {source} at {} Hz", format.rate);

        let stop = Arc::new(AtomicBool::new(false));
        let stop_reader = stop.clone();
        thread::spawn(move || {
            let mut stdin = io::stdin();
            let mut buf = [0u8; 64];
            loop {
                match stdin.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
            }
            stop_reader.store(true, Ordering::Relaxed);
            STOP.store(true, Ordering::Relaxed);
        });

        let mut stdout = io::stdout();
        let mut resampler = Resampler::new(format.rate);
        let mut pcm = Vec::new();
        let mut mono = Vec::new();
        let started = Instant::now();
        let mut frames_out = 0u64;

        while !stop.load(Ordering::Relaxed) {
            loop {
                let packet = unsafe { capture.GetNextPacketSize() }.map_err(|e| format!("GetNextPacketSize {e}"))?;
                if packet == 0 {
                    break;
                }
                let mut data = std::ptr::null_mut();
                let mut frames = 0u32;
                let mut flags = 0u32;
                unsafe { capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None) }
                    .map_err(|e| format!("GetBuffer {e}"))?;
                let silent = flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0;
                let bytes = if silent || data.is_null() {
                    vec![0u8; frames as usize * format.block_align]
                } else {
                    unsafe { std::slice::from_raw_parts(data, frames as usize * format.block_align) }.to_vec()
                };
                unsafe { capture.ReleaseBuffer(frames) }.map_err(|e| format!("ReleaseBuffer {e}"))?;
                decode_frames(format, &bytes, silent, &mut mono);
                pcm.clear();
                resampler.push(&mono, &mut pcm);
                frames_out += (pcm.len() / 2) as u64;
                write_pcm(&mut stdout, &pcm).map_err(|e| format!("stdout {e}"))?;
            }

            let expected = (started.elapsed().as_secs_f64() * OUT_RATE as f64) as u64;
            if frames_out + 160 < expected {
                let missing = (expected - frames_out) as usize;
                pcm.clear();
                pcm.resize(missing * 2, 0);
                frames_out += missing as u64;
                write_pcm(&mut stdout, &pcm).map_err(|e| format!("stdout {e}"))?;
            }
            thread::sleep(Duration::from_millis(10));
        }

        let _ = unsafe { client.Stop() };
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn resample_16k_is_identity_length() {
            let mut resampler = Resampler::new(16_000);
            let mut out = Vec::new();
            resampler.push(&[0.0, 0.5, -0.5, 0.25], &mut out);
            assert_eq!(out.len(), 6);
        }

        #[test]
        fn pcm_i16_downmix_and_scale() {
            let format = CaptureFormat {
                rate: 16_000,
                channels: 2,
                sample: SampleFmt::I16,
                block_align: 4,
            };
            let mut bytes = Vec::new();
            bytes.extend_from_slice(&16384i16.to_le_bytes());
            bytes.extend_from_slice(&(-16384i16).to_le_bytes());
            let mut mono = Vec::new();
            decode_frames(format, &bytes, false, &mut mono);
            assert_eq!(mono.len(), 1);
            assert!(mono[0].abs() < 0.001);
        }
    }
}
