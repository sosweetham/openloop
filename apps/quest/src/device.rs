//! The headset's battery and temperature, read through JNI for the stats the Mac charts
//! (docs/ARCHITECTURE.md § Telemetry), and the wearer's languages for a movie's tracks.

use jni::objects::{JObject, JString};
use jni::{Env, JValue, jni_sig, jni_str};
use openloop_protocol::ClientStats;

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
