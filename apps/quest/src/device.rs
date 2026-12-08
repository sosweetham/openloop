//! The headset's battery and temperature, read through JNI for the stats the Mac charts
//! (docs/ARCHITECTURE.md § Telemetry), its video decoders, for the Mac to send what they take,
//! and the wearer's languages for a movie's tracks (docs/ARCHITECTURE.md § Media).

use jni::objects::{JObject, JObjectArray, JString};
use jni::{Env, JValue, jni_sig, jni_str};
use openloop_protocol::{ClientStats, MAX_VIDEO_DECODERS, VideoCodec, VideoDecoder};

use crate::stats::Device;
use crate::usbnet::vm;

/// `BatteryManager.BATTERY_PROPERTY_CAPACITY`: the charge left, in percent.
const BATTERY_PROPERTY_CAPACITY: i32 = 4;

fn service<'l>(env: &mut Env<'l>, name: &str) -> jni::errors::Result<JObject<'l>> {
    // SAFETY: ndk-context holds a global reference to the Activity for the process's lifetime,
    // and a JObject deletes nothing when dropped.
    let context =
        unsafe { JObject::from_raw(env, ndk_context::android_context().context().cast()) };
    let name = env.new_string(name)?;
    env.call_method(
        &context,
        jni_str!("getSystemService"),
        jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
        &[JValue::Object(&name)],
    )?
    .l()
}

fn byte(value: i32) -> u8 {
    u8::try_from(value).unwrap_or(ClientStats::UNKNOWN)
}

/// What can be read now; a field the headset does not give is left unknown.
pub fn read() -> jni::errors::Result<Device> {
    let mut device = Device::default();
    vm().attach_current_thread(|env| -> jni::errors::Result<()> {
        let battery = service(env, "batterymanager")?;
        if !battery.is_null() {
            let capacity = env
                .call_method(
                    &battery,
                    jni_str!("getIntProperty"),
                    jni_sig!("(I)I"),
                    &[JValue::Int(BATTERY_PROPERTY_CAPACITY)],
                )?
                .i()?;
            if (0..=100).contains(&capacity) {
                device.battery_percent = byte(capacity);
            }
            let charging = env
                .call_method(&battery, jni_str!("isCharging"), jni_sig!("()Z"), &[])?
                .z()?;
            device.charging = u8::from(charging);
        }
        // PowerManager.getCurrentThermalStatus, API 29.
        let power = service(env, "power")?;
        if !power.is_null() {
            let status = env
                .call_method(
                    &power,
                    jni_str!("getCurrentThermalStatus"),
                    jni_sig!("()I"),
                    &[],
                )?
                .i()?;
            device.thermal_status = byte(status);
        }
        Ok(())
    })?;
    Ok(device)
}

/// The wearer's languages from the system's, most wanted first, as ISO 639-2/B codes; English
/// when none can be read.
pub fn languages() -> Vec<String> {
    let mut codes = Vec::new();
    let read = vm().attach_current_thread(|env| -> jni::errors::Result<()> {
        let list = env
            .call_static_method(
                jni_str!("android/os/LocaleList"),
                jni_str!("getDefault"),
                jni_sig!("()Landroid/os/LocaleList;"),
                &[],
            )?
            .l()?;
        let size = env
            .call_method(&list, jni_str!("size"), jni_sig!("()I"), &[])?
            .i()?;
        for i in 0..size {
            let locale = env
                .call_method(
                    &list,
                    jni_str!("get"),
                    jni_sig!("(I)Ljava/util/Locale;"),
                    &[JValue::Int(i)],
                )?
                .l()?;
            let code = env
                .call_method(
                    &locale,
                    jni_str!("getLanguage"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            if code.is_null() {
                continue;
            }
            let code = JString::cast_local(env, code)?.try_to_string(env)?;
            if let Some(code) = openloop_protocol::language::canonical(&code)
                && !codes.iter().any(|c| c == code)
            {
                codes.push(code.to_owned());
            }
        }
        Ok(())
    });
    if let Err(e) = read {
        log::warn!("the system's languages: {e}");
    }
    if codes.is_empty() {
        codes.push("eng".to_owned());
    }
    codes
}

/// `MediaCodecList.REGULAR_CODECS`.
const REGULAR_CODECS: i32 = 0;
/// `CodecProfileLevel.HEVCProfileMain10`, `HEVCProfileMain10HDR10` and `HEVCProfileMain10HDR10Plus`.
const HEVC_MAIN10: [i32; 3] = [2, 0x1000, 0x2000];

/// Quest 3's, as its MediaCodecList gives them, for a headset whose list cannot be read.
fn quest_3() -> Vec<VideoDecoder> {
    vec![
        VideoDecoder {
            codec: VideoCodec::Hevc,
            ten_bit: true,
            max_width: 8192,
            max_height: 4320,
            max_pixel_rate: 1_000_000_000,
            max_kbps: 100_000,
        },
        VideoDecoder {
            codec: VideoCodec::H264,
            ten_bit: false,
            max_width: 4096,
            max_height: 2304,
            max_pixel_rate: 4096 * 2304 * 60,
            max_kbps: 100_000,
        },
    ]
}

/// The hardware decoders for H.264 and HEVC, as MediaCodecList gives them, or Quest 3's where it
/// cannot be read.
pub fn video_decoders() -> Vec<VideoDecoder> {
    let read = vm().attach_current_thread(decoders);
    match read {
        Ok(found) if !found.is_empty() => {
            log::info!("video decoders: {found:?}");
            found
        }
        Ok(_) => {
            log::warn!("no hardware video decoders listed; taking Quest 3's");
            quest_3()
        }
        Err(e) => {
            log::warn!("video decoders unread ({e}); taking Quest 3's");
            quest_3()
        }
    }
}

fn decoders(env: &mut Env<'_>) -> jni::errors::Result<Vec<VideoDecoder>> {
    let list = env.new_object(
        jni_str!("android/media/MediaCodecList"),
        jni_sig!("(I)V"),
        &[JValue::Int(REGULAR_CODECS)],
    )?;
    let infos = env
        .call_method(
            &list,
            jni_str!("getCodecInfos"),
            jni_sig!("()[Landroid/media/MediaCodecInfo;"),
            &[],
        )?
        .l()?;
    let infos = JObjectArray::<JObject>::cast_local(env, infos)?;
    let mut found: Vec<VideoDecoder> = Vec::new();
    for i in 0..infos.len(env)? {
        let info = infos.get_element(env, i)?;
        let encoder = env
            .call_method(&info, jni_str!("isEncoder"), jni_sig!("()Z"), &[])?
            .z()?;
        let hardware = env
            .call_method(
                &info,
                jni_str!("isHardwareAccelerated"),
                jni_sig!("()Z"),
                &[],
            )?
            .z()?;
        if encoder || !hardware {
            continue;
        }
        for (mime, codec) in [
            ("video/hevc", VideoCodec::Hevc),
            ("video/avc", VideoCodec::H264),
        ] {
            if found.iter().any(|d| d.codec == codec) || found.len() >= MAX_VIDEO_DECODERS {
                continue;
            }
            let name = env.new_string(mime)?;
            let caps = env.call_method(
                &info,
                jni_str!("getCapabilitiesForType"),
                jni_sig!("(Ljava/lang/String;)Landroid/media/MediaCodecInfo$CodecCapabilities;"),
                &[JValue::Object(&name)],
            );
            // Thrown for a type the codec does not take.
            if env.exception_check() {
                env.exception_clear();
                continue;
            }
            let caps = caps?.l()?;
            if caps.is_null() {
                continue;
            }
            found.push(decoder(env, &caps, codec)?);
        }
    }
    Ok(found)
}

fn decoder(
    env: &mut Env<'_>,
    caps: &JObject<'_>,
    codec: VideoCodec,
) -> jni::errors::Result<VideoDecoder> {
    let video = env
        .call_method(
            caps,
            jni_str!("getVideoCapabilities"),
            jni_sig!("()Landroid/media/MediaCodecInfo$VideoCapabilities;"),
            &[],
        )?
        .l()?;
    let upper = |env: &mut Env<'_>, method| -> jni::errors::Result<f64> {
        let range = env
            .call_method(&video, method, jni_sig!("()Landroid/util/Range;"), &[])?
            .l()?;
        let value = env
            .call_method(
                &range,
                jni_str!("getUpper"),
                jni_sig!("()Ljava/lang/Comparable;"),
                &[],
            )?
            .l()?;
        env.call_method(&value, jni_str!("doubleValue"), jni_sig!("()D"), &[])?
            .d()
    };
    let width = upper(env, jni_str!("getSupportedWidths"))?;
    let height = upper(env, jni_str!("getSupportedHeights"))?;
    let bitrate = upper(env, jni_str!("getBitrateRange"))?;
    let rates = env
        .call_method(
            &video,
            jni_str!("getSupportedFrameRatesFor"),
            jni_sig!("(II)Landroid/util/Range;"),
            &[JValue::Int(width as i32), JValue::Int(height as i32)],
        )
        .and_then(|r| r.l());
    let fps = match rates {
        Ok(range) if !env.exception_check() => {
            let value = env
                .call_method(
                    &range,
                    jni_str!("getUpper"),
                    jni_sig!("()Ljava/lang/Comparable;"),
                    &[],
                )?
                .l()?;
            env.call_method(&value, jni_str!("doubleValue"), jni_sig!("()D"), &[])?
                .d()?
        }
        _ => {
            env.exception_clear();
            30.0
        }
    };
    let levels = env
        .get_field(
            caps,
            jni_str!("profileLevels"),
            jni_sig!("[Landroid/media/MediaCodecInfo$CodecProfileLevel;"),
        )?
        .l()?;
    let levels = JObjectArray::<JObject>::cast_local(env, levels)?;
    let mut ten_bit = false;
    for i in 0..levels.len(env)? {
        let level = levels.get_element(env, i)?;
        let profile = env
            .get_field(&level, jni_str!("profile"), jni_sig!("I"))?
            .i()?;
        ten_bit |= codec == VideoCodec::Hevc && HEVC_MAIN10.contains(&profile);
    }
    Ok(VideoDecoder {
        codec,
        ten_bit,
        max_width: width as u32,
        max_height: height as u32,
        max_pixel_rate: (width * height * fps) as u64,
        max_kbps: (bitrate / 1000.0) as u32,
    })
}
