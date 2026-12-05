//! Keep capture inside the signed GUI process so macOS grants access to that app.
use std::{
    ffi::{c_char, c_void, CStr, CString},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::SyncSender,
    },
};
type Destroy = unsafe extern "C" fn(*mut c_void);
type Callback = unsafe extern "C" fn(*const f32, u32, *mut c_void);
type Start = unsafe extern "C" fn(*mut c_void, Callback, *mut c_void) -> i32;
struct Context {
    sender: SyncSender<(u64, Vec<f32>)>,
    offset: AtomicU64,
}
pub struct Tap {
    _library: libloading::Library,
    handle: *mut c_void,
    destroy: Destroy,
    start: Start,
    context: Box<Context>,
    pub rate: u32,
}
unsafe extern "C" fn receive(samples: *const f32, count: u32, context: *mut c_void) {
    if samples.is_null() || context.is_null() {
        return;
    }
    // Core Audio owns these samples only for this callback; copy before returning.
    let context = unsafe { &*context.cast::<Context>() };
    let offset = context.offset.fetch_add(count as u64, Ordering::Relaxed);
    let data = unsafe { std::slice::from_raw_parts(samples, count as usize) }.to_vec();
    let _ = context.sender.try_send((offset, data));
}
impl Tap {
    pub fn open(bundle: &str, sender: SyncSender<(u64, Vec<f32>)>) -> Result<Self, String> {
        let root = crate::audio::resources();
        let path = if root.join("native/libVaraAudio.dylib").exists() {
            root.join("native/libVaraAudio.dylib")
        } else {
            root.join("../Frameworks/libVaraAudio.dylib")
        };
        let bundle = CString::new(bundle).map_err(|_| "Invalid application bundle ID")?;
        // The only loaded code is our bundled, signed capture library.
        unsafe {
            let library = libloading::Library::new(&path)
                .map_err(|e| format!("Cannot load audio capture library: {e}. Rebuild the app."))?;
            let create = library
                .get::<unsafe extern "C" fn(*const c_char, *mut c_char, i32) -> *mut c_void>(
                    b"vara_audio_create\0",
                )
                .map_err(|e| e.to_string())?;
            let sample_rate = library
                .get::<unsafe extern "C" fn(*mut c_void) -> f64>(b"vara_audio_sample_rate\0")
                .map_err(|e| e.to_string())?;
            let destroy = *library
                .get::<Destroy>(b"vara_audio_destroy\0")
                .map_err(|e| e.to_string())?;
            let start = *library
                .get::<Start>(b"vara_audio_start\0")
                .map_err(|e| e.to_string())?;
            let mut error = [0 as c_char; 1024];
            let handle = create(bundle.as_ptr(), error.as_mut_ptr(), error.len() as i32);
            if handle.is_null() {
                return Err(CStr::from_ptr(error.as_ptr()).to_string_lossy().into());
            }
            let rate = sample_rate(handle) as u32;
            if !(8000..=384000).contains(&rate) {
                destroy(handle);
                return Err("Audio tap returned an unsupported sample rate".into());
            }
            Ok(Self {
                _library: library,
                handle,
                destroy,
                start,
                context: Box::new(Context {
                    sender,
                    offset: AtomicU64::new(0),
                }),
                rate,
            })
        }
    }
    pub fn start(&mut self) -> Result<(), String> {
        let status = unsafe {
            (self.start)(
                self.handle,
                receive,
                (&mut *self.context as *mut Context).cast(),
            )
        };
        if status == 0 {
            Ok(())
        } else {
            Err(format!("Cannot start audio-only capture ({status}). Check System Audio Recording permission."))
        }
    }
}
impl Drop for Tap {
    fn drop(&mut self) {
        unsafe { (self.destroy)(self.handle) };
    }
}
