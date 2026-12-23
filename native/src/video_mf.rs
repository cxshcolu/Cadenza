// windows media foundation hardware h.264 decoder (dxva / nvdec / quicksync / vcn) outputting raw nv12 frames for gpu yuv->rgba conversion

#![cfg(target_os = "windows")]

use crate::gfx::YuvLayout;
use crate::video::DecodedYuvFrame;
use std::mem::ManuallyDrop;
use windows::core::{Interface, GUID};
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11Multithread, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFDXGIDeviceManager, IMFMediaType, IMFSample, IMFTransform, MFCreateDXGIDeviceManager,
    MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample, MFShutdown, MFStartup, MFMediaType_Video,
    MFVideoFormat_H264, MFVideoFormat_NV12, MF_E_NOTACCEPTING, MF_E_TRANSFORM_NEED_MORE_INPUT,
    MF_E_TRANSFORM_STREAM_CHANGE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_VERSION, MFSTARTUP_LITE, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
    MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES,
    MFT_OUTPUT_STREAM_PROVIDES_SAMPLES,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};

// Microsoft H.264 Video Decoder MFT ({62CE7E72-4C71-4D20-B15D-452831A87D9D})
const CLSID_H264_DECODER_MFT: GUID = GUID::from_u128(0x62ce7e72_4c71_4d20_b15d_452831a87d9d);

pub(crate) struct MfH264Decoder {
    mft: IMFTransform,
    _d3d: Option<ID3D11Device>,
    _dxgi_mgr: Option<IMFDXGIDeviceManager>,
    width: u32,
    height: u32,
    y_stride: u32,
    annex_b_headers: Vec<u8>,
    sent_headers: bool,
    sample_idx: i64,
    scratch: Vec<u8>,
    com_init: bool,
    mf_started: bool,
}

impl MfH264Decoder {
    pub fn new(avcc: &[u8], width: u32, height: u32) -> Option<Self> {
        let annex_b_headers = extract_avcc_headers_annex_b(avcc);
        if annex_b_headers.is_empty() {
            return None;
        }
        unsafe {
            let com_hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            let com_init = com_hr.is_ok();
            if com_hr.is_err() && com_hr != RPC_E_CHANGED_MODE {
                return None;
            }
            if MFStartup(MF_VERSION, MFSTARTUP_LITE).is_err() {
                if com_init {
                    CoUninitialize();
                }
                return None;
            }

            let mft: IMFTransform = match CoCreateInstance(&CLSID_H264_DECODER_MFT, None, CLSCTX_INPROC_SERVER) {
                Ok(m) => m,
                Err(_) => {
                    let _ = MFShutdown();
                    if com_init {
                        CoUninitialize();
                    }
                    return None;
                }
            };

            // attach a d3d11 dxgi device manager so windows routes h.264 decode to the gpu's hardware video engine
            let (d3d, dxgi_mgr) = attach_dxva(&mft);

            let input_type = match create_h264_input_type(width, height) {
                Some(t) => t,
                None => {
                    let _ = MFShutdown();
                    if com_init {
                        CoUninitialize();
                    }
                    return None;
                }
            };
            if mft.SetInputType(0, &input_type, 0).is_err() {
                let _ = MFShutdown();
                if com_init {
                    CoUninitialize();
                }
                return None;
            }

            let (out_w, out_h, y_stride) = match select_nv12_output(&mft, width, height) {
                Some(dims) => dims,
                None => {
                    let _ = MFShutdown();
                    if com_init {
                        CoUninitialize();
                    }
                    return None;
                }
            };

            let _ = mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
            let _ = mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);

            Some(Self {
                mft,
                _d3d: d3d,
                _dxgi_mgr: dxgi_mgr,
                width: out_w,
                height: out_h,
                y_stride,
                annex_b_headers,
                sent_headers: false,
                sample_idx: 0,
                scratch: Vec::with_capacity(64 * 1024),
                com_init,
                mf_started: true,
            })
        }
    }

    pub fn decode_avcc_sample(&mut self, sample_bytes: &[u8], length_size: usize, out: &mut Vec<DecodedYuvFrame>) {
        self.scratch.clear();
        if !self.sent_headers {
            self.scratch.extend_from_slice(&self.annex_b_headers);
            self.sent_headers = true;
        }
        let mut pos = 0usize;
        while pos + length_size <= sample_bytes.len() {
            let mut len = 0usize;
            for b in &sample_bytes[pos..pos + length_size] {
                len = (len << 8) | (*b as usize);
            }
            pos += length_size;
            if len == 0 || pos + len > sample_bytes.len() {
                break;
            }
            self.scratch.extend_from_slice(&[0, 0, 0, 1]);
            self.scratch.extend_from_slice(&sample_bytes[pos..pos + len]);
            pos += len;
        }
        if self.scratch.is_empty() {
            return;
        }

        unsafe {
            let Some(sample) = make_input_sample(&self.scratch, self.sample_idx) else { return };
            self.sample_idx += 1;

            if let Err(err) = self.mft.ProcessInput(0, &sample, 0) {
                if err.code() == MF_E_NOTACCEPTING {
                    self.drain_outputs(out);
                    let _ = self.mft.ProcessInput(0, &sample, 0);
                } else {
                    return;
                }
            }
            self.drain_outputs(out);
        }
    }

    unsafe fn drain_outputs(&mut self, out: &mut Vec<DecodedYuvFrame>) {
        for _ in 0..16 {
            let Ok(info) = self.mft.GetOutputStreamInfo(0) else { break };
            let mft_provides = (info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0 as u32)) != 0;
            let alloc_sample = if mft_provides {
                None
            } else {
                let min_bytes = info.cbSize.max(self.y_stride * self.height * 3 / 2);
                make_output_sample(min_bytes)
            };
            let mut out_buf = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: ManuallyDrop::new(alloc_sample),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            }];
            let mut status = 0u32;
            let res = self.mft.ProcessOutput(0, &mut out_buf, &mut status);
            let [entry] = out_buf;
            let returned_sample = ManuallyDrop::into_inner(entry.pSample);
            let _ = ManuallyDrop::into_inner(entry.pEvents);

            match res {
                Ok(()) => {
                    if let Some(sample) = returned_sample {
                        if let Some(frame) = extract_nv12(&sample, self.width, self.height, self.y_stride) {
                            out.push(frame);
                        }
                    }
                }
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    if let Some((w, h, s)) = select_nv12_output(&self.mft, self.width, self.height) {
                        self.width = w;
                        self.height = h;
                        self.y_stride = s;
                    }
                }
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                Err(_) => break,
            }
        }
    }
}

impl Drop for MfH264Decoder {
    fn drop(&mut self) {
        unsafe {
            if self.mf_started {
                let _ = MFShutdown();
            }
            if self.com_init {
                CoUninitialize();
            }
        }
    }
}

// extracts raw untouched sps and pps nal units from an iso 14496-15 avcc record into annex-b format
fn extract_avcc_headers_annex_b(avcc: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    if avcc.len() < 7 {
        return out;
    }
    let num_sps = (avcc[5] & 0x1F) as usize;
    let mut pos = 6usize;
    for _ in 0..num_sps {
        if pos + 2 > avcc.len() {
            return out;
        }
        let len = u16::from_be_bytes([avcc[pos], avcc[pos + 1]]) as usize;
        pos += 2;
        if pos + len > avcc.len() {
            return out;
        }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&avcc[pos..pos + len]);
        pos += len;
    }
    if pos >= avcc.len() {
        return out;
    }
    let num_pps = avcc[pos] as usize;
    pos += 1;
    for _ in 0..num_pps {
        if pos + 2 > avcc.len() {
            return out;
        }
        let len = u16::from_be_bytes([avcc[pos], avcc[pos + 1]]) as usize;
        pos += 2;
        if pos + len > avcc.len() {
            return out;
        }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&avcc[pos..pos + len]);
        pos += len;
    }
    out
}

unsafe fn attach_dxva(mft: &IMFTransform) -> (Option<ID3D11Device>, Option<IMFDXGIDeviceManager>) {
    let mut device: Option<ID3D11Device> = None;
    let flags = D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    if D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, None, flags, None, D3D11_SDK_VERSION, Some(&mut device), None, None).is_err() {
        return (None, None);
    }
    let Some(dev) = device else { return (None, None) };
    if let Ok(mt) = dev.cast::<ID3D11Multithread>() {
        let _ = mt.SetMultithreadProtected(true);
    }
    let mut token = 0u32;
    let mut mgr: Option<IMFDXGIDeviceManager> = None;
    if MFCreateDXGIDeviceManager(&mut token, &mut mgr).is_err() {
        return (Some(dev), None);
    }
    let Some(mgr) = mgr else { return (Some(dev), None) };
    if mgr.ResetDevice(&dev, token).is_err() {
        return (Some(dev), None);
    }
    let raw = mgr.as_raw() as usize;
    if mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, raw).is_err() {
        return (Some(dev), None);
    }
    (Some(dev), Some(mgr))
}

unsafe fn create_h264_input_type(width: u32, height: u32) -> Option<IMFMediaType> {
    let mt = MFCreateMediaType().ok()?;
    mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).ok()?;
    mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264).ok()?;
    let packed = ((width as u64) << 32) | (height as u64);
    let _ = mt.SetUINT64(&MF_MT_FRAME_SIZE, packed);
    Some(mt)
}

unsafe fn select_nv12_output(mft: &IMFTransform, fallback_w: u32, fallback_h: u32) -> Option<(u32, u32, u32)> {
    for i in 0..32u32 {
        let Ok(mt) = mft.GetOutputAvailableType(0, i) else { break };
        let Ok(sub): windows::core::Result<GUID> = mt.GetGUID(&MF_MT_SUBTYPE) else { continue };
        if sub == MFVideoFormat_NV12 {
            if mft.SetOutputType(0, &mt, 0).is_ok() {
                let (w, h) = mt
                    .GetUINT64(&MF_MT_FRAME_SIZE)
                    .map(|p| ((p >> 32) as u32, (p & 0xFFFF_FFFF) as u32))
                    .unwrap_or((fallback_w, fallback_h));
                let stride = mt
                    .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                    .map(|s| (s as i32).unsigned_abs())
                    .unwrap_or(w)
                    .max(w);
                return Some((w.max(2), h.max(2), stride));
            }
        }
    }
    None
}

unsafe fn make_input_sample(bytes: &[u8], idx: i64) -> Option<IMFSample> {
    let sample = MFCreateSample().ok()?;
    let buf = MFCreateMemoryBuffer(bytes.len() as u32).ok()?;
    let mut ptr = std::ptr::null_mut();
    buf.Lock(&mut ptr, None, None).ok()?;
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
    let _ = buf.Unlock();
    buf.SetCurrentLength(bytes.len() as u32).ok()?;
    sample.AddBuffer(&buf).ok()?;
    let _ = sample.SetSampleTime(idx * 333_333);
    let _ = sample.SetSampleDuration(333_333);
    Some(sample)
}

unsafe fn make_output_sample(size: u32) -> Option<IMFSample> {
    let sample = MFCreateSample().ok()?;
    let buf = MFCreateMemoryBuffer(size).ok()?;
    sample.AddBuffer(&buf).ok()?;
    Some(sample)
}

unsafe fn extract_nv12(sample: &IMFSample, width: u32, height: u32, default_stride: u32) -> Option<DecodedYuvFrame> {
    let buf = sample.ConvertToContiguousBuffer().ok()?;
    let w = width as usize;
    let h = height as usize;
    let uv_h = h / 2;

    if let Ok(buf2d) = buf.cast::<IMF2DBuffer>() {
        let mut scanline0 = std::ptr::null_mut();
        let mut pitch = 0i32;
        if buf2d.Lock2D(&mut scanline0, &mut pitch).is_ok() {
            let stride = pitch.unsigned_abs() as usize;
            let res = if stride >= w && !scanline0.is_null() && pitch > 0 {
                let mut y = vec![0u8; w * h];
                let mut uv = vec![0u8; w * uv_h];
                for row in 0..h {
                    std::ptr::copy_nonoverlapping(scanline0.add(row * stride), y.as_mut_ptr().add(row * w), w);
                }
                let uv_base = scanline0.add(h * stride);
                for row in 0..uv_h {
                    std::ptr::copy_nonoverlapping(uv_base.add(row * stride), uv.as_mut_ptr().add(row * w), w);
                }
                Some(DecodedYuvFrame {
                    layout: YuvLayout::Nv12,
                    width,
                    height,
                    y,
                    y_stride: width,
                    u: uv,
                    u_stride: width,
                    v: Vec::new(),
                    v_stride: 0,
                })
            } else {
                None
            };
            let _ = buf2d.Unlock2D();
            if res.is_some() {
                return res;
            }
        }
    }

    let mut ptr = std::ptr::null_mut();
    let mut cur_len = 0u32;
    buf.Lock(&mut ptr, None, Some(&mut cur_len)).ok()?;
    let stride = (default_stride as usize).max(w);
    let need = stride * (h + uv_h);
    let res = if (cur_len as usize) >= need && !ptr.is_null() {
        let mut y = vec![0u8; w * h];
        let mut uv = vec![0u8; w * uv_h];
        for row in 0..h {
            std::ptr::copy_nonoverlapping(ptr.add(row * stride), y.as_mut_ptr().add(row * w), w);
        }
        let uv_base = ptr.add(h * stride);
        for row in 0..uv_h {
            std::ptr::copy_nonoverlapping(uv_base.add(row * stride), uv.as_mut_ptr().add(row * w), w);
        }
        Some(DecodedYuvFrame {
            layout: YuvLayout::Nv12,
            width,
            height,
            y,
            y_stride: width,
            u: uv,
            u_stride: width,
            v: Vec::new(),
            v_stride: 0,
        })
    } else {
        None
    };
    let _ = buf.Unlock();
    res
}
