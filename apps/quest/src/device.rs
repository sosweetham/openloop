//! The headset's battery and temperature, read through JNI for the stats the Mac charts
//! (docs/ARCHITECTURE.md § Telemetry). Called from the stats thread only.

use jni::objects::JObject;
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
