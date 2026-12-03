//! macOS 听书后端：系统 AVSpeechSynthesizer 朗读句子，delegate 回调送事件。
//!
//! 后端跑在 folio-speech 的专职线程上。AVFoundation 的委托回调可能来自任意线程，
//! 因此 ivars 里的「当前句 id」用互斥量保护，回调只往事件通道发 Begin/Done 等事件。
//! 与 Windows 后端同一套 `Backend` 契约：`poll_events` 保持空实现，事件由 delegate
//! 直接推进通道，worker 统一消费。
//!
//! 验证边界：本文件在 Windows 开发机上只做语法审阅。macOS 目标编译与真机发声
//! 由 macOS CI / 用户实测另行验收，不把编译通过称为已能发声。

use std::sync::Mutex;

use async_channel::Sender;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{AnyThread, DefinedClass, class, define_class, msg_send};
use objc2_foundation::NSString;

use crate::{Backend, BackendEvent, Voice, VoiceKey};

const BACKEND: &str = "macos-avspeech";

/// 委托的 ivars：当前正在朗读的句子 id，以及事件通道。
struct DelegateIvars {
    active: Mutex<Option<u64>>,
    events: Sender<BackendEvent>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "FolioSpeechDelegate"]
    #[ivars = DelegateIvars]
    #[thread_kind = AnyThread]
    struct SpeechDelegate;

    impl SpeechDelegate {
        #[unsafe(method(speechSynthesizer:didStartSpeakingUtterance:))]
        fn did_start(&self, _synthesizer: &AnyObject, _utterance: &AnyObject) {
            if let Ok(guard) = self.ivars().active.lock()
                && let Some(id) = *guard
            {
                let _ = self.ivars().events.try_send(BackendEvent::Begin(id));
            }
        }

        #[unsafe(method(speechSynthesizer:didFinishSpeakingUtterance:))]
        fn did_finish(&self, _synthesizer: &AnyObject, _utterance: &AnyObject) {
            if let Ok(guard) = self.ivars().active.lock()
                && let Some(id) = *guard
            {
                let _ = self.ivars().events.try_send(BackendEvent::Done(id));
            }
        }

        #[unsafe(method(speechSynthesizer:didCancelSpeakingUtterance:))]
        fn did_cancel(&self, _synthesizer: &AnyObject, _utterance: &AnyObject) {
            if let Ok(guard) = self.ivars().active.lock()
                && let Some(id) = *guard
            {
                let _ = self.ivars().events.try_send(BackendEvent::Cancelled(id));
            }
        }
    }
);

impl SpeechDelegate {
    fn new(events: Sender<BackendEvent>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(DelegateIvars {
            active: Mutex::new(None),
            events,
        });
        unsafe { msg_send![super(this), init] }
    }
}

struct MacSpeech {
    synthesizer: Retained<AnyObject>,
    delegate: Retained<SpeechDelegate>,
    voices: Vec<Voice>,
    selected: Option<VoiceKey>,
    rate: f32,
    pitch: f32,
}

pub(crate) fn create(events: Sender<BackendEvent>) -> Result<Box<dyn Backend>, String> {
    unsafe {
        let synthesizer: Option<Retained<AnyObject>> = msg_send![class!(AVSpeechSynthesizer), new];
        let Some(synthesizer) = synthesizer else {
            return Err("创建 AVSpeechSynthesizer 失败".into());
        };
        let delegate = SpeechDelegate::new(events);
        let _: () = msg_send![&*synthesizer, setDelegate: &*delegate];
        let voices = enumerate_voices()?;
        Ok(Box::new(MacSpeech {
            synthesizer,
            delegate,
            voices,
            selected: None,
            rate: 1.0,
            pitch: 1.0,
        }))
    }
}

/// 用系统语音目录枚举已安装的本地声音。`speechVoices()` 返回
/// `NSArray<AVSpeechSynthesisVoice*>`，每条取 identifier / name / language。
fn enumerate_voices() -> Result<Vec<Voice>, String> {
    let mut out = Vec::new();
    unsafe {
        let array: Option<Retained<objc2::runtime::AnyObject>> =
            msg_send![class!(AVSpeechSynthesisVoice), speechVoices];
        let Some(array) = array else {
            return Ok(out);
        };
        let count: usize = msg_send![&*array, count];
        for i in 0..count {
            let voice: Option<Retained<AnyObject>> = msg_send![&*array, objectAtIndex: i];
            let Some(voice) = voice else { continue };
            let identifier: Option<Retained<NSString>> = msg_send![&*voice, identifier];
            let name: Option<Retained<NSString>> = msg_send![&*voice, name];
            let language: Option<Retained<NSString>> = msg_send![&*voice, language];
            let (Some(identifier), Some(name)) = (identifier, name) else {
                continue;
            };
            let id = identifier.to_string();
            if id.is_empty() {
                continue;
            }
            let language = language
                .map(|s| s.to_string())
                .unwrap_or_else(|| "und".into());
            out.push(Voice {
                key: VoiceKey {
                    backend: BACKEND.into(),
                    engine: "system".into(),
                    id,
                },
                name: name.to_string(),
                language,
                // speechVoices 只列本机已安装、不需要联网下载的声音。
                network_required: Some(false),
                installed: Some(true),
            });
        }
    }
    Ok(out)
}

impl Backend for MacSpeech {
    fn voices(&mut self) -> Result<Vec<Voice>, String> {
        self.voices = enumerate_voices()?;
        Ok(self.voices.clone())
    }

    fn default_voice(&self) -> Option<VoiceKey> {
        self.voices.first().map(|voice| voice.key.clone())
    }

    fn select_voice(&mut self, key: &VoiceKey) -> Result<(), String> {
        if self.voices.iter().any(|voice| voice.key == *key) {
            self.selected = Some(key.clone());
            Ok(())
        } else {
            Err(format!("未知的系统语音：{key:?}"))
        }
    }

    fn speak(&mut self, id: u64, text: &str) -> Result<(), String> {
        if text.contains('\0') {
            return Err("朗读文本含空字符".into());
        }
        unsafe {
            let utterance: Retained<AnyObject> = msg_send![class!(AVSpeechUtterance), new];
            let ns_text = NSString::from_str(text);
            let _: () = msg_send![&*utterance, setStringValue: &*ns_text];
            // AVSpeechUtterance.rate 是 0.0–1.0 的档位刻度，不是倍率：
            // 把应用的 0.5–2.0 语义倍率线性映到这一区间。
            let av_rate = (self.rate * 0.5).clamp(0.0, 1.0);
            let _: () = msg_send![&*utterance, setSpeechRate: av_rate as f32];
            let av_pitch = self.pitch.clamp(0.5, 2.0);
            let _: () = msg_send![&*utterance, setPitchMultiplier: av_pitch as f32];
            if let Some(key) = &self.selected {
                let identifier = NSString::from_str(&key.id);
                let voice: Option<Retained<AnyObject>> =
                    msg_send![class!(AVSpeechSynthesisVoice), voiceWithIdentifier: &*identifier];
                if let Some(voice) = voice {
                    let _: () = msg_send![&*utterance, setVoice: &*voice];
                }
            }
            if let Ok(mut guard) = self.delegate.ivars().active.lock() {
                *guard = Some(id);
            }
            let _: () = msg_send![&*self.synthesizer, speakUtterance: &*utterance];
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<(), String> {
        unsafe {
            let _: () = msg_send![&*self.synthesizer, stopSpeakingAtBoundary: 0];
        }
        if let Ok(mut guard) = self.delegate.ivars().active.lock() {
            *guard = None;
        }
        Ok(())
    }

    fn set_rate(&mut self, value: f32) -> Result<(), String> {
        if !(0.5..=2.0).contains(&value) {
            return Err("语速超出 0.5–2.0".into());
        }
        self.rate = value;
        Ok(())
    }

    fn set_pitch(&mut self, value: f32) -> Result<(), String> {
        if !(0.5..=2.0).contains(&value) {
            return Err("音高超出 0.5–2.0".into());
        }
        self.pitch = value;
        Ok(())
    }

    fn shutdown(&mut self) {
        let _ = self.stop();
        unsafe {
            let nil: *const AnyObject = std::ptr::null();
            let _: () = msg_send![&*self.synthesizer, setDelegate: nil];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::BACKEND;

    #[test]
    fn the_backend_key_is_stable() {
        assert_eq!(BACKEND, "macos-avspeech");
    }
}
